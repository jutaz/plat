//! Port of `ezdxf.math._mapbox_earcut` with Cython semantics
//! (`ezdxf.acc.mapbox_earcut`, the live oracle; the pure-Python twin is
//! statement-for-statement identical).
//!
//! Index-arena transliteration of the linked-list algorithm: node
//! identity is an arena index, coordinate equality the explicit `eq`.
//! Every float op mirrors the oracle order, `int()` truncation is
//! `as` truncation, sorts are stable, and the Simon Tatham merge sort
//! keeps `<=` (stable) comparisons.

use crate::construct2d::MathError;
use crate::construct3d;
use crate::ocs::Ocs;
use crate::Vec3;

#[derive(Debug, Clone, Copy)]
struct Enode {
    i: usize,
    src: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
    z: i64,
    prev_z: Option<usize>,
    next_z: Option<usize>,
    steiner: bool,
}

struct Cx {
    nodes: Vec<Enode>,
    tris: Vec<[usize; 3]>,
}

impl Cx {
    fn eq(&self, a: usize, b: usize) -> bool {
        self.nodes[a].x == self.nodes[b].x && self.nodes[a].y == self.nodes[b].y
    }

    fn area(&self, a: usize, b: usize, c: usize) -> f64 {
        let (p, q, r) = (&self.nodes[a], &self.nodes[b], &self.nodes[c]);
        (q.y - p.y) * (r.x - q.x) - (q.x - p.x) * (r.y - q.y)
    }

    fn insert_node(&mut self, i: usize, src: usize, x: f64, y: f64, last: Option<usize>) -> usize {
        let id = self.nodes.len();
        let (prev, next) = match last {
            None => (id, id),
            Some(l) => {
                let ln = self.nodes[l].next;
                self.nodes[ln].prev = id;
                self.nodes[l].next = id;
                (l, ln)
            }
        };
        self.nodes.push(Enode {
            i,
            src,
            x,
            y,
            prev,
            next,
            z: 0,
            prev_z: None,
            next_z: None,
            steiner: false,
        });
        id
    }

    fn remove_node(&mut self, p: usize) {
        let (pr, nx) = (self.nodes[p].prev, self.nodes[p].next);
        self.nodes[nx].prev = pr;
        self.nodes[pr].next = nx;
        if let Some(pz) = self.nodes[p].prev_z {
            self.nodes[pz].next_z = self.nodes[p].next_z;
        }
        if let Some(nz) = self.nodes[p].next_z {
            self.nodes[nz].prev_z = self.nodes[p].prev_z;
        }
    }

    fn linked_list(
        &mut self,
        pts: &[(f64, f64)],
        base: usize,
        start: usize,
        ccw: bool,
    ) -> Option<usize> {
        let mut last: Option<usize> = None;
        if ccw == (signed_area(pts) < 0.0) {
            for (j, &(x, y)) in pts.iter().enumerate() {
                last = Some(self.insert_node(start + j, base + j, x, y, last));
            }
        } else {
            for (j, &(x, y)) in pts.iter().enumerate().rev() {
                last = Some(self.insert_node(start + j, base + j, x, y, last));
            }
        }
        if let Some(l) = last {
            if self.eq(l, self.nodes[l].next) {
                let nx = self.nodes[l].next;
                self.remove_node(l);
                last = Some(nx);
            }
        }
        last
    }

    fn filter_points(&mut self, start: usize, end: Option<usize>) -> usize {
        let mut end = end.unwrap_or(start);
        let mut p = start;
        loop {
            let mut again = false;
            if !self.nodes[p].steiner
                && (self.eq(p, self.nodes[p].next)
                    || self.area(self.nodes[p].prev, p, self.nodes[p].next) == 0.0)
            {
                self.remove_node(p);
                p = self.nodes[p].prev;
                end = p;
                if self.nodes[p].next == p {
                    break;
                }
                again = true;
            } else {
                p = self.nodes[p].next;
            }
            if !(again || p != end) {
                break;
            }
        }
        end
    }

    fn earcut_linked(
        &mut self,
        ear: usize,
        min_x: f64,
        min_y: f64,
        inv_size: f64,
        pass: i64,
    ) {
        let mut tasks: Vec<(usize, i64)> = vec![(ear, pass)];
        while let Some((mut current, current_pass)) = tasks.pop() {
            if current_pass == 0 && inv_size != 0.0 {
                self.index_curve(current, min_x, min_y, inv_size);
            }
            let mut stop = current;
            // iterate through ears, slicing them one by one
            while self.nodes[current].prev != self.nodes[current].next {
                let prev = self.nodes[current].prev;
                let next = self.nodes[current].next;
                let is_ear = if inv_size != 0.0 {
                    self.is_ear_hashed(current, min_x, min_y, inv_size)
                } else {
                    self.is_ear(current)
                };
                if is_ear {
                    self.tris.push([
                        self.nodes[prev].src,
                        self.nodes[current].src,
                        self.nodes[next].src,
                    ]);
                    self.remove_node(current);
                    current = self.nodes[next].next;
                    stop = self.nodes[next].next;
                    continue;
                }
                current = next;
                // if we looped through the whole remaining polygon and can't find any more ears
                if current == stop {
                    if current_pass == 0 {
                        tasks.push((self.filter_points(current, None), 1));
                    } else if current_pass == 1 {
                        let filtered = self.filter_points(current, None);
                        let c = self.cure_local_intersections(filtered);
                        tasks.push((c, 2));
                    } else {
                        if let Some((a, c)) = self.split_ear_cut(current) {
                            // push c then a so a is processed first (LIFO), matching cython
                            tasks.push((c, 0));
                            tasks.push((a, 0));
                        }
                    }
                    break;
                }
            }
        }
    }

    fn is_ear(&self, ear: usize) -> bool {
        let (a, b, c) = (self.nodes[ear].prev, ear, self.nodes[ear].next);
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (ax, ay) = (self.nodes[a].x, self.nodes[a].y);
        let (bx, by) = (self.nodes[b].x, self.nodes[b].y);
        let (cx, cy) = (self.nodes[c].x, self.nodes[c].y);
        let x0 = ax.min(bx).min(cx);
        let x1 = ax.max(bx).max(cx);
        let y0 = ay.min(by).min(cy);
        let y1 = ay.max(by).max(cy);
        let mut p = self.nodes[c].next;
        while p != a {
            let (px, py) = (self.nodes[p].x, self.nodes[p].y);
            if x0 <= px
                && px <= x1
                && y0 <= py
                && py <= y1
                && point_in_triangle(ax, ay, bx, by, cx, cy, px, py)
                && self.area(self.nodes[p].prev, p, self.nodes[p].next) >= 0.0
            {
                return false;
            }
            p = self.nodes[p].next;
        }
        true
    }

    fn is_ear_hashed(&self, ear: usize, min_x: f64, min_y: f64, inv_size: f64) -> bool {
        let (a, b, c) = (self.nodes[ear].prev, ear, self.nodes[ear].next);
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (ax, ay) = (self.nodes[a].x, self.nodes[a].y);
        let (bx, by) = (self.nodes[b].x, self.nodes[b].y);
        let (cx, cy) = (self.nodes[c].x, self.nodes[c].y);
        let x0 = ax.min(bx).min(cx);
        let x1 = ax.max(bx).max(cx);
        let y0 = ay.min(by).min(cy);
        let y1 = ay.max(by).max(cy);
        let min_z = z_order(x0, y0, min_x, min_y, inv_size);
        let max_z = z_order(x1, y1, min_x, min_y, inv_size);
        let mut p = self.nodes[ear].prev_z;
        let mut n = self.nodes[ear].next_z;
        let mut pp = p.is_some() && self.nodes[p.unwrap()].z >= min_z;
        let mut nn = n.is_some() && self.nodes[n.unwrap()].z <= max_z;
        while pp && nn {
            let pi = p.unwrap();
            let (px, py) = (self.nodes[pi].x, self.nodes[pi].y);
            if x0 <= px
                && px <= x1
                && y0 <= py
                && py <= y1
                && pi != a
                && pi != c
                && point_in_triangle(ax, ay, bx, by, cx, cy, px, py)
                && self.area(self.nodes[pi].prev, pi, self.nodes[pi].next) >= 0.0
            {
                return false;
            }
            p = self.nodes[pi].prev_z;
            let ni = n.unwrap();
            let (nx, ny) = (self.nodes[ni].x, self.nodes[ni].y);
            if x0 <= nx
                && nx <= x1
                && y0 <= ny
                && ny <= y1
                && ni != a
                && ni != c
                && point_in_triangle(ax, ay, bx, by, cx, cy, nx, ny)
                && self.area(self.nodes[ni].prev, ni, self.nodes[ni].next) >= 0.0
            {
                return false;
            }
            n = self.nodes[ni].next_z;
            pp = p.is_some() && self.nodes[p.unwrap()].z >= min_z;
            nn = n.is_some() && self.nodes[n.unwrap()].z <= max_z;
        }
        while pp {
            let pi = p.unwrap();
            let (px, py) = (self.nodes[pi].x, self.nodes[pi].y);
            if x0 <= px
                && px <= x1
                && y0 <= py
                && py <= y1
                && pi != a
                && pi != c
                && point_in_triangle(ax, ay, bx, by, cx, cy, px, py)
                && self.area(self.nodes[pi].prev, pi, self.nodes[pi].next) >= 0.0
            {
                return false;
            }
            p = self.nodes[pi].prev_z;
            pp = p.is_some() && self.nodes[p.unwrap()].z >= min_z;
        }
        while nn {
            let ni = n.unwrap();
            let (nx, ny) = (self.nodes[ni].x, self.nodes[ni].y);
            if x0 <= nx
                && nx <= x1
                && y0 <= ny
                && ny <= y1
                && ni != a
                && ni != c
                && point_in_triangle(ax, ay, bx, by, cx, cy, nx, ny)
                && self.area(self.nodes[ni].prev, ni, self.nodes[ni].next) >= 0.0
            {
                return false;
            }
            n = self.nodes[ni].next_z;
            nn = n.is_some() && self.nodes[n.unwrap()].z <= max_z;
        }
        true
    }

    fn get_leftmost(&self, start: usize) -> usize {
        let mut p = start;
        let mut leftmost = start;
        loop {
            if self.nodes[p].x < self.nodes[leftmost].x
                || (self.nodes[p].x == self.nodes[leftmost].x
                    && self.nodes[p].y < self.nodes[leftmost].y)
            {
                leftmost = p;
            }
            p = self.nodes[p].next;
            if p == start {
                break;
            }
        }
        leftmost
    }

    fn index_curve(&mut self, start: usize, min_x: f64, min_y: f64, inv_size: f64) {
        let mut p = start;
        loop {
            if self.nodes[p].z == 0 {
                self.nodes[p].z = z_order(self.nodes[p].x, self.nodes[p].y, min_x, min_y, inv_size);
            }
            let pr = self.nodes[p].prev;
            let nx = self.nodes[p].next;
            self.nodes[p].prev_z = Some(pr);
            self.nodes[p].next_z = Some(nx);
            p = nx;
            if p == start {
                break;
            }
        }
        let last = self.nodes[p].prev_z.unwrap();
        self.nodes[last].next_z = None;
        self.nodes[p].prev_z = None;
        self.sort_linked(Some(p));
    }

    fn sort_linked(&mut self, mut head: Option<usize>) {
        let mut in_size = 1usize;
        loop {
            let mut p = head;
            head = None;
            let mut tail: Option<usize> = None;
            let mut num_merges = 0i64;
            while let Some(pp) = p {
                num_merges += 1;
                let mut q = Some(pp);
                let mut p_size = 0usize;
                for _ in 0..in_size {
                    p_size += 1;
                    q = self.nodes[q.unwrap()].next_z;
                    if q.is_none() {
                        break;
                    }
                }
                let mut q_size = in_size;
                while p_size > 0 || (q_size > 0 && q.is_some()) {
                    let e;
                    if p_size != 0
                        && (q_size == 0
                            || q.is_none()
                            || self.nodes[p.unwrap()].z <= self.nodes[q.unwrap()].z)
                    {
                        e = p.unwrap();
                        p = self.nodes[e].next_z;
                        p_size -= 1;
                    } else {
                        e = q.unwrap();
                        q = self.nodes[e].next_z;
                        q_size -= 1;
                    }
                    match tail {
                        Some(t) => self.nodes[t].next_z = Some(e),
                        None => head = Some(e),
                    }
                    self.nodes[e].prev_z = tail;
                    tail = Some(e);
                }
                p = q;
            }
            self.nodes[tail.expect("sort")].next_z = None;
            in_size *= 2;
            if num_merges <= 1 {
                break;
            }
        }
    }

    fn split_polygon(&mut self, a: usize, b: usize) -> usize {
        let na = self.nodes.len();
        self.nodes.push(Enode {
            i: self.nodes[a].i,
            src: self.nodes[a].src,
            x: self.nodes[a].x,
            y: self.nodes[a].y,
            prev: 0,
            next: 0,
            z: 0,
            prev_z: None,
            next_z: None,
            steiner: false,
        });
        let nb = self.nodes.len();
        self.nodes.push(Enode {
            i: self.nodes[b].i,
            src: self.nodes[b].src,
            x: self.nodes[b].x,
            y: self.nodes[b].y,
            prev: 0,
            next: 0,
            z: 0,
            prev_z: None,
            next_z: None,
            steiner: false,
        });
        let an = self.nodes[a].next;
        let bp = self.nodes[b].prev;
        self.nodes[a].next = b;
        self.nodes[b].prev = a;
        self.nodes[na].next = an;
        self.nodes[an].prev = na;
        self.nodes[nb].next = na;
        self.nodes[na].prev = nb;
        self.nodes[bp].next = nb;
        self.nodes[nb].prev = bp;
        nb
    }

    fn eliminate_holes(&mut self, holes: &[Vec<(f64, f64)>], base: &[usize], start: usize, outer: usize) -> usize {
        let mut queue: Vec<usize> = vec![];
        let mut k = start;
        for (h, hole) in holes.iter().enumerate() {
            if hole.is_empty() {
                continue;
            }
            if let Some(list) = self.linked_list(hole, base[h], k, false) {
                if self.nodes[list].next == list {
                    self.nodes[list].steiner = true;
                }
                queue.push(self.get_leftmost(list));
            }
            k += hole.len();
        }
        queue.sort_by(|&a, &b| {
            cmp_like_python(self.nodes[a].x, self.nodes[b].x)
                .then_with(|| cmp_like_python(self.nodes[a].y, self.nodes[b].y))
        });
        let mut outer = outer;
        for h in queue {
            outer = self.eliminate_hole(h, outer);
        }
        outer
    }

    fn eliminate_hole(&mut self, hole: usize, outer: usize) -> usize {
        let bridge = match self.find_hole_bridge(hole, outer) {
            None => return outer,
            Some(b) => b,
        };
        let rev = self.split_polygon(bridge, hole);
        let rn = self.nodes[rev].next;
        self.filter_points(rev, Some(rn));
        let bn = self.nodes[bridge].next;
        self.filter_points(bridge, Some(bn))
    }

    fn cure_local_intersections(&mut self, start: usize) -> usize {
        let mut p = start;
        let mut s = start;
        loop {
            let a = self.nodes[p].prev;
            let pn = self.nodes[p].next;
            let b = self.nodes[pn].next;
            if !self.eq(a, b)
                && intersects(self, a, p, pn, b)
                && self.locally_inside(a, b)
                && self.locally_inside(b, a)
            {
                self.tris.push([self.nodes[a].src, self.nodes[p].src, self.nodes[b].src]);
                self.remove_node(p);
                self.remove_node(self.nodes[p].next);
                p = b;
                s = b;
            }
            p = self.nodes[p].next;
            if p == s {
                break;
            }
        }
        self.filter_points(p, None)
    }

    fn split_ear_cut(&mut self, start: usize) -> Option<(usize, usize)> {
        let mut a = start;
        loop {
            let mut b = self.nodes[self.nodes[a].next].next;
            while b != self.nodes[a].prev {
                if self.nodes[a].i != self.nodes[b].i && self.is_valid_diagonal(a, b) {
                    let c = self.split_polygon(a, b);
                    let an = self.nodes[a].next;
                    let a_filtered = self.filter_points(a, Some(an));
                    let cn = self.nodes[c].next;
                    let c_filtered = self.filter_points(c, Some(cn));
                    return Some((a_filtered, c_filtered));
                }
                b = self.nodes[b].next;
            }
            a = self.nodes[a].next;
            if a == start {
                break;
            }
        }
        None
    }

    fn find_hole_bridge(&self, hole: usize, outer: usize) -> Option<usize> {
        let (hx, hy) = (self.nodes[hole].x, self.nodes[hole].y);
        let mut qx = f64::NEG_INFINITY;
        let mut m: Option<usize> = None;
        let mut p = outer;
        loop {
            let pn = self.nodes[p].next;
            if self.nodes[p].y >= hy && hy >= self.nodes[pn].y && self.nodes[pn].y != self.nodes[p].y
            {
                let x = self.nodes[p].x + (hy - self.nodes[p].y) * (self.nodes[pn].x - self.nodes[p].x)
                    / (self.nodes[pn].y - self.nodes[p].y);
                if hx >= x && x > qx {
                    qx = x;
                    m = Some(if self.nodes[p].x < self.nodes[pn].x { p } else { pn });
                    if x == hx {
                        // hole touches outer segment; pick leftmost endpoint
                        return m;
                    }
                }
            }
            p = pn;
            if p == outer {
                break;
            }
        }
        let mut m = m?;
        let (mx, my) = (self.nodes[m].x, self.nodes[m].y);
        let stop = m;
        let mut tan_min = f64::INFINITY;
        let mut p = m;
        loop {
            let (px, py) = (self.nodes[p].x, self.nodes[p].y);
            if hx >= px && px >= mx && hx != px
                && point_in_triangle(
                    if hy < my { hx } else { qx },
                    hy,
                    mx,
                    my,
                    if hy < my { qx } else { hx },
                    hy,
                    px,
                    py,
                )
            {
                let tan = (hy - py).abs() / (hx - px);
                if self.locally_inside(p, hole)
                    && (tan < tan_min
                        || (tan == tan_min
                            && (px > self.nodes[m].x
                                || (px == self.nodes[m].x
                                    && self.sector_contains_sector(m, p)))))
                {
                    m = p;
                    tan_min = tan;
                }
            }
            p = self.nodes[p].next;
            if p == stop {
                break;
            }
        }
        Some(m)
    }

    fn locally_inside(&self, a: usize, b: usize) -> bool {
        if self.area(self.nodes[a].prev, a, self.nodes[a].next) < 0.0 {
            self.area(a, b, self.nodes[a].next) >= 0.0
                && self.area(a, self.nodes[a].prev, b) >= 0.0
        } else {
            self.area(a, b, self.nodes[a].prev) < 0.0
                || self.area(a, self.nodes[a].next, b) < 0.0
        }
    }

    fn middle_inside(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        let mut inside = false;
        let px = (self.nodes[a].x + self.nodes[b].x) / 2.0;
        let py = (self.nodes[a].y + self.nodes[b].y) / 2.0;
        loop {
            let pn = self.nodes[p].next;
            if ((self.nodes[p].y > py) != (self.nodes[pn].y > py))
                && self.nodes[pn].y != self.nodes[p].y
                && px < (self.nodes[pn].x - self.nodes[p].x) * (py - self.nodes[p].y)
                    / (self.nodes[pn].y - self.nodes[p].y)
                    + self.nodes[p].x
            {
                inside = !inside;
            }
            p = pn;
            if p == a {
                break;
            }
        }
        inside
    }

    fn sector_contains_sector(&self, m: usize, p: usize) -> bool {
        self.area(self.nodes[m].prev, m, self.nodes[p].prev) < 0.0
            && self.area(self.nodes[p].next, m, self.nodes[m].next) < 0.0
    }

    fn intersects_polygon(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        loop {
            let pn = self.nodes[p].next;
            if self.nodes[p].i != self.nodes[a].i
                && self.nodes[pn].i != self.nodes[a].i
                && self.nodes[p].i != self.nodes[b].i
                && self.nodes[pn].i != self.nodes[b].i
                && intersects(self, p, pn, a, b)
            {
                return true;
            }
            p = pn;
            if p == a {
                break;
            }
        }
        false
    }

    fn is_valid_diagonal(&self, a: usize, b: usize) -> bool {
        if !(self.nodes[self.nodes[a].next].i != self.nodes[b].i
            && self.nodes[self.nodes[a].prev].i != self.nodes[b].i
            && !self.intersects_polygon(a, b))
        {
            return false;
        }
        (self.locally_inside(a, b)
            && self.locally_inside(b, a)
            && self.middle_inside(a, b)
            && (self.area(self.nodes[a].prev, a, self.nodes[b].prev) != 0.0
                || self.area(a, self.nodes[b].prev, b) != 0.0))
            || (self.eq(a, b)
                && self.area(self.nodes[a].prev, a, self.nodes[a].next) > 0.0
                && self.area(self.nodes[b].prev, b, self.nodes[b].next) > 0.0)
    }
}

fn signed_area(pts: &[(f64, f64)]) -> f64 {
    if pts.is_empty() {
        return 0.0;
    }
    let mut s = 0.0;
    let mut prev = pts[pts.len() - 1];
    for &pt in pts {
        s += (pt.0 - prev.0) * (pt.1 + prev.1);
        prev = pt;
    }
    s
}

fn point_in_triangle(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, px: f64, py: f64) -> bool {
    (cx - px) * (ay - py) >= (ax - px) * (cy - py)
        && (ax - px) * (by - py) >= (bx - px) * (ay - py)
        && (bx - px) * (cy - py) >= (cx - px) * (by - py)
}

fn sign(num: f64) -> i64 {
    if num < 0.0 {
        -1
    } else if num > 0.0 {
        1
    } else {
        0
    }
}

fn on_segment(cx: &Cx, p: usize, q: usize, r: usize) -> bool {
    let (px, py) = (cx.nodes[p].x, cx.nodes[p].y);
    let (qx, qy) = (cx.nodes[q].x, cx.nodes[q].y);
    let (rx, ry) = (cx.nodes[r].x, cx.nodes[r].y);
    px.max(rx) >= qx && qx >= px.min(rx) && py.max(ry) >= qy && qy >= py.min(ry)
}

fn intersects(cx: &Cx, p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
    let o1 = sign(cx.area(p1, q1, p2));
    let o2 = sign(cx.area(p1, q1, q2));
    let o3 = sign(cx.area(p2, q2, p1));
    let o4 = sign(cx.area(p2, q2, q1));
    if o1 != o2 && o3 != o4 {
        return true;
    }
    if o1 == 0 && on_segment(cx, p1, p2, q1) {
        return true;
    }
    if o2 == 0 && on_segment(cx, p1, q2, q1) {
        return true;
    }
    if o3 == 0 && on_segment(cx, p2, p1, q2) {
        return true;
    }
    if o4 == 0 && on_segment(cx, p2, q1, q2) {
        return true;
    }
    false
}

/// `<` and `>` as in a Python sort key: `-0.0` and `0.0` are equal, unlike in `f64::total_cmp`.
fn cmp_like_python(a: f64, b: f64) -> std::cmp::Ordering {
    if a < b {
        std::cmp::Ordering::Less
    } else if a > b {
        std::cmp::Ordering::Greater
    } else {
        std::cmp::Ordering::Equal
    }
}

fn clamp_z_coord(value: f64) -> i64 {
    if value.is_nan() || value <= 0.0 {
        return 0;
    }
    if value >= 32767.0 {
        return 32767;
    }
    value as i64
}

fn z_order(x0: f64, y0: f64, min_x: f64, min_y: f64, inv_size: f64) -> i64 {
    // Coordinates are clamped to the non-negative 15-bit integer range.
    let mut x = clamp_z_coord((x0 - min_x) * inv_size);
    let mut y = clamp_z_coord((y0 - min_y) * inv_size);
    x = (x | (x << 8)) & 0x00FF00FF;
    x = (x | (x << 4)) & 0x0F0F0F0F;
    x = (x | (x << 2)) & 0x33333333;
    x = (x | (x << 1)) & 0x55555555;
    y = (y | (y << 8)) & 0x00FF00FF;
    y = (y | (y << 4)) & 0x0F0F0F0F;
    y = (y | (y << 2)) & 0x33333333;
    y = (y | (y << 1)) & 0x55555555;
    x | (y << 1)
}

fn validate_coords_2d(points: &[(f64, f64)], _name: &str) -> Result<(), MathError> {
    for &(x, y) in points {
        if !x.is_finite() || !y.is_finite() {
            return Err(MathError::Value);
        }
    }
    Ok(())
}

fn validate_hole_len(holes: &[Vec<(f64, f64)>]) -> Result<(), MathError> {
    for hole in holes {
        if hole.len() == 2 {
            return Err(MathError::Value);
        }
    }
    Ok(())
}

fn validate_earcut_input(exterior: &[(f64, f64)], holes: &[Vec<(f64, f64)>]) -> Result<(), MathError> {
    // triangulation.py / mapbox_earcut_2d order: exterior coords, then hole coords, then 2-point hole check
    validate_coords_2d(exterior, "exterior")?;
    for hole in holes {
        validate_coords_2d(hole, "hole")?;
    }
    validate_hole_len(holes)?;
    Ok(())
}

fn earcut_indices_unchecked(exterior: &[(f64, f64)], holes: &[Vec<(f64, f64)>]) -> Vec<[usize; 3]> {
    let mut cx = Cx { nodes: vec![], tris: vec![] };
    let outer = match cx.linked_list(exterior, 0, 0, true) {
        None => return vec![],
        Some(o) => o,
    };
    if cx.nodes[outer].next == cx.nodes[outer].prev {
        return vec![];
    }
    let mut base = exterior.len();
    let mut bases = vec![];
    let mut hole_rings: Vec<Vec<(f64, f64)>> = Vec::new();
    for h in holes {
        if h.is_empty() {
            continue;
        }
        bases.push(base);
        hole_rings.push(h.clone());
        base += h.len();
    }
    let mut outer = outer;
    if !hole_rings.is_empty() {
        outer = cx.eliminate_holes(&hole_rings, &bases, exterior.len(), outer);
    }
    let (mut min_x, mut min_y, mut inv_size) = (0.0, 0.0, 0.0);
    if exterior.len() > 80 {
        let (mut max_x, mut max_y) = (exterior[0].0, exterior[0].1);
        min_x = max_x;
        min_y = max_y;
        for &(x, y) in exterior {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        inv_size = (max_x - min_x).max(max_y - min_y);
        inv_size = if inv_size != 0.0 { 32767.0 / inv_size } else { 0.0 };
    }
    cx.earcut_linked(outer, min_x, min_y, inv_size, 0);
    cx.tris
}

/// Mirrors `mapbox_earcut_2d` input handling + `earcut`, returning
/// source-point indices per triangle in output order.
pub fn earcut(exterior: &[(f64, f64)], holes: &[Vec<(f64, f64)>]) -> Result<Vec<[usize; 3]>, MathError> {
    validate_earcut_input(exterior, holes)?;
    Ok(earcut_indices_unchecked(exterior, holes))
}

/// 2D driver returning coordinates (mirrors `mapbox_earcut_2d`).
pub fn earcut_2d(exterior: &[(f64, f64)], holes: &[Vec<(f64, f64)>]) -> Result<Vec<[(f64, f64); 3]>, MathError> {
    validate_earcut_input(exterior, holes)?;
    if exterior.is_empty() {
        return Ok(vec![]);
    }
    let mut all = exterior.to_vec();
    for h in holes {
        all.extend_from_slice(h);
    }
    Ok(earcut_indices_unchecked(exterior, holes)
        .into_iter()
        .map(|t| [all[t[0]], all[t[1]], all[t[2]]])
        .collect())
}

fn validate_vec3_points(points: &[Vec3], _name: &str) -> Result<(), MathError> {
    for p in points {
        if !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite() {
            return Err(MathError::Value);
        }
    }
    Ok(())
}

fn validate_hole_len_3d(holes: &[Vec<Vec3>]) -> Result<(), MathError> {
    for hole in holes {
        if hole.len() == 2 {
            return Err(MathError::Value);
        }
    }
    Ok(())
}

/// 3D wrapper (mirrors `mapbox_earcut_3d`): flat polygon triangulated
/// in its OCS, lifted back to WCS at the ring elevation.
pub fn earcut_3d(exterior: &[Vec3], holes: &[Vec<Vec3>]) -> Result<Vec<[Vec3; 3]>, MathError> {
    // triangulation.py order: validate exterior, pop closing point, validate holes, filter empties, validate len==2
    validate_vec3_points(exterior, "exterior")?;
    let mut polygon = exterior.to_vec();
    if !polygon.is_empty() && polygon[0].isclose(*polygon.last().unwrap(), 1e-9, 1e-12) {
        polygon.pop();
    }
    let mut holes_3d: Vec<Vec<Vec3>> = Vec::new();
    for hole in holes {
        validate_vec3_points(hole, "hole")?;
        holes_3d.push(hole.clone());
    }
    // filter empties, then validate 2-point holes
    holes_3d.retain(|h| !h.is_empty());
    validate_hole_len_3d(&holes_3d)?;

    let count = polygon.len();
    if count < 3 {
        return Ok(vec![]);
    }
    if count == 3 && holes_3d.is_empty() {
        return Ok(vec![[polygon[0], polygon[1], polygon[2]]]);
    }
    let ocs = Ocs::new(construct3d::safe_normal_vector(&polygon)?);
    let elevation = ocs.from_wcs(polygon[0]).z;
    let mut flat: Vec<(f64, f64)> = Vec::with_capacity(polygon.len());
    for p in &polygon {
        let q = ocs.from_wcs(*p);
        flat.push((q.x, q.y));
    }
    let mut flat_holes: Vec<Vec<(f64, f64)>> = Vec::with_capacity(holes_3d.len());
    for h in &holes_3d {
        let mut fh: Vec<(f64, f64)> = Vec::with_capacity(h.len());
        for p in h {
            let q = ocs.from_wcs(*p);
            fh.push((q.x, q.y));
        }
        flat_holes.push(fh);
    }
    // earcut() validates again but input is already clean; cheap and safe
    let mut out: Vec<[Vec3; 3]> = Vec::new();
    for t in earcut_indices_unchecked(&flat, &flat_holes) {
        let a = flat_index(&flat, &flat_holes, t[0]);
        let b = flat_index(&flat, &flat_holes, t[1]);
        let c = flat_index(&flat, &flat_holes, t[2]);
        out.push([
            ocs.to_wcs(Vec3::from_xyz(a.0, a.1, elevation)),
            ocs.to_wcs(Vec3::from_xyz(b.0, b.1, elevation)),
            ocs.to_wcs(Vec3::from_xyz(c.0, c.1, elevation)),
        ]);
    }
    Ok(out)
}

fn flat_index(flat: &[(f64, f64)], holes: &[Vec<(f64, f64)>], idx: usize) -> (f64, f64) {
    if idx < flat.len() {
        return flat[idx];
    }
    let mut k = idx - flat.len();
    for h in holes {
        if k < h.len() {
            return h[k];
        }
        k -= h.len();
    }
    unreachable!();
}
