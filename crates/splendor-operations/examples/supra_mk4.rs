//! Deep-blue A80 (Supra Mk4) study, built only through public operations: lofted bodywork,
//! glazing and trim, Boolean wheel openings and intake, primitive lamps and hubs.
//! A visual study, not Toyota CAD. Fresh SPLENDOR_DATA_DIR required.
//!
//! Millimetres, X forward, Y left, Z up, ground at z = 0.
use serde_json::{json, Value};
use splendor_operations::Engine;
use splendor_scene::MaterialDef;
use std::f64::consts::{FRAC_1_SQRT_2 as HALF_SQRT, TAU};
use std::time::Instant;

const SCENE: &str = "supra_mk4";
const SIDES: [(&str, f64); 2] = [("left", 1.0), ("right", -1.0)];
const FRONT_AXLE: f64 = 1300.0;
const REAR_AXLE: f64 = -1250.0;
const WHEEL_Z: f64 = 320.0;
const ARCH_RADIUS: f64 = 385.0;

/// Lower body stations `[x, floor z, half width, shoulder z, centreline z]`, rear first.
const BODY: &[[f64; 5]] = &[
    [-2225.0, 360.0, 715.0, 855.0, 872.0],
    [-2185.0, 335.0, 765.0, 880.0, 897.0],
    [-2100.0, 300.0, 815.0, 905.0, 918.0],
    [-1900.0, 250.0, 868.0, 925.0, 933.0],
    [-1600.0, 200.0, 898.0, 935.0, 930.0],
    [-1250.0, 185.0, 905.0, 935.0, 915.0],
    [-800.0, 180.0, 895.0, 915.0, 895.0],
    [-300.0, 180.0, 880.0, 890.0, 885.0],
    [300.0, 180.0, 876.0, 880.0, 885.0],
    [700.0, 180.0, 878.0, 862.0, 885.0],
    [1000.0, 180.0, 885.0, 846.0, 852.0],
    [1300.0, 180.0, 892.0, 832.0, 815.0],
    [1500.0, 180.0, 888.0, 815.0, 790.0],
    [1750.0, 180.0, 875.0, 762.0, 746.0],
    [1950.0, 176.0, 840.0, 702.0, 698.0],
    [2080.0, 172.0, 780.0, 652.0, 655.0],
    [2170.0, 195.0, 680.0, 585.0, 610.0],
    [2228.0, 250.0, 470.0, 500.0, 540.0],
];

/// Cabin stations `[x, belt z, half width at belt, roof z, roof half width]`, rear first.
const CABIN: &[[f64; 5]] = &[
    [-1580.0, 912.0, 660.0, 915.0, 430.0],
    [-1450.0, 920.0, 700.0, 978.0, 455.0],
    [-1300.0, 916.0, 722.0, 1045.0, 478.0],
    [-1100.0, 910.0, 735.0, 1125.0, 495.0],
    [-900.0, 904.0, 745.0, 1192.0, 510.0],
    [-700.0, 898.0, 750.0, 1242.0, 520.0],
    [-450.0, 890.0, 752.0, 1270.0, 525.0],
    [-200.0, 882.0, 752.0, 1278.0, 530.0],
    [20.0, 878.0, 750.0, 1250.0, 532.0],
    [220.0, 876.0, 748.0, 1188.0, 540.0],
    [420.0, 874.0, 742.0, 1090.0, 550.0],
    [620.0, 872.0, 735.0, 975.0, 560.0],
    [760.0, 858.0, 720.0, 872.0, 560.0],
];

type P = [f64; 3];

#[derive(Clone, Copy)]
enum Finish {
    Paint,
    Glass,
    Trim,
    Rubber,
    Alloy,
    Chrome,
    Rotor,
    Caliper,
    Housing,
    Lens,
    Red,
    Smoked,
    Amber,
    White,
    Plate,
}

impl Finish {
    fn material(self) -> MaterialDef {
        let (id, color, metallic, roughness) = match self {
            Finish::Paint => ("deep_blue_pearl", [0.003, 0.02, 0.16, 1.0], 0.6, 0.28),
            Finish::Glass => ("smoked_glass", [0.025, 0.035, 0.05, 1.0], 0.75, 0.04),
            Finish::Trim => ("satin_black", [0.005, 0.005, 0.006, 1.0], 0.0, 0.7),
            Finish::Rubber => ("tyre_rubber", [0.005, 0.005, 0.005, 1.0], 0.0, 0.85),
            Finish::Alloy => ("cast_alloy", [0.52, 0.54, 0.57, 1.0], 0.9, 0.3),
            Finish::Chrome => ("chrome", [0.78, 0.8, 0.83, 1.0], 1.0, 0.1),
            Finish::Rotor => ("brake_rotor", [0.17, 0.17, 0.18, 1.0], 0.85, 0.45),
            Finish::Caliper => ("red_caliper", [0.35, 0.008, 0.008, 1.0], 0.4, 0.3),
            Finish::Housing => ("lamp_housing", [0.012, 0.015, 0.02, 1.0], 0.7, 0.25),
            Finish::Lens => ("clear_lens", [0.25, 0.3, 0.38, 0.14], 0.0, 0.02),
            Finish::Red => ("tail_red", [0.3, 0.002, 0.004, 1.0], 0.3, 0.12),
            Finish::Smoked => ("smoked_red", [0.03, 0.002, 0.002, 1.0], 0.5, 0.08),
            Finish::Amber => ("amber", [0.85, 0.27, 0.0, 1.0], 0.2, 0.18),
            Finish::White => ("lamp_white", [0.75, 0.78, 0.8, 1.0], 0.3, 0.15),
            Finish::Plate => ("plate_white", [0.72, 0.73, 0.7, 1.0], 0.0, 0.55),
        };
        let mut m = MaterialDef::default_neutral();
        m.id = id.into();
        m.name = id.replace('_', " ");
        m.base_color = color;
        m.metallic = metallic;
        m.roughness = roughness;
        match self {
            Finish::Lens => m.alpha_mode = "BLEND".into(),
            Finish::Red => m.emissive = [0.06, 0.0, 0.0],
            Finish::Amber => m.emissive = [0.06, 0.018, 0.0],
            _ => {}
        }
        m
    }
}

struct Builder<'a> {
    engine: &'a Engine,
    log: Vec<Value>,
}

impl Builder<'_> {
    fn call(&mut self, tool: &str, mut args: Value) -> Value {
        args["scene_id"] = json!(SCENE);
        if let Ok(s) = self.engine.scene(SCENE, "main") {
            args["expected_scene_version"] = json!(s.version_id);
        }
        let now = Instant::now();
        let r = self.engine.invoke(tool, args);
        self.log.push(
            json!({"tool":tool,"elapsed_ms":now.elapsed().as_secs_f64()*1000.,"error":r.error}),
        );
        assert!(r.error.is_none(), "{tool}: {:?}", r.error);
        r.data.unwrap()
    }

    fn paint(&mut self, id: &str, finish: Finish) {
        self.call(
            "material.assign",
            json!({"entity_id": id, "material": finish.material()}),
        );
    }

    fn solid(&mut self, id: &str, sections: &[Vec<P>], closed: bool, subdivisions: [u32; 2]) {
        // Round to 10 µm so requests stay small and reproducible.
        let sections: Vec<Vec<P>> = sections
            .iter()
            .map(|ring| ring.iter().map(|p| p.map(round)).collect())
            .collect();
        self.call(
            "geometry.loft",
            json!({"entity_id": id, "name": id.replace('_', " "), "tags": [SCENE],
                   "sections": sections, "closed": closed, "subdivisions": subdivisions}),
        );
    }

    fn loft(&mut self, id: &str, finish: Finish, sections: Vec<Vec<P>>) {
        self.solid(id, &sections, false, [1, 1]);
        self.paint(id, finish);
    }

    fn primitive(&mut self, id: &str, finish: Finish, spec: Value, at: P, rotation: [f64; 4]) {
        self.call(
            "geometry.primitive.create",
            json!({"entity_id": id, "name": id.replace('_', " "), "tags": [SCENE], "spec": spec}),
        );
        self.place(id, at, rotation);
        self.paint(id, finish);
    }

    fn place(&mut self, id: &str, at: P, rotation: [f64; 4]) {
        self.call(
            "geometry.transform",
            json!({"entity_id": id,
                   "transform": {"translation": at, "rotation": rotation, "scale": [1, 1, 1]}}),
        );
    }

    fn cylinder(&mut self, id: &str, finish: Finish, [radius, height]: [f64; 2], at: P, axis: P) {
        let spec =
            json!({"primitive": "cylinder", "radius": radius, "height": height, "segments": 28});
        self.primitive(id, finish, spec, at, aim(axis));
    }

    fn ring(&mut self, id: &str, finish: Finish, [major, minor]: [f64; 2], at: P, axis: P) {
        let spec = json!({"primitive": "torus", "major_radius": major, "minor_radius": minor,
                          "major_segments": 28, "minor_segments": 8});
        self.primitive(id, finish, spec, at, aim(axis));
    }

    fn subtract(&mut self, target: &str, tool: &str) {
        self.call(
            "geometry.boolean",
            json!({"lhs": target, "rhs": tool, "operation": "difference"}),
        );
    }
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn offset(p: P, direction: P, distance: f64) -> P {
    std::array::from_fn(|k| p[k] + direction[k] * distance)
}

fn minus(a: P, b: P) -> P {
    offset(a, b, -1.0)
}

fn cross(a: P, b: P) -> P {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: P) -> P {
    let length = a.iter().map(|v| v * v).sum::<f64>().sqrt();
    a.map(|v| v / length)
}

/// Rotation taking +Z to the direction `n`.
fn aim(n: P) -> [f64; 4] {
    let n = unit(n);
    if n[2] < -0.999_999 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let q = [-n[1], n[0], 0.0, 1.0 + n[2]];
    let length = q.iter().map(|v| v * v).sum::<f64>().sqrt();
    q.map(|v| v / length)
}

/// Monotone cubic interpolation of column `k` of a station table at `x`.
fn station(rows: &[[f64; 5]], k: usize, x: f64) -> f64 {
    let n = rows.len();
    let x = x.clamp(rows[0][0], rows[n - 1][0]);
    let i = rows.windows(2).position(|w| x <= w[1][0]).unwrap_or(n - 2);
    let secant = |j: usize| (rows[j + 1][k] - rows[j][k]) / (rows[j + 1][0] - rows[j][0]);
    let slope = |j: usize| match j {
        0 => secant(0),
        j if j == n - 1 => secant(n - 2),
        j => {
            let (a, b) = (secant(j - 1), secant(j));
            if a * b <= 0.0 {
                0.0
            } else {
                2.0 * a * b / (a + b)
            }
        }
    };
    let h = rows[i + 1][0] - rows[i][0];
    let t = (x - rows[i][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    rows[i][k] * (2.0 * t3 - 3.0 * t2 + 1.0)
        + slope(i) * h * (t3 - 2.0 * t2 + t)
        + rows[i + 1][k] * (3.0 * t2 - 2.0 * t3)
        + slope(i + 1) * h * (t3 - t2)
}

/// Centripetal Catmull-Rom through half a cross-section `(|y|, z)` ending on the
/// centreline, at control-point parameter `t`. `centred` if it also starts there.
fn profile(p: &[[f64; 2]], t: f64, centred: bool) -> [f64; 2] {
    let n = p.len();
    let i = (t.max(0.0) as usize).min(n - 2);
    let u = t - i as f64;
    let mirror = |a: [f64; 2]| [-a[0], a[1]];
    let before = if i > 0 {
        p[i - 1]
    } else if centred {
        mirror(p[1])
    } else {
        [2.0 * p[0][0] - p[1][0], 2.0 * p[0][1] - p[1][1]]
    };
    let after = if i + 2 < n {
        p[i + 2]
    } else {
        mirror(p[n - 2])
    };
    let (a, b) = (p[i], p[i + 1]);
    let knot = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]).sqrt().max(1e-6);
    let (d0, d1, d2) = (knot(before, a), knot(a, b), knot(b, after));
    std::array::from_fn(|k| {
        let m1 = d1 * ((a[k] - before[k]) / d0 - (b[k] - before[k]) / (d0 + d1)) + (b[k] - a[k]);
        let m2 = (b[k] - a[k]) - d1 * ((after[k] - a[k]) / (d1 + d2) - (after[k] - b[k]) / d2);
        let (u2, u3) = (u * u, u * u * u);
        a[k] * (2.0 * u3 - 3.0 * u2 + 1.0)
            + m1 * (u3 - 2.0 * u2 + u)
            + b[k] * (3.0 * u2 - 2.0 * u3)
            + m2 * (u3 - u2)
    })
}

/// The two lofted surfaces that glazing, lamps and panel lines lie on.
#[derive(Clone, Copy, PartialEq)]
enum Shell {
    /// Parameter `t` runs from the floor centreline (0) over the widest point (4) and the
    /// shoulder (7) to the top centreline (10).
    Body,
    /// `t` runs from just below the belt (0) up the side glass to the roof edge (4) and the
    /// roof centreline (6).
    Cabin,
}

impl Shell {
    fn section(self, x: f64) -> Vec<[f64; 2]> {
        let rows = match self {
            Shell::Body => BODY,
            Shell::Cabin => CABIN,
        };
        let [a, w, b, c] = [1, 2, 3, 4].map(|k| station(rows, k, x));
        match self {
            Shell::Body => {
                let (floor, shoulder, crown) = (a, b, c);
                vec![
                    [0.0, floor],
                    [0.70 * w, floor],
                    [0.92 * w, floor + 20.0],
                    [0.985 * w, floor + 85.0],
                    [w, floor + 0.45 * (shoulder - floor)],
                    [0.99 * w, shoulder - 110.0],
                    [0.955 * w, shoulder - 45.0],
                    [0.86 * w, shoulder],
                    [0.66 * w, shoulder + 0.35 * (crown - shoulder) - 4.0],
                    [0.36 * w, crown - 5.0],
                    [0.0, crown],
                ]
            }
            Shell::Cabin => {
                let (belt, roof, roof_width) = (a, b, c);
                let h = roof - belt;
                vec![
                    [w, belt - 60.0],
                    [w - 6.0, belt + 5.0],
                    [w - 0.30 * (w - roof_width), belt + 0.36 * h],
                    [w - 0.68 * (w - roof_width), belt + 0.70 * h],
                    [roof_width, belt + 0.90 * h],
                    [0.62 * roof_width, roof - 0.035 * h],
                    [0.0, roof],
                ]
            }
        }
    }

    fn at(self, x: f64, t: f64, side: f64) -> P {
        let [y, z] = profile(&self.section(x), t, self == Shell::Body);
        [x, side * y, z]
    }

    fn normal(self, x: f64, t: f64, side: f64) -> P {
        let last = if self == Shell::Body { 10.0 } else { 6.0 };
        let along = minus(self.at(x + 1.0, t, side), self.at(x - 1.0, t, side));
        let around = minus(
            self.at(x, (t + 0.005).min(last), side),
            self.at(x, (t - 0.005).max(0.0), side),
        );
        let n = unit(cross(along, around));
        let core = if self == Shell::Body { 500.0 } else { 850.0 };
        let out = minus(self.at(x, t, side), [x, 0.0, core]);
        if n.iter().zip(out).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
            n.map(|v| -v)
        } else {
            n
        }
    }

    /// Closed cross-section rings, `steps[i]` samples between control points `i` and `i+1`.
    fn rings(self, xs: &[f64], steps: &[usize]) -> Vec<Vec<P>> {
        let ts: Vec<f64> = steps
            .iter()
            .enumerate()
            .flat_map(|(i, &n)| (0..n).map(move |k| i as f64 + k as f64 / n as f64))
            .chain([steps.len() as f64])
            .collect();
        xs.iter()
            .map(|&x| {
                let up = ts.iter().map(|&t| self.at(x, t, 1.0));
                let down = ts
                    .iter()
                    .rev()
                    .skip(1)
                    .filter(|&&t| !(self == Shell::Body && t == 0.0))
                    .map(|&t| self.at(x, t, -1.0));
                up.chain(down).collect()
            })
            .collect()
    }

    /// A thin shell from `inner` to `outer` mm along the normal. `outline` maps the unit
    /// square to `(x, t, side)`.
    fn patch(
        self,
        cells: [usize; 2],
        [inner, outer]: [f64; 2],
        outline: impl Fn(f64, f64) -> (f64, f64, f64),
    ) -> Vec<Vec<P>> {
        (0..=cells[0])
            .map(|i| {
                let u = i as f64 / cells[0] as f64;
                let points: Vec<(P, P)> = (0..=cells[1])
                    .map(|j| {
                        let (x, t, side) = outline(u, j as f64 / cells[1] as f64);
                        (self.at(x, t, side), self.normal(x, t, side))
                    })
                    .collect();
                points
                    .iter()
                    .map(|&(p, n)| offset(p, n, outer))
                    .chain(points.iter().rev().map(|&(p, n)| offset(p, n, inner)))
                    .collect()
            })
            .collect()
    }

    /// The point of the cabin or body where `y` is reached, searching `t` in `range`.
    fn t_at_y(self, x: f64, y: f64, [mut low, mut high]: [f64; 2]) -> f64 {
        for _ in 0..40 {
            let mid = (low + high) / 2.0;
            if self.at(x, mid, 1.0)[1] > y {
                low = mid;
            } else {
                high = mid;
            }
        }
        low
    }
}

/// Half width of the body side at height `z`.
fn side_y(x: f64, z: f64) -> f64 {
    let (mut low, mut high) = (2.0, 7.0);
    for _ in 0..40 {
        let mid = (low + high) / 2.0;
        if Shell::Body.at(x, mid, 1.0)[2] < z {
            low = mid;
        } else {
            high = mid;
        }
    }
    Shell::Body.at(x, low, 1.0)[1]
}

/// A windscreen-like outline across the whole car: `v` runs from the right edge over the
/// roof centreline to the left edge, both at cabin parameter `edge`.
fn across(x: f64, edge: f64, v: f64) -> (f64, f64, f64) {
    let s = 2.0 * v - 1.0;
    (x, 6.0 - (6.0 - edge) * s.abs(), s.signum())
}

/// A rounded marking on the body around `(x, t)` with half extents `(rx, rt)`.
fn oval(x: f64, t: f64, [rx, rt]: [f64; 2], side: f64) -> impl Fn(f64, f64) -> (f64, f64, f64) {
    move |u, v| {
        let a = 2.0 * u - 1.0;
        let half = rt * (1.0 - a.powi(4)).max(0.12).sqrt();
        (x - rx * a, t + half * (2.0 * v - 1.0), side)
    }
}

fn ellipse(a: f64, b: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
            [a * c, b * s]
        })
        .collect()
}

/// Rounded rectangle of half extents `a` by `b` as `n` points.
fn rounded(a: f64, b: f64, n: usize) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let angle = TAU * (i as f64 + 0.5) / n as f64;
            let (s, c) = angle.sin_cos();
            let power = |v: f64| v.signum() * v.abs().sqrt();
            [a * power(c), b * power(s)]
        })
        .collect()
}

/// Rings in the YZ plane at each `x`, around `(y, z)`.
fn prism_x(xs: &[f64], ring: &[[f64; 2]], y: f64, z: f64) -> Vec<Vec<P>> {
    xs.iter()
        .map(|&x| ring.iter().map(|[a, b]| [x, y + a, z + b]).collect())
        .collect()
}

/// Rings of `(radius, axial)` points swept about the wheel axis, axial positive outboard.
/// A full turn gives `steps` sections for a closed loft, an arc `steps + 1`.
fn revolved(
    centre: P,
    side: f64,
    ring: &[[f64; 2]],
    [from, to]: [f64; 2],
    steps: usize,
) -> Vec<Vec<P>> {
    let count = if to - from >= 360.0 { steps } else { steps + 1 };
    (0..count)
        .map(|i| {
            let (s, c) = (from + (to - from) * i as f64 / steps as f64)
                .to_radians()
                .sin_cos();
            ring.iter()
                .map(|&[r, axial]| {
                    [
                        centre[0] + r * c,
                        centre[1] + side * axial,
                        centre[2] + r * s,
                    ]
                })
                .collect()
        })
        .collect()
}

fn bodywork(b: &mut Builder) {
    use Finish::*;
    let stations = [
        -2225., -2210., -2185., -2140., -2080., -2000., -1900., -1780., -1660., -1540., -1420.,
        -1300., -1180., -1050., -900., -750., -600., -450., -300., -150., 0., 150., 300., 450.,
        600., 700., 820., 940., 1060., 1180., 1300., 1420., 1540., 1650., 1750., 1850., 1950.,
        2020., 2080., 2130., 2170., 2200., 2218., 2228.,
    ];
    b.loft(
        "body_shell",
        Paint,
        Shell::Body.rings(&stations, &[1, 1, 2, 3, 3, 2, 3, 3, 3, 2]),
    );
    // Wheel openings: one cutter per wheel, so the middle of the car stays solid.
    for (axle, x) in [("front", FRONT_AXLE), ("rear", REAR_AXLE)] {
        for (side, sign) in SIDES {
            let id = format!("{axle}_{side}_arch_cutter");
            b.call(
                "geometry.primitive.create",
                json!({"entity_id": id, "spec": {"primitive": "cylinder",
                       "radius": ARCH_RADIUS, "height": 440, "segments": 48}}),
            );
            b.place(
                &id,
                [x, sign * 780.0, WHEEL_Z],
                [HALF_SQRT, 0.0, 0.0, HALF_SQRT],
            );
            b.subtract("body_shell", &id);
        }
    }
    // Central intake: a recess with a dark grille behind it.
    let mouth = [
        [-375., 272.],
        [375., 272.],
        [405., 304.],
        [345., 400.],
        [300., 418.],
        [-300., 418.],
        [-345., 400.],
        [-405., 304.],
    ];
    b.solid(
        "intake_cutter",
        &prism_x(&[2140., 2300.], &mouth, 0.0, 0.0),
        false,
        [1, 1],
    );
    b.subtract("body_shell", "intake_cutter");
    b.loft(
        "intake_grille",
        Trim,
        prism_x(&[2140., 2147.], &mouth, 0.0, 0.0),
    );

    let cabin_stations = [
        -1580., -1520., -1440., -1340., -1220., -1100., -960., -820., -680., -540., -400., -260.,
        -120., 20., 140., 260., 380., 500., 610., 700., 760.,
    ];
    b.loft(
        "cabin",
        Paint,
        Shell::Cabin.rings(&cabin_stations, &[1, 2, 3, 3, 3, 3]),
    );
}

fn glazing(b: &mut Builder) {
    use Finish::*;
    let glass = [-8.0, 5.0];
    b.loft(
        "windscreen",
        Glass,
        Shell::Cabin.patch([16, 24], glass, |u, v| {
            across(lerp(700., 45., u), lerp(1.8, 4.1, u), v)
        }),
    );
    b.loft(
        "rear_hatch_glass",
        Glass,
        Shell::Cabin.patch([20, 24], glass, |u, v| {
            across(lerp(-575., -1420., u), lerp(4.05, 2.9, u), v)
        }),
    );
    for (side, sign) in SIDES {
        b.loft(
            &format!("{side}_door_window"),
            Glass,
            Shell::Cabin.patch([16, 10], glass, |u, v| {
                let t = lerp(1.15, 3.65, v);
                let x = lerp(lerp(480., -10., v), -500., u);
                (x, t, sign)
            }),
        );
        b.loft(
            &format!("{side}_quarter_window"),
            Glass,
            Shell::Cabin.patch([12, 10], glass, |u, v| {
                (
                    lerp(-590., lerp(-1150., -800., v), u),
                    lerp(1.15, 3.65, v),
                    sign,
                )
            }),
        );
        b.loft(
            &format!("{side}_b_pillar_trim"),
            Trim,
            Shell::Cabin.patch([2, 10], [-6.0, 4.0], |u, v| {
                (lerp(-505., -585., u), lerp(1.15, 3.7, v), sign)
            }),
        );
        b.loft(
            &format!("{side}_roof_seam"),
            Trim,
            Shell::Cabin.patch([8, 1], [-5.0, 3.0], |u, v| {
                (lerp(20., -510., u), lerp(3.98, 4.04, v), sign)
            }),
        );
    }
    // Targa roof panel outline.
    for (id, x) in [("front_roof_seam", 20.0), ("rear_roof_seam", -510.0)] {
        b.loft(
            id,
            Trim,
            Shell::Cabin.patch([1, 20], [-5.0, 3.0], |u, v| across(x - 9.0 * u, 3.98, v)),
        );
    }
    // Wipers parked at the foot of the windscreen.
    for (id, [x0, y0], [x1, y1]) in [
        ("driver_wiper", [690.0, -60.0], [585.0, 430.0]),
        ("passenger_wiper", [695.0, -560.0], [610.0, -110.0]),
    ] {
        let at = |s: f64| {
            let (x, y) = (lerp(x0, x1, s), lerp(y0, y1, s));
            let t = Shell::Cabin.t_at_y(x, y.abs(), [1.0, 6.0]);
            let side = if y < 0.0 { -1.0 } else { 1.0 };
            (
                offset(
                    Shell::Cabin.at(x, t, side),
                    Shell::Cabin.normal(x, t, side),
                    9.0,
                ),
                Shell::Cabin.normal(x, t, side),
            )
        };
        let sections = (0..=6)
            .map(|i| {
                let s = f64::from(i) / 6.0;
                let (p, n) = at(s);
                let ahead = minus(at(s + 0.01).0, at(s - 0.01).0);
                let side = unit(cross(n, ahead));
                [[-6.0, -4.0], [6.0, -4.0], [4.0, 5.0], [-4.0, 5.0]]
                    .iter()
                    .map(|[a, h]| offset(offset(p, side, *a), n, *h))
                    .collect()
            })
            .collect();
        b.loft(id, Trim, sections);
    }
}

fn front(b: &mut Builder) {
    use Finish::*;
    let headlight = |u: f64, v: f64| {
        let low = lerp(6.35, 7.55, u.powf(1.4));
        let high = lerp(8.75, 8.3, u);
        // The inboard front corner is rounded off.
        (lerp(2188. - 60. * v * v, 1770., u), lerp(low, high, v))
    };
    for (side, sign) in SIDES {
        b.loft(
            &format!("{side}_headlight_housing"),
            Housing,
            Shell::Body.patch([14, 10], [-10.0, 4.0], |u, v| {
                let (x, t) = headlight(u, v);
                (x, t, sign)
            }),
        );
        for (j, u) in [0.18, 0.45, 0.72].into_iter().enumerate() {
            let (x, t) = headlight(u, 0.5);
            let (p, n) = (Shell::Body.at(x, t, sign), Shell::Body.normal(x, t, sign));
            b.ring(
                &format!("{side}_projector_ring_{j}"),
                Chrome,
                [46.0, 7.0],
                offset(p, n, 8.0),
                n,
            );
            b.cylinder(
                &format!("{side}_projector_{j}"),
                White,
                [31.0, 8.0],
                offset(p, n, 8.0),
                n,
            );
        }
        b.loft(
            &format!("{side}_headlight_lens"),
            Lens,
            Shell::Body.patch([14, 10], [17.0, 20.0], |u, v| {
                let (x, t) = headlight(u, v);
                (x, t, sign)
            }),
        );
        b.loft(
            &format!("{side}_turn_signal"),
            Amber,
            Shell::Body.patch([8, 4], [-6.0, 5.0], oval(2150., 4.6, [42., 0.24], sign)),
        );
        b.loft(
            &format!("{side}_side_intake"),
            Trim,
            Shell::Body.patch([8, 8], [-6.0, 4.0], oval(2158., 3.05, [44., 0.72], sign)),
        );
        b.loft(
            &format!("{side}_side_marker"),
            Amber,
            Shell::Body.patch([8, 2], [-6.0, 4.0], oval(1735., 4.75, [34., 0.13], sign)),
        );
    }
    // Front lip following the nose, just inside the widest part of the bumper.
    let mut path: Vec<[f64; 2]> = [1880., 1990., 2090., 2160., 2205.]
        .iter()
        .map(|&x| [x, 0.955 * station(BODY, 2, x)])
        .chain([[2226., 300.]])
        .collect();
    let mirrored: Vec<[f64; 2]> = path.iter().rev().map(|&[x, y]| [x, -y]).collect();
    path.push([2232., 0.]);
    path.extend(mirrored);
    let lip = [
        [-60., -18.],
        [-12., -24.],
        [9., -10.],
        [6., 10.],
        [-20., 18.],
        [-60., 14.],
    ];
    let sections: Vec<Vec<P>> = (0..path.len())
        .map(|i| {
            let [x, y] = path[i];
            let [ax, ay] = path[i.saturating_sub(1)];
            let [bx, by] = path[(i + 1).min(path.len() - 1)];
            let [nx, ny, _] = unit([ay - by, bx - ax, 0.0]);
            let floor = station(BODY, 1, x);
            lip.iter()
                .map(|[a, h]| [x + a * nx, y + a * ny, floor + h])
                .collect()
        })
        .collect();
    b.solid("front_splitter", &sections, false, [3, 1]);
    b.paint("front_splitter", Trim);
}

fn flanks(b: &mut Builder) {
    use Finish::*;
    for (side, sign) in SIDES {
        let skirt: Vec<Vec<P>> = [-862., -430., 0., 430., 912.]
            .iter()
            .map(|&x| {
                let (floor, w) = (station(BODY, 1, x), station(BODY, 2, x));
                [
                    [0.885, -8.],
                    [0.975, -10.],
                    [1.004, 18.],
                    [1.002, 66.],
                    [0.972, 82.],
                    [0.89, 72.],
                ]
                .iter()
                .map(|[k, h]| [x, sign * w * k, floor + h])
                .collect()
            })
            .collect();
        b.loft(&format!("{side}_side_skirt"), Paint, skirt);

        for (name, x) in [("front", 624.0), ("rear", -552.0)] {
            b.loft(
                &format!("{side}_{name}_door_line"),
                Trim,
                Shell::Body.patch([1, 24], [-5.0, 2.5], |u, v| {
                    (x - 8.0 * u, lerp(1.6, 6.85, v), sign)
                }),
            );
        }
        b.loft(
            &format!("{side}_lower_door_line"),
            Trim,
            Shell::Body.patch([10, 1], [-5.0, 2.5], |u, v| {
                (lerp(624., -560., u), lerp(3.12, 3.2, v), sign)
            }),
        );
        b.loft(
            &format!("{side}_hood_line"),
            Trim,
            Shell::Body.patch([10, 1], [-5.0, 2.5], |u, v| {
                (lerp(1752., 765., u), lerp(8.4, 8.45, v), sign)
            }),
        );
        b.loft(
            &format!("{side}_door_handle"),
            Trim,
            Shell::Body.patch([6, 3], [-4.0, 9.0], |u, v| {
                let taper = 1.0 - (2.0 * u - 1.0).powi(4);
                (
                    lerp(-500., -370., u),
                    5.75 + (v - 0.5) * 0.28 * taper.max(0.25),
                    sign,
                )
            }),
        );
        b.loft(
            &format!("{side}_quarter_vent"),
            Trim,
            Shell::Body.patch([12, 4], [-6.0, 3.0], |u, v| {
                let half = 24.0 * (1.0 - (2.0 * u - 1.0).powi(4)).max(0.12).sqrt();
                (
                    -742. - 44. * (1.0 - u) + half * (2.0 * v - 1.0),
                    lerp(4.0, 5.45, u),
                    sign,
                )
            }),
        );
    }
    b.loft(
        "cowl_line",
        Trim,
        Shell::Body.patch([1, 20], [-5.0, 2.5], |u, v| {
            let s = 2.0 * v - 1.0;
            (770. - 9.0 * u, 10.0 - 1.57 * s.abs(), s.signum())
        }),
    );
    // Door mirrors on short stalks.
    for (side, sign) in SIDES {
        let ring = |y: f64, a: f64, h: f64, z: f64| -> Vec<P> {
            ellipse(a, h, 16)
                .iter()
                .map(|[dx, dz]| [440.0 + dx, sign * y, z + dz])
                .collect()
        };
        let id = format!("{side}_mirror");
        let shape = [
            ring(862., 30., 22., 940.),
            ring(884., 66., 46., 948.),
            ring(940., 82., 58., 955.),
            ring(975., 66., 46., 956.),
            ring(992., 28., 20., 956.),
        ];
        b.solid(&id, &shape, false, [3, 2]);
        b.paint(&id, Paint);
        b.loft(
            &format!("{side}_mirror_stalk"),
            Trim,
            vec![ring(800., 34., 16., 868.), ring(872., 26., 14., 930.)],
        );
        b.loft(
            &format!("{side}_mirror_glass"),
            Glass,
            prism_x(&[357., 385.], &ellipse(54., 38., 16), sign * 935.0, 953.0),
        );
    }
}

fn rear(b: &mut Builder) {
    use Finish::*;
    let back = [-1.0, 0.0, 0.0];
    for (side, sign) in SIDES {
        b.loft(
            &format!("{side}_tail_panel"),
            Smoked,
            prism_x(
                &[-2218., -2232.],
                &rounded(220., 92., 24),
                sign * 445.0,
                720.0,
            ),
        );
        for (j, y) in [338.0, 552.0].into_iter().enumerate() {
            b.cylinder(
                &format!("{side}_tail_lamp_{j}"),
                Red,
                [64.0, 10.0],
                [-2235., sign * y, 722.],
                back,
            );
            b.ring(
                &format!("{side}_tail_ring_{j}"),
                Chrome,
                [68.0, 5.0],
                [-2237., sign * y, 722.],
                back,
            );
        }
        b.cylinder(
            &format!("{side}_reverse_lamp"),
            White,
            [17.0, 10.0],
            [-2235., sign * 445., 668.],
            back,
        );
    }
    b.loft(
        "number_plate",
        Plate,
        prism_x(&[-2222., -2232.], &rounded(166., 62., 24), 0.0, 560.0),
    );
    b.loft(
        "rear_garnish",
        Smoked,
        prism_x(&[-2220., -2230.], &rounded(200., 30., 24), 0.0, 748.0),
    );
    b.loft(
        "rear_diffuser",
        Trim,
        prism_x(&[-2150., -2232.], &rounded(575., 32., 32), 0.0, 390.0),
    );
    b.cylinder(
        "exhaust_pipe",
        Rotor,
        [50.0, 200.0],
        [-2130., -480., 328.],
        back,
    );
    b.ring(
        "exhaust_tip",
        Chrome,
        [55.0, 10.0],
        [-2239., -480., 328.],
        back,
    );
    b.cylinder(
        "exhaust_mouth",
        Trim,
        [46.0, 6.0],
        [-2232., -480., 328.],
        back,
    );

    // The tall hoop wing: one airfoil swept along an arch that lands on the rear deck.
    let arch: [[f64; 3]; 11] = [
        [-1900., -792., 885.],
        [-1925., -776., 1030.],
        [-1945., -712., 1128.],
        [-1960., -560., 1166.],
        [-1968., -300., 1182.],
        [-1970., 0., 1186.],
        [-1968., 300., 1182.],
        [-1960., 560., 1166.],
        [-1945., 712., 1128.],
        [-1925., 776., 1030.],
        [-1900., 792., 885.],
    ];
    let airfoil = [
        [118., 3.],
        [96., 15.],
        [35., 22.],
        [-50., 17.],
        [-118., 6.],
        [-116., -1.],
        [-50., -8.],
        [35., -11.],
        [98., -7.],
    ];
    let wing = (0..arch.len())
        .map(|i| {
            let [x, y, z] = arch[i];
            let before = arch[i.saturating_sub(1)];
            let after = arch[(i + 1).min(arch.len() - 1)];
            let normal = unit([0.0, before[2] - after[2], after[1] - before[1]]);
            airfoil
                .iter()
                .map(|[chord, thick]| offset([x + chord, y, z], normal, *thick))
                .collect()
        })
        .collect::<Vec<_>>();
    b.solid("high_rear_wing", &wing, false, [5, 1]);
    b.paint("high_rear_wing", Paint);
}

fn wheel(b: &mut Builder, name: &str, x: f64, sign: f64, width: f64) {
    use Finish::*;
    let centre = [x, sign * 782.0, WHEEL_Z];
    let tyre: Vec<[f64; 2]> = [
        [214., -68.],
        [224., -103.],
        [250., -116.],
        [292., -117.],
        [313., -102.],
        [321., -74.],
        [321., -38.],
        [313., -35.],
        [313., -29.],
        [321., -26.],
        [321., 26.],
        [313., 29.],
        [313., 35.],
        [321., 38.],
        [321., 74.],
        [313., 102.],
        [292., 117.],
        [250., 116.],
        [224., 103.],
        [214., 68.],
    ]
    .iter()
    .map(|&[r, a]| [r, a * width / 234.0])
    .collect();
    let id = format!("{name}_tyre");
    b.solid(
        &id,
        &revolved(centre, sign, &tyre, [0.0, 360.0], 48),
        true,
        [1, 1],
    );
    b.paint(&id, Rubber);
    let barrel = [
        [204., -96.],
        [218., -96.],
        [218., 64.],
        [234., 80.],
        [236., 98.],
        [224., 104.],
        [209., 94.],
        [204., 70.],
    ];
    let id = format!("{name}_rim");
    b.solid(
        &id,
        &revolved(centre, sign, &barrel, [0.0, 360.0], 40),
        true,
        [1, 1],
    );
    b.paint(&id, Alloy);

    // Five broad, slightly swept spokes, dished towards the hub.
    let spoke = [
        // radius, half width, outboard offset, half depth
        [38., 40., 48., 17.],
        [95., 25., 56., 15.],
        [150., 27., 67., 13.],
        [198., 39., 77., 12.],
        [214., 47., 80., 12.],
    ];
    for k in 0..5 {
        let (s, c) = (f64::from(90 + 72 * k)).to_radians().sin_cos();
        let sections = spoke
            .iter()
            .map(|&[r, w, a, d]| {
                let sweep = -14.0 * (r - 38.0) / 176.0 * sign;
                [
                    [-w, -0.55],
                    [-0.7 * w, -1.0],
                    [0.7 * w, -1.0],
                    [w, -0.55],
                    [w, 0.55],
                    [0.7 * w, 1.0],
                    [-0.7 * w, 1.0],
                    [-w, 0.55],
                ]
                .iter()
                .map(|&[t, h]| {
                    let t = t + sweep;
                    [
                        centre[0] + r * c - t * s,
                        centre[1] + sign * (a + h * d),
                        centre[2] + r * s + t * c,
                    ]
                })
                .collect()
            })
            .collect();
        b.loft(&format!("{name}_spoke_{k}"), Alloy, sections);
    }
    let out = [0.0, sign, 0.0];
    let along = |a: f64| [centre[0], centre[1] + sign * a, centre[2]];
    b.cylinder(
        &format!("{name}_hub"),
        Alloy,
        [52.0, 34.0],
        along(56.0),
        out,
    );
    b.cylinder(
        &format!("{name}_centre_cap"),
        Trim,
        [27.0, 10.0],
        along(76.0),
        out,
    );
    b.cylinder(
        &format!("{name}_brake_disc"),
        Rotor,
        [172.0, 24.0],
        along(6.0),
        out,
    );
    let caliper = [[132., -4.], [190., -4.], [190., 36.], [132., 36.]];
    b.loft(
        &format!("{name}_caliper"),
        Caliper,
        revolved(centre, sign, &caliper, [125.0, 205.0], 8),
    );
}

fn wheels_and_arches(b: &mut Builder) {
    use Finish::*;
    for (axle, x, width) in [("front", FRONT_AXLE, 234.0), ("rear", REAR_AXLE, 254.0)] {
        for (side, sign) in SIDES {
            let name = format!("{axle}_{side}");
            wheel(b, &name, x, sign, width);

            // Black wheel-well liner and inner wall, then a flared lip in body colour.
            let surface = |r: f64, degrees: f64| {
                let (s, c) = degrees.to_radians().sin_cos();
                let (px, pz) = (x + r * c, WHEEL_Z + r * s);
                (px, pz, side_y(px, pz))
            };
            let liner = (0..=24)
                .map(|i| {
                    let degrees = -20.0 + 220.0 * f64::from(i) / 24.0;
                    let (_, _, edge) = surface(378.0, degrees);
                    let (s, c) = degrees.to_radians().sin_cos();
                    [
                        [372., 560.],
                        [387., 560.],
                        [387., edge - 28.],
                        [372., edge - 28.],
                    ]
                    .iter()
                    .map(|&[r, y]| [x + r * c, sign * y, WHEEL_Z + r * s])
                    .collect()
                })
                .collect();
            b.loft(&format!("{name}_wheel_well"), Trim, liner);
            let wall: Vec<[f64; 2]> = (0..=18)
                .map(|i| {
                    let (s, c) = (-20.0 + 220.0 * f64::from(i) / 18.0f64)
                        .to_radians()
                        .sin_cos();
                    [384.0 * c, 384.0 * s]
                })
                .collect();
            let wall = [558., 566.]
                .iter()
                .map(|&y| {
                    wall.iter()
                        .map(|&[dx, dz]| [x + dx, sign * y, WHEEL_Z + dz])
                        .collect()
                })
                .collect();
            b.loft(&format!("{name}_inner_arch"), Trim, wall);
            let lip = (0..=28)
                .map(|i| {
                    let degrees = -15.0 + 210.0 * f64::from(i) / 28.0;
                    [
                        [380., -42.],
                        [400., -24.],
                        [405., -3.],
                        [397., 7.],
                        [385., 6.],
                        [377., -8.],
                    ]
                    .iter()
                    .map(|&[r, dy]| {
                        let (px, pz, edge) = surface(r, degrees);
                        [px, sign * (edge + dy), pz]
                    })
                    .collect()
                })
                .collect();
            b.loft(&format!("{name}_arch_lip"), Paint, lip);
        }
    }
}

pub fn build(engine: &Engine) -> Value {
    let mut b = Builder {
        engine,
        log: vec![],
    };
    b.call(
        "scene.create",
        json!({"id": SCENE, "name": "Supra Mk4 • deep blue A80 study"}),
    );
    bodywork(&mut b);
    glazing(&mut b);
    front(&mut b);
    flanks(&mut b);
    rear(&mut b);
    wheels_and_arches(&mut b);

    b.call("scene.snapshot", json!({"label": "supra-mk4-complete"}));
    let inspect = b.call("geometry.inspect", json!({"entity_id": "body_shell"}));
    let bounds = b.call("scene.bounds", json!({}));
    let qa = b.call("qa.run", json!({}));
    let bundle = b.call("viewer.bundle.create", json!({}));
    let mut exports = vec![];
    for format in ["glb", "stl", "obj", "step", "iges", "3mf", "fbx", "usda"] {
        let artifact = b.call("export.create", json!({"format": format}));
        let verification = b.call("export.verify", json!({"export_id": artifact["export_id"]}));
        assert_eq!(verification["valid"], true);
        exports.push(json!({"artifact": artifact, "verification": verification}));
    }
    let doc = engine.scene(SCENE, "main").unwrap();
    let visible = doc.entities.values().filter(|e| e.visible).count();
    let triangle_count: usize = engine
        .parts(&doc)
        .unwrap()
        .iter()
        .filter_map(|p| p.world_mesh.as_ref())
        .map(|m| m.indices.len())
        .sum();
    json!({"scene":SCENE,"scene_version":doc.version_id,"visible_parts":visible,"triangle_count":triangle_count,"total_entities":doc.entities.len(),"body_inspection":inspect,"bounds":bounds,"qa":qa,"bundle":bundle,"exports":exports,"calls":b.log,"limitations":["Stylized A80-inspired mesh assembly, not Toyota OEM CAD or a measured body-surface reconstruction.","Approximate proportions; overlapping decorative parts are not a single watertight manufacturing assembly.","Car STEP is faceted; IGES is triangle outlines, not analytic automotive surfaces. Native B-Rep exercise is a separate scene."]})
}

fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor-data/supra".into());
    let e = Engine::open(root).unwrap();
    println!("{}", serde_json::to_string_pretty(&build(&e)).unwrap());
}
