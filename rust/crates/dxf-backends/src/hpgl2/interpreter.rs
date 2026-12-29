use std::collections::BTreeSet;

use dxf_math::Vec2;

use super::page::v2;
use super::plotter::Plotter;
use super::properties::Rgb;
use super::tokenizer::{pe_decode, Command};
use crate::pynum::{py_float, py_int, py_int_f, PyErr};

pub struct Interpreter {
    pub errors: Vec<String>,
    pub not_implemented_commands: BTreeSet<String>,
    pub plotter: Plotter,
}

fn to_floats(args: &[Vec<u8>]) -> Vec<f64> {
    args.iter().filter_map(|a| py_float(a)).collect()
}

fn to_ints(args: &[Vec<u8>]) -> Vec<i64> {
    args.iter().filter_map(|a| py_int(a)).collect()
}

fn to_points(values: &[f64]) -> Vec<Vec2> {
    values.chunks_exact(2).map(|c| v2(c[0], c[1])).collect()
}

fn to_float(s: &[u8], default: f64) -> f64 {
    py_float(s).unwrap_or(default)
}

fn to_int(s: &[u8], default: i64) -> i64 {
    py_int(s).unwrap_or(default)
}

/// `max(min(v_max, v), v_min)` with Python's first-wins semantics.
fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    let m = if v < hi { v } else { hi };
    if lo > m {
        lo
    } else {
        m
    }
}

impl Interpreter {
    pub fn new(plotter: Plotter) -> Self {
        Interpreter { errors: vec![], not_implemented_commands: BTreeSet::new(), plotter }
    }

    fn add_error(&mut self, e: &str) {
        self.errors.push(e.to_string());
    }

    pub fn run(&mut self, commands: &[Command]) -> Result<(), PyErr> {
        for c in commands {
            let a = &c.args;
            let handled = match c.name.to_lowercase().as_str() {
                "ft" => self.cmd_ft(a)?,
                "pc" => self.cmd_pc(a),
                "pw" => self.cmd_pw(a),
                "sp" => self.cmd_sp(a),
                "np" => self.cmd_np(a),
                "ip" => self.cmd_ip(a),
                "ir" => self.cmd_ir(a),
                "sc" => self.cmd_sc(a)?,
                "mc" => self.cmd_mc(a),
                "ps" => self.cmd_ps(a),
                "pd" => self.cmd_pd(a)?,
                "pu" => self.cmd_pu(a)?,
                "pa" => self.cmd_pa(a)?,
                "pr" => self.cmd_pr(a)?,
                "ci" => self.cmd_ci(a)?,
                "aa" => self.cmd_arc(a, false)?,
                "ar" => self.cmd_arc(a, true)?,
                "at" => self.cmd_arc3(a, false)?,
                "rt" => self.cmd_arc3(a, true)?,
                "bz" => self.cmd_bezier(a, false)?,
                "br" => self.cmd_bezier(a, true)?,
                "pe" => self.cmd_pe(a)?,
                "pm" => self.cmd_pm(a)?,
                "fp" => self.cmd_fp(a)?,
                "ep" => self.plotter.edge_polygon().map(|_| true)?,
                _ => false,
            };
            if !handled {
                let first = c.name.chars().next();
                if first.map_or(false, |ch| ch.is_ascii_alphabetic()) {
                    self.not_implemented_commands.insert(c.name.clone());
                }
            }
        }
        Ok(())
    }

    fn cmd_ft(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        let (mut fill_type, mut spacing, mut angle) = (1, 0.0, 0.0);
        let values = to_floats(args);
        if !values.is_empty() {
            fill_type = py_int_f(values[0])?;
        }
        if values.len() > 1 {
            spacing = values[1];
        }
        if values.len() > 2 {
            angle = values[2];
        }
        self.plotter.set_fill_type(fill_type, spacing, angle);
        Ok(true)
    }

    fn cmd_pc(&mut self, args: &[Vec<u8>]) -> bool {
        let v = to_ints(args);
        if v.len() == 4 {
            self.plotter.set_pen_color(v[0], Rgb(v[1], v[2], v[3]));
        } else {
            self.add_error("invalid arguments for PC command");
        }
        true
    }

    fn cmd_pw(&mut self, args: &[Vec<u8>]) -> bool {
        if args.is_empty() {
            self.add_error("invalid arguments for PW command");
            return true;
        }
        let width = to_float(&args[0], 0.35);
        let mut index = -1;
        if args.len() > 1 {
            index = to_int(&args[1], index);
        }
        self.plotter.properties.set_pen_width(index, width);
        true
    }

    fn cmd_sp(&mut self, args: &[Vec<u8>]) -> bool {
        if !args.is_empty() {
            self.plotter.properties.set_current_pen(to_int(&args[0], 1));
        }
        true
    }

    fn cmd_np(&mut self, args: &[Vec<u8>]) -> bool {
        if !args.is_empty() {
            self.plotter.properties.set_max_pen_count(to_int(&args[0], 2));
        }
        true
    }

    fn cmd_ip(&mut self, args: &[Vec<u8>]) -> bool {
        if args.is_empty() {
            self.plotter.page.reset_scaling();
            return true;
        }
        let pts = to_points(&to_floats(args));
        if pts.len() > 1 {
            self.plotter.page.set_scaling_points(pts[0], pts[1]);
        } else {
            self.add_error("invalid arguments for IP command");
        }
        true
    }

    fn cmd_ir(&mut self, args: &[Vec<u8>]) -> bool {
        if args.is_empty() {
            self.plotter.page.reset_scaling();
            return true;
        }
        let v = to_floats(args);
        if v.len() == 2 {
            let xp1 = clamp(v[0], 0.0, 100.0);
            let yp1 = clamp(v[1], 0.0, 100.0);
            self.plotter.page.set_scaling_points_relative_1(xp1 / 100.0, yp1 / 100.0);
        } else if v.len() == 4 {
            let c = |i: usize| clamp(v[i], 0.0, 100.0);
            self.plotter.page.set_scaling_points_relative_2(c(0) / 100.0, c(1) / 100.0, c(2) / 100.0, c(3) / 100.0);
        } else {
            self.add_error("invalid arguments for IP command");
        }
        true
    }

    fn cmd_sc(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        if args.is_empty() {
            self.plotter.page.reset_scaling();
            return Ok(true);
        }
        let v = to_floats(args);
        if v.len() < 4 {
            self.add_error("invalid arguments for SC command");
            return Ok(true);
        }
        let mut scaling_type = 0;
        if v.len() > 4 {
            scaling_type = py_int_f(v[4])?;
        }
        if scaling_type == 1 {
            let mut left = 50.0;
            if v.len() > 5 {
                left = clamp(v[5], 0.0, 100.0);
            }
            let mut bottom = 50.0;
            if v.len() > 6 {
                bottom = clamp(v[6], 0.0, 100.0);
            }
            self.plotter.page.set_isotropic_scaling(v[0], v[1], v[2], v[3], left, bottom);
        } else if scaling_type == 2 {
            self.plotter.set_point_factor(v2(v[0], v[2]), v[1], v[3]);
        } else {
            self.plotter.page.set_anisotropic_scaling(v[0], v[1], v[2], v[3]);
        }
        Ok(true)
    }

    fn cmd_mc(&mut self, args: &[Vec<u8>]) -> bool {
        if !args.is_empty() {
            let status = to_int(&args[0], 0);
            self.plotter.has_merge_control = status != 0;
        }
        true
    }

    fn cmd_ps(&mut self, args: &[Vec<u8>]) -> bool {
        let mut length = 1189;
        let mut height = 841;
        if !args.is_empty() {
            length = to_int(&args[0], length);
            height = (length as f64 * 1.5) as i64;
        }
        if args.len() > 1 {
            height = to_int(&args[1], height);
        }
        self.plotter.setup_page(length, height);
        true
    }

    fn cmd_pd(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        self.plotter.pen_down();
        if !args.is_empty() {
            self.plotter.plot_polyline(&to_points(&to_floats(args)))?;
        }
        Ok(true)
    }

    fn cmd_pu(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        self.plotter.pen_up();
        if !args.is_empty() {
            self.plotter.plot_polyline(&to_points(&to_floats(args)))?;
        }
        Ok(true)
    }

    fn cmd_pa(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        self.plotter.is_absolute_mode = true;
        if !args.is_empty() {
            self.plotter.plot_polyline(&to_points(&to_floats(args)))?;
        }
        Ok(true)
    }

    fn cmd_pr(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        self.plotter.is_absolute_mode = false;
        if !args.is_empty() {
            self.plotter.plot_polyline(&to_points(&to_floats(args)))?;
        }
        Ok(true)
    }

    fn cmd_ci(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        if args.is_empty() {
            self.add_error("invalid arguments for CI command");
            return Ok(true);
        }
        self.plotter.push_pen_state();
        self.plotter.pen_down();
        let radius = to_float(&args[0], 1.0);
        let mut chord = 5.0;
        if args.len() > 1 {
            chord = to_float(&args[1], chord);
        }
        self.plotter.plot_abs_circle(radius, chord)?;
        self.plotter.pop_pen_state();
        Ok(true)
    }

    fn cmd_arc(&mut self, args: &[Vec<u8>], relative: bool) -> Result<bool, PyErr> {
        if args.len() < 3 {
            self.add_error("invalid arguments for AR command");
            return Ok(true);
        }
        let x = to_float(&args[0], 0.0);
        let y = to_float(&args[1], 0.0);
        let sweep = to_float(&args[2], 0.0);
        let mut chord = 5.0;
        if args.len() > 3 {
            chord = to_float(&args[3], chord);
        }
        if relative {
            self.plotter.plot_rel_arc(v2(x, y), sweep, chord)?;
        } else {
            self.plotter.plot_abs_arc(v2(x, y), sweep, chord)?;
        }
        Ok(true)
    }

    fn cmd_arc3(&mut self, args: &[Vec<u8>], relative: bool) -> Result<bool, PyErr> {
        if args.len() < 4 {
            self.add_error(if relative { "invalid arguments for RT command" } else { "invalid arguments for AT command" });
            return Ok(true);
        }
        let pts = to_points(&to_floats(args));
        if pts.len() < 2 {
            return Ok(true);
        }
        let mut chord = 5.0;
        if args.len() > 4 {
            chord = to_float(&args[4], chord);
        }
        let r = if relative {
            self.plotter.plot_rel_arc_three_points(pts[0], pts[1], chord)
        } else {
            self.plotter.plot_abs_arc_three_points(pts[0], pts[1], chord)
        };
        match r {
            Err("ZeroDivisionError") => Ok(true),
            other => other.map(|_| true),
        }
    }

    fn cmd_bezier(&mut self, args: &[Vec<u8>], relative: bool) -> Result<bool, PyErr> {
        let mut kind = 0;
        let mut ctrl1 = v2(0.0, 0.0);
        let mut ctrl2 = v2(0.0, 0.0);
        for point in to_points(&to_floats(args)) {
            if kind == 0 {
                ctrl1 = point;
            } else if kind == 1 {
                ctrl2 = point;
            } else if relative {
                self.plotter.plot_rel_cubic_bezier(ctrl1, ctrl2, point)?;
            } else {
                self.plotter.plot_abs_cubic_bezier(ctrl1, ctrl2, point)?;
            }
            kind = (kind + 1) % 3;
        }
        Ok(true)
    }

    fn cmd_pe(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        if args.is_empty() {
            self.add_error("invalid arguments for PE command");
            return Ok(true);
        }
        let data = &args[0];
        let mut pen_down = true;
        let mut absolute = false;
        let mut frac_bits: i64 = 0;
        let mut base: i64 = 64;
        let mut index = 0usize;
        let mut queue: Vec<Vec2> = vec![];
        let p = &mut self.plotter;

        while index < data.len() {
            let ch = data[index];
            if b":<>=7".contains(&ch) {
                index += 1;
                if ch == b':' {
                    let (values, i) = pe_decode(data, 0, base, index)?;
                    index = i;
                    if values.is_empty() {
                        return Err("IndexError");
                    }
                    p.properties.set_current_pen(py_int_f(values[0])?);
                    if values.len() > 1 {
                        queue.extend(to_points(&values[1..]));
                    }
                } else if ch == b'<' {
                    pen_down = false;
                } else if ch == b'>' {
                    let (values, i) = pe_decode(data, 0, base, index)?;
                    index = i;
                    if values.is_empty() {
                        return Err("IndexError");
                    }
                    frac_bits = py_int_f(values[0])?;
                    if values.len() > 1 {
                        queue.extend(to_points(&values[1..]));
                    }
                } else if ch == b'=' {
                    absolute = true;
                } else {
                    base = 32;
                }
            } else {
                let (values, i) = pe_decode(data, frac_bits, base, index)?;
                index = i;
                queue.extend(to_points(&values));
            }

            if !queue.is_empty() {
                p.pen_down();
                if absolute {
                    queue[0] = queue[0].sub(p.user_location);
                }
                if !pen_down {
                    let target = queue.remove(0);
                    p.move_to_rel(target);
                    if queue.is_empty() {
                        p.pen_up();
                    }
                }
                if !queue.is_empty() {
                    p.plot_rel_polyline(&queue)?;
                    queue.clear();
                }
                pen_down = true;
                absolute = false;
            }
        }
        Ok(true)
    }

    fn cmd_pm(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        let mut status = 0;
        if !args.is_empty() {
            status = to_int(&args[0], status);
        }
        if status == 2 {
            self.plotter.exit_polygon_mode()?;
        } else {
            self.plotter.enter_polygon_mode(status)?;
        }
        Ok(true)
    }

    fn cmd_fp(&mut self, args: &[Vec<u8>]) -> Result<bool, PyErr> {
        let mut method = 0;
        if !args.is_empty() {
            let v = to_int(&args[0], 0);
            method = if v == 0 || v == 1 { v } else { 0 };
        }
        self.plotter.fill_polygon(method)?;
        Ok(true)
    }
}
