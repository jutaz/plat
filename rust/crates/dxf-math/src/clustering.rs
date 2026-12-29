//! Port of `ezdxf.math.clustering` (`dbscan`; `k_means` follows).
//!
//! Set processing order mirrors the oracle structure (seed, expand via
//! sphere neighbors) but iterates point indices in order rather than
//! CPython set-pop order; the parity fixtures prove the partition does
//! not depend on that order (shuffle-stability check in the test).

use crate::constructions::GeoError;
use crate::pyrandom::{sample_indices, vec_hash, Mt19937};
use crate::rtree::RTree;
use crate::Vec3;
use std::collections::{BTreeSet, HashMap, HashSet};

fn bits(p: Vec3) -> [u64; 3] {
    [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
}

/// Mirrors `dbscan(points, radius=..., min_points=..., max_node_size=...)`.
/// Returns clusters in formation order; the caller compares
/// order-insensitively.
pub fn dbscan(
    points: Vec<Vec3>,
    radius: f64,
    min_points: usize,
    max_node_size: usize,
) -> Result<Vec<Vec<Vec3>>, GeoError> {
    if min_points < 2 {
        return Err(GeoError::Value);
    }
    // `set(points)`: dedup by exact coordinates, first occurrence wins
    // for the representative (equal coordinates are interchangeable).
    let mut uniq: Vec<Vec3> = vec![];
    let mut seen: HashSet<[u64; 3]> = HashSet::new();
    for p in points {
        if seen.insert(bits(p)) {
            uniq.push(p);
        }
    }
    let tree = RTree::new(uniq.clone(), max_node_size)?;
    let index_of: HashMap<[u64; 3], usize> =
        uniq.iter().enumerate().map(|(i, p)| (bits(*p), i)).collect();

    let neighbors = |chk: Vec3| -> Result<HashSet<usize>, GeoError> {
        Ok(tree.points_in_sphere(chk, radius)?
            .into_iter()
            .map(|p| index_of[&bits(p)])
            .collect())
    };

    let mut remaining: BTreeSet<usize> = (0..uniq.len()).collect();
    let mut clusters: Vec<BTreeSet<usize>> = vec![];
    while let Some(&seed) = remaining.iter().next() {
        remaining.remove(&seed);
        let mut todo: BTreeSet<usize> = [seed].into_iter().collect();
        let mut cluster: BTreeSet<usize> = [seed].into_iter().collect();
        while let Some(&chk) = todo.iter().next() {
            todo.remove(&chk);
            let nbrs = neighbors(uniq[chk])?;
            if nbrs.len() < min_points {
                continue;
            }
            cluster.insert(chk);
            remaining.remove(&chk);
            for n in nbrs {
                if remaining.contains(&n) {
                    todo.insert(n);
                }
            }
        }
        clusters.push(cluster);
    }
    Ok(clusters
        .into_iter()
        .map(|c| c.into_iter().map(|i| uniq[i]).collect())
        .collect())
}

/// Cython `Vec3.__lt__` order (x, then y) for the convergence sort.
fn cython_sort(points: &mut [Vec3]) {
    points.sort_by(|a, b| {
        a.x.partial_cmp(&b.x)
            .unwrap()
            .then_with(|| a.y.partial_cmp(&b.y).unwrap())
    });
}

/// Mirrors `k_means(points, k, max_iter)`. `seed` selects the same
/// draws as `random.seed(seed)` + `random.sample` on the oracle side;
/// only non-negative int seeds are supported.
pub fn k_means(
    points: Vec<Vec3>,
    k: usize,
    max_iter: usize,
    seed: u128,
    seed_bits: u32,
) -> Result<Vec<Vec<Vec3>>, GeoError> {
    if !(1 < k && k < points.len()) {
        return Err(GeoError::Value);
    }
    let mut rng = Mt19937::seed_int(seed, seed_bits);

    // Centroid groups: insertion-ordered like the oracle dict, keyed by
    // exact coordinate bits (matches Vec3 hash/eq collapsing).
    struct Groups {
        order: Vec<[u64; 3]>,
        pos: HashMap<[u64; 3], usize>,
        members: Vec<Vec<usize>>,
    }
    impl Groups {
        fn new() -> Groups {
            Groups { order: vec![], pos: HashMap::new(), members: vec![] }
        }
        fn add(&mut self, key: [u64; 3], point: usize) {
            match self.pos.get(&key) {
                Some(&at) => self.members[at].push(point),
                None => {
                    self.pos.insert(key, self.order.len());
                    self.order.push(key);
                    self.members.push(vec![point]);
                }
            }
        }
    }

    let classify = |centroids: &[Vec3]| -> Groups {
        let tree = RTree::new(centroids.to_vec(), 5).expect("centroids");
        let by_bits: HashMap<[u64; 3], [u64; 3]> =
            centroids.iter().map(|c| (bits(*c), bits(*c))).collect();
        let mut groups = Groups::new();
        for (pi, p) in points.iter().enumerate() {
            let (nn, _) = match tree.nearest_neighbor(*p) { Ok(v) => v, Err(e) => return groups };
            groups.add(by_bits[&bits(nn)], pi);
        }
        groups
    };
    let signature = |groups: &Groups| -> Vec<i64> {
        let mut sigs: Vec<i64> = groups
            .members
            .iter()
            .map(|m| {
                let mut pts: Vec<Vec3> = m.iter().map(|&i| points[i]).collect();
                cython_sort(&mut pts);
                pts.iter().map(|p| vec_hash(*p)).fold(0i64, |a, h| a ^ h)
            })
            .collect();
        sigs.sort_unstable();
        sigs
    };

    let initial: Vec<Vec3> = sample_indices(&mut rng, points.len(), k)
        .into_iter()
        .map(|i| points[i])
        .collect();
    let mut groups = classify(&initial);
    for _ in 0..max_iter {
        // Recenter: `Vec3.sum(cluster) / len` in cluster order, then
        // refill from `random.sample` when clusters collapsed.
        let mut next: Vec<Vec3> = groups
            .members
            .iter()
            .map(|m| {
                let mut s = Vec3::new();
                for &i in m {
                    s = s.add(points[i]);
                }
                s.div(m.len() as f64)
            })
            .collect();
        if groups.order.len() < k {
            for i in sample_indices(&mut rng, points.len(), k - groups.order.len()) {
                next.push(points[i]);
            }
        }
        let fresh = classify(&next);
        if signature(&fresh) == signature(&groups) {
            // Oracle breaks WITHOUT adopting the fresh clusters.
            break;
        }
        groups = fresh;
    }
    Ok(groups.members.into_iter().map(|m| m.into_iter().map(|i| points[i]).collect()).collect())
}

/// Mirrors `average_intra_cluster_distance` (float mean; the oracle
/// uses exact rational `statistics.mean`, compared at tolerance).
pub fn average_intra_cluster_distance(clusters: &[Vec<Vec3>]) -> f64 {
    let mut ds = vec![];
    for c in clusters {
        for (i, p) in c.iter().enumerate() {
            for q in &c[i + 1..] {
                ds.push(p.distance(*q));
            }
        }
    }
    ds.iter().sum::<f64>() / ds.len() as f64
}

/// Mirrors `average_cluster_radius` (float mean, same caveat).
pub fn average_cluster_radius(clusters: &[Vec<Vec3>]) -> f64 {
    let rs: Vec<f64> = clusters
        .iter()
        .map(|c| {
            crate::construct3d::spherical_envelope(c)
                .map(|(_, r)| r)
                .unwrap_or(0.0)
        })
        .collect();
    rs.iter().sum::<f64>() / rs.len() as f64
}
