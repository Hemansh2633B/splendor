//! Lofted solids: a closed surface through a series of cross-section rings.

use std::cmp::Ordering;

use glam::DVec3;
use manifold_rust::linalg::Vec2;
use manifold_rust::polygon::triangulate;
use rustc_hash::FxHashMap;
use splendor_core::{RepresentationFamily, MAX_COORDINATE};
use splendor_kernel::{GeometryError, MeshData};

/// Most sections, and most points per section.
pub const MAX_LOFT_CONTROLS: usize = 256;
/// Most samples per control segment in either direction.
pub const MAX_LOFT_SUBDIVISIONS: u32 = 32;
/// Most vertices a loft may generate, the per-part budget of the exporters.
pub const MAX_LOFT_VERTICES: usize = 500_000;

/// Cross-section rings and how to join them.
#[derive(Debug, Clone, Copy)]
pub struct Loft<'a> {
    /// Point `i` of each ring joins point `i` of the next; each ring closes on itself.
    pub sections: &'a [Vec<[f64; 3]>],
    /// Join the last section back to the first instead of capping the ends.
    pub closed: bool,
    /// Samples per control segment, `[between sections, around a ring]`; 1 keeps flat faces.
    pub subdivisions: [u32; 2],
    /// Ring points where the interpolated surface keeps a sharp edge.
    pub sharp_points: &'a [usize],
    /// Sections where the interpolated surface keeps a sharp edge.
    pub sharp_sections: &'a [usize],
}

fn invalid(message: impl Into<String>) -> GeometryError {
    GeometryError::InvalidParameter(message.into())
}

impl Loft<'_> {
    fn validate(&self) -> Result<(), GeometryError> {
        let sections = self.sections.len();
        let fewest = if self.closed { 3 } else { 2 };
        if !(fewest..=MAX_LOFT_CONTROLS).contains(&sections) {
            return Err(invalid(format!(
                "A loft needs {fewest} to {MAX_LOFT_CONTROLS} sections (got {sections})."
            )));
        }
        let points = self.sections[0].len();
        if !(3..=MAX_LOFT_CONTROLS).contains(&points) {
            return Err(invalid(format!(
                "A section needs 3 to {MAX_LOFT_CONTROLS} points (got {points})."
            )));
        }
        if self.sections.iter().any(|s| s.len() != points) {
            return Err(invalid(
                "Every section must have the same number of points.",
            ));
        }
        if self
            .sections
            .iter()
            .flatten()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
        {
            return Err(invalid(format!(
                "Section coordinates must be finite and at most {MAX_COORDINATE:e}."
            )));
        }
        if self
            .subdivisions
            .iter()
            .any(|n| !(1..=MAX_LOFT_SUBDIVISIONS).contains(n))
        {
            return Err(invalid(format!(
                "Subdivisions must be between 1 and {MAX_LOFT_SUBDIVISIONS}."
            )));
        }
        if self.sharp_points.iter().any(|&i| i >= points)
            || self.sharp_sections.iter().any(|&i| i >= sections)
        {
            return Err(invalid("A sharp point or section index is out of range."));
        }
        let [along, around] = self.subdivisions.map(|n| n as usize);
        let rows = if self.closed {
            sections * along
        } else {
            (sections - 1) * along + 1
        };
        if rows.saturating_mul(points * around) > MAX_LOFT_VERTICES {
            return Err(GeometryError::ResourceLimit(format!(
                "This loft would exceed {MAX_LOFT_VERTICES} vertices; use fewer subdivisions."
            )));
        }
        Ok(())
    }

    /// Build the triangulated surface, oriented outwards.
    pub fn mesh(&self) -> Result<MeshData, GeometryError> {
        self.validate()?;
        let [along, around] = self.subdivisions;
        let rings: Vec<Vec<DVec3>> = self
            .sections
            .iter()
            .map(|ring| {
                let ring: Vec<DVec3> = ring.iter().map(|&p| DVec3::from_array(p)).collect();
                spline(&ring, true, around, self.sharp_points)
            })
            .collect();
        let cols = rings[0].len();
        let columns: Vec<Vec<DVec3>> = (0..cols)
            .map(|j| {
                let column: Vec<DVec3> = rings.iter().map(|ring| ring[j]).collect();
                spline(&column, self.closed, along, self.sharp_sections)
            })
            .collect();
        let rows = columns[0].len();
        let positions: Vec<DVec3> = (0..rows)
            .flat_map(|i| columns.iter().map(move |column| column[i]))
            .collect();

        let id = |i: usize, j: usize| (i * cols + j % cols) as u32;
        let mut triangles = Vec::with_capacity(2 * rows * cols);
        for i in 0..if self.closed { rows } else { rows - 1 } {
            let next = (i + 1) % rows;
            for j in 0..cols {
                let quad = [id(i, j), id(i, j + 1), id(next, j + 1), id(next, j)];
                let [a, b, c, d] = quad.map(|v| positions[v as usize]);
                let [p, q, r, s] = quad;
                // Split along the shorter diagonal.
                if a.distance_squared(c) <= b.distance_squared(d) {
                    triangles.extend([[p, q, r], [p, r, s]]);
                } else {
                    triangles.extend([[p, q, s], [q, r, s]]);
                }
            }
        }
        if !self.closed {
            // The sides run `j -> j + 1` along the first ring and backwards along the
            // last one; each cap has to run the other way.
            for (row, forward) in [(0, false), (rows - 1, true)] {
                let ring: Vec<DVec3> = (0..cols).map(|j| positions[row * cols + j]).collect();
                for t in cap(&ring, forward) {
                    triangles.push(t.map(|j| id(row, j)));
                }
            }
        }
        Ok(self.finish(positions, triangles))
    }

    /// Merge coincident points, drop collapsed triangles and orient the surface outwards.
    fn finish(&self, positions: Vec<DVec3>, triangles: Vec<[u32; 3]>) -> MeshData {
        let mut merged: FxHashMap<[i64; 3], u32> = FxHashMap::default();
        let mut welded = Vec::new();
        let remap: Vec<u32> = positions
            .iter()
            .map(|p| {
                let key = p.to_array().map(|v| (v * 1e7).round() as i64);
                *merged.entry(key).or_insert_with(|| {
                    welded.push(p.to_array());
                    welded.len() as u32 - 1
                })
            })
            .collect();
        let mut indices: Vec<[u32; 3]> = triangles
            .into_iter()
            .map(|t| t.map(|v| remap[v as usize]))
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .collect();
        let origin = positions[0];
        let volume: f64 = indices
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|v| DVec3::from_array(welded[v as usize]) - origin);
                a.dot(b.cross(c))
            })
            .sum();
        if volume < 0.0 {
            indices.iter_mut().for_each(|t| t.swap(1, 2));
        }
        MeshData {
            positions: welded,
            indices,
            normals: Vec::new(),
            uvs: Vec::new(),
            face_groups: Vec::new(),
            conversion_lossy: self.subdivisions != [1, 1],
            source_representation: Some(RepresentationFamily::Mesh),
        }
    }
}

/// Triangles filling `ring`, with edges running `j -> j + 1` along it when `forward`.
fn cap(ring: &[DVec3], forward: bool) -> Vec<[usize; 3]> {
    // Newell's method: project along the axis the ring faces most.
    let normal = (0..ring.len()).fold(DVec3::ZERO, |sum, i| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        sum + DVec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        )
    });
    let axis = (0..3)
        .max_by(|&a, &b| {
            normal[a]
                .abs()
                .partial_cmp(&normal[b].abs())
                .unwrap_or(Ordering::Equal)
        })
        .unwrap_or(2);
    // Triangulation expects a counter-clockwise outline.
    let counter_clockwise = normal[axis] > 0.0;
    let order: Vec<usize> = if counter_clockwise {
        (0..ring.len()).collect()
    } else {
        (0..ring.len()).rev().collect()
    };
    let outline = order
        .iter()
        .map(|&j| Vec2::new(ring[j][(axis + 1) % 3], ring[j][(axis + 2) % 3]))
        .collect();
    triangulate(&vec![outline], -1.0, true)
        .into_iter()
        .map(|t| {
            let t = [t.x, t.y, t.z].map(|k| order[k as usize]);
            if counter_clockwise == forward {
                t
            } else {
                [t[0], t[2], t[1]]
            }
        })
        .collect()
}

/// Centripetal Catmull-Rom curve through `p`, with `samples` steps per segment. It does not
/// round the ends of an open curve or the `sharp` points.
fn spline(p: &[DVec3], closed: bool, samples: u32, sharp: &[usize]) -> Vec<DVec3> {
    let n = p.len();
    let segments = if closed { n } else { n - 1 };
    let mut out = Vec::with_capacity(segments * samples as usize + 1);
    for a in 0..segments {
        let b = (a + 1) % n;
        let (p1, p2) = (p[a], p[b]);
        let chord = p2 - p1;
        let knot = chord.length().sqrt();
        let tangent = |end: usize, before: Option<usize>, after: Option<usize>| {
            let velocity = match (before, after) {
                (Some(q0), Some(q2)) if !sharp.contains(&end) => velocity(p[q0], p[end], p[q2]),
                _ => None,
            };
            velocity.map_or(chord, |v| v * knot)
        };
        let m1 = tangent(a, (closed || a > 0).then(|| (a + n - 1) % n), Some(b));
        let m2 = tangent(b, Some(a), (closed || b + 1 < n).then(|| (b + 1) % n));
        for s in 0..samples {
            let t = f64::from(s) / f64::from(samples);
            let (t2, t3) = (t * t, t * t * t);
            out.push(if knot == 0.0 {
                p1
            } else {
                p1 * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + m1 * (t3 - 2.0 * t2 + t)
                    + p2 * (3.0 * t2 - 2.0 * t3)
                    + m2 * (t3 - t2)
            });
        }
    }
    if !closed {
        out.push(p[n - 1]);
    }
    out
}

/// Velocity at `q1` of the centripetal curve through `q0, q1, q2`, or `None` when two of
/// them coincide.
fn velocity(q0: DVec3, q1: DVec3, q2: DVec3) -> Option<DVec3> {
    let (a, b) = (q0.distance(q1).sqrt(), q1.distance(q2).sqrt());
    (a > 0.0 && b > 0.0).then(|| (q1 - q0) / a - (q2 - q0) / (a + b) + (q2 - q1) / b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{analyze_mesh_topology, ManifoldMeshKernel};

    fn square(z: f64, half: f64) -> Vec<[f64; 3]> {
        vec![
            [half, half, z],
            [-half, half, z],
            [-half, -half, z],
            [half, -half, z],
        ]
    }

    fn volume(loft: Loft<'_>) -> f64 {
        let handle = ManifoldMeshKernel::new().loft(&loft).unwrap();
        let mesh = match handle.payload {
            splendor_kernel::GeometryPayload::Mesh { mesh, .. } => mesh,
            _ => unreachable!(),
        };
        let stats = analyze_mesh_topology(&mesh);
        assert!(stats.is_manifold && stats.is_watertight && stats.is_oriented);
        mesh.signed_volume_and_area().0
    }

    fn flat(sections: &[Vec<[f64; 3]>]) -> Loft<'_> {
        Loft {
            sections,
            closed: false,
            subdivisions: [1, 1],
            sharp_points: &[],
            sharp_sections: &[],
        }
    }

    #[test]
    fn square_rings_make_an_exact_frustum_in_either_winding() {
        let mut sections = [square(0.0, 10.0), square(30.0, 5.0)];
        assert!((volume(flat(&sections)) - 7000.0).abs() < 1e-6);
        sections.iter_mut().for_each(|s| s.reverse());
        assert!((volume(flat(&sections)) - 7000.0).abs() < 1e-6);
    }

    #[test]
    fn concave_caps_and_pointed_tips_stay_watertight() {
        let l_shape = |z: f64| {
            [
                [0., 0.],
                [20., 0.],
                [20., 10.],
                [10., 10.],
                [10., 20.],
                [0., 20.],
            ]
            .iter()
            .map(|[x, y]| [*x, *y, z])
            .collect::<Vec<_>>()
        };
        assert!((volume(flat(&[l_shape(0.0), l_shape(5.0)])) - 1500.0).abs() < 1e-6);
        let tip = vec![[0.0, 0.0, 30.0]; 4];
        assert!((volume(flat(&[square(0.0, 10.0), tip])) - 4000.0).abs() < 1e-6);
    }

    #[test]
    fn sharp_points_keep_flat_faces_when_subdivided() {
        let sections = [square(0.0, 10.0), square(10.0, 10.0)];
        let sharp = Loft {
            subdivisions: [4, 6],
            sharp_points: &[0, 1, 2, 3],
            ..flat(&sections)
        };
        assert!((volume(sharp) - 4000.0).abs() < 1e-6);
        let rounded = Loft {
            sharp_points: &[],
            ..sharp
        };
        assert!(volume(rounded) > 4500.0);
    }

    #[test]
    fn closed_loft_of_rings_is_a_torus() {
        use std::f64::consts::TAU;
        let sections: Vec<Vec<[f64; 3]>> = (0..8)
            .map(|i| {
                let a = TAU * f64::from(i) / 8.0;
                (0..8)
                    .map(|j| {
                        let b = TAU * f64::from(j) / 8.0;
                        let r = 100.0 + 30.0 * b.cos();
                        [r * a.cos(), r * a.sin(), 30.0 * b.sin()]
                    })
                    .collect()
            })
            .collect();
        let torus = Loft {
            closed: true,
            subdivisions: [8, 8],
            ..flat(&sections)
        };
        let exact = TAU * 100.0 * std::f64::consts::PI * 900.0;
        // Eight control points per circle dip about 1% inside it in each direction.
        let measured = volume(torus);
        assert!((measured / exact - 1.0).abs() < 0.025, "{measured}");
    }

    #[test]
    fn invalid_and_oversized_lofts_are_refused() {
        let kernel = ManifoldMeshKernel::new();
        let uneven = [square(0.0, 1.0), square(1.0, 1.0)[..3].to_vec()];
        assert!(matches!(
            kernel.loft(&flat(&uneven)),
            Err(GeometryError::InvalidParameter(_))
        ));
        let sections = vec![vec![[0.0; 3]; 256]; 256];
        let huge = Loft {
            subdivisions: [32, 32],
            ..flat(&sections)
        };
        assert!(matches!(
            kernel.loft(&huge),
            Err(GeometryError::ResourceLimit(_))
        ));
    }
}
