//! Genuine Truck boundary solids. No operation in this module calls Manifold.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use splendor_core::{new_id, RepresentationFamily, Transform3D};
use splendor_kernel::*;
use std::result::Result;
use truck_meshalgo::{filters::*, tessellation::*};
use truck_modeling::*;
use truck_topology::compress::CompressedSolid;

type Boundary = CompressedSolid<Point3, Curve, Surface>;
pub const TRUCK_BACKEND: &str = "truck-brep";
pub const TRUCK_VERSION: &str = "modeling-0.6.0@487292c3+splendor.1";
const SCHEMA: &str = "truck-compressed-solid-v1";

#[derive(Debug, Clone, Default)]
pub struct TruckBrepKernel;

/// Persisted opaque IDs. Array positions are private serialization connectivity,
/// never public identifiers. Every Boolean/geometry edit conservatively replaces IDs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ShellNames {
    shell: String,
    vertices: Vec<String>,
    edges: Vec<String>,
    faces: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSolid {
    boundary: Boundary,
    names: Vec<ShellNames>,
    tolerance_mm: f64,
    parent_resources: Vec<String>,
    invalidated_topology: Vec<String>,
    operation: String,
}
fn unsupported(operation: &str, reason: &str) -> GeometryError {
    GeometryError::UnsupportedOperation {
        backend: TRUCK_BACKEND.into(),
        operation: operation.into(),
        reason: reason.into(),
    }
}
fn guarded<T>(f: impl FnOnce() -> Result<T, GeometryError>) -> Result<T, GeometryError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(GeometryError::KernelFailure(
            "Truck panicked; candidate refused, no mesh fallback".into(),
        ))
    })
}
fn tolerance(t: f64) -> Result<(), GeometryError> {
    if !t.is_finite() || !(0.01..=1.0).contains(&t) {
        return Err(GeometryError::InvalidParameter(
            "Truck tolerance must be finite and in 0.01..=1 mm for this bounded adapter".into(),
        ));
    }
    Ok(())
}
/// Grid cells truck creates when meshing a face of `surface` at `tol`, or `None` past
/// `max_cells`. Surfaces of revolution have their own rule, bounded by their size, so it is
/// asked. Other surfaces repeat the rule of `truck_geotrait::algo::surface::parameter_division`
/// (split both parameters of every cell that strays more than `tol` from its corners), which
/// has no limit of its own. Unbounded surfaces are planes, meshed from their boundary alone.
fn grid_cells(surface: &Surface, tol: f64, max_cells: usize) -> Option<usize> {
    let (Some((u0, u1)), Some((v0, v1))) = surface.try_range_tuple() else {
        return Some(0);
    };
    if let Surface::RevolutedCurve(_) = surface {
        // The surface spans a full turn, but each face covers a third of it or less: truck
        // sweeps revolutions in thirds, and Booleans only trim faces.
        let (udiv, vdiv) = surface.parameter_division(((u0, u1), (v0, v1)), tol);
        let cells = (udiv.len() - 1).checked_mul(vdiv.len() - 1)?.div_ceil(3);
        return (cells <= max_cells).then_some(cells);
    }
    let (mut udiv, mut vdiv) = (vec![u0, u1], vec![v0, v1]);
    loop {
        let cells = (udiv.len() - 1).checked_mul(vdiv.len() - 1)?;
        if cells > max_cells {
            return None;
        }
        let (mut split_u, mut split_v) = (vec![false; udiv.len() - 1], vec![false; vdiv.len() - 1]);
        for (i, u) in udiv.windows(2).enumerate() {
            for (j, v) in vdiv.windows(2).enumerate() {
                if split_u[i] && split_v[j] {
                    continue;
                }
                // Truck samples a pseudo-random point near the middle of the cell.
                let (p, q) = (0.45, 0.45);
                let point = surface.subs(u[0] * (1.0 - p) + u[1] * p, v[0] * (1.0 - q) + v[1] * q);
                let flat = Point3::from_vec(
                    surface.subs(u[0], v[0]).to_vec() * (1.0 - p) * (1.0 - q)
                        + surface.subs(u[0], v[1]).to_vec() * (1.0 - p) * q
                        + surface.subs(u[1], v[0]).to_vec() * p * (1.0 - q)
                        + surface.subs(u[1], v[1]).to_vec() * p * q,
                );
                if point.distance2(flat) > tol * tol {
                    split_u[i] = true;
                    split_v[j] = true;
                }
            }
        }
        if !split_u.contains(&true) {
            return Some(cells);
        }
        udiv = bisect(&udiv, &split_u);
        vdiv = bisect(&vdiv, &split_v);
    }
}
fn bisect(divisions: &[f64], split: &[bool]) -> Vec<f64> {
    let mut out = vec![divisions[0]];
    for (pair, &split) in divisions.windows(2).zip(split) {
        if split {
            out.push((pair[0] + pair[1]) / 2.0);
        }
        out.push(pair[1]);
    }
    out
}
/// Refuse work that would mesh more than about `max_triangles` triangles. Meshing and
/// Booleans both triangulate every face; without this check a large curved face at a fine
/// tolerance needs gigabytes and aborts the process.
fn check_mesh_size<'a>(
    boundaries: impl IntoIterator<Item = &'a Boundary>,
    tol: f64,
    max_triangles: usize,
) -> Result<(), GeometryError> {
    let mut cells_left = max_triangles / 2;
    for face in boundaries
        .into_iter()
        .flat_map(|b| &b.boundaries)
        .flat_map(|shell| &shell.faces)
    {
        let Some(cells) = grid_cells(&face.surface, tol, cells_left) else {
            return Err(GeometryError::ResourceLimit(format!(
                "Meshing this solid at {tol} mm tolerance would exceed {max_triangles} triangles; use a coarser tolerance or a smaller curved part."
            )));
        };
        cells_left -= cells;
    }
    Ok(())
}
fn names(s: &StoredSolid) -> Vec<String> {
    s.names
        .iter()
        .flat_map(|n| {
            std::iter::once(n.shell.clone())
                .chain(n.vertices.clone())
                .chain(n.edges.clone())
                .chain(n.faces.clone())
        })
        .collect()
}
fn read(h: &GeometryHandle) -> Result<StoredSolid, GeometryError> {
    if h.backend_name != TRUCK_BACKEND || h.backend_version != TRUCK_VERSION {
        return Err(unsupported(
            "load",
            "Backend/version mismatch; explicit migration required",
        ));
    }
    let GeometryPayload::BrepSolid {
        schema_version: 1,
        backend_schema,
        topology,
    } = &h.payload
    else {
        return Err(unsupported(
            "load",
            "Expected a genuine version-1 B-Rep boundary payload, not legacy recipe/mesh/SDF",
        ));
    };
    if backend_schema != SCHEMA {
        return Err(unsupported("load", "Unknown boundary schema"));
    }
    let bytes = serde_json::to_vec(&h.payload)
        .map_err(|e| GeometryError::InvalidTopology(e.to_string()))?;
    if splendor_core::sha256_hex(&bytes) != h.content_hash {
        return Err(GeometryError::InvalidTopology(
            "Payload SHA-256 mismatch".into(),
        ));
    }
    let stored: StoredSolid = serde_json::from_value(topology.clone())
        .map_err(|e| GeometryError::InvalidTopology(e.to_string()))?;
    tolerance(stored.tolerance_mm)?;
    if stored.boundary.boundaries.is_empty()
        || stored.boundary.boundaries.len() != stored.names.len()
    {
        return Err(GeometryError::InvalidTopology(
            "Missing solid shells or topology ID map".into(),
        ));
    }
    let all = names(&stored);
    let unique: std::collections::HashSet<_> = all.iter().collect();
    if unique.len() != all.len() || all.iter().any(|s| s.is_empty() || s.len() > 128) {
        return Err(GeometryError::InvalidTopology(
            "Duplicate/invalid topology IDs".into(),
        ));
    }
    for (s, n) in stored.boundary.boundaries.iter().zip(&stored.names) {
        if s.vertices.len() > 100_000 || s.edges.len() > 100_000 || s.faces.len() > 10_000 {
            return Err(GeometryError::InvalidTopology(
                "Boundary exceeds adapter topology budget".into(),
            ));
        }
        if s.vertices.len() != n.vertices.len()
            || s.edges.len() != n.edges.len()
            || s.faces.len() != n.faces.len()
        {
            return Err(GeometryError::InvalidTopology(
                "Topology ID map length mismatch".into(),
            ));
        }
        if s.vertices
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.z.is_finite())
            || s.edges
                .iter()
                .any(|e| e.vertices.0 >= s.vertices.len() || e.vertices.1 >= s.vertices.len())
            || s.faces.iter().any(|f| {
                f.boundaries.is_empty()
                    || f.boundaries
                        .iter()
                        .any(|w| w.is_empty() || w.iter().any(|e| e.index >= s.edges.len()))
            })
        {
            return Err(GeometryError::InvalidTopology(
                "Invalid boundary coordinates, trim wires or connectivity indices".into(),
            ));
        }
    }
    Ok(stored)
}
fn reconstruct(s: &StoredSolid) -> Result<Solid, GeometryError> {
    guarded(|| {
        Solid::extract(s.boundary.clone())
            .map_err(|e| GeometryError::InvalidTopology(e.to_string()))
    })
}
fn block(size: [f64; 3]) -> Solid {
    let v = builder::vertex(Point3::new(-size[0] / 2., -size[1] / 2., -size[2] / 2.));
    let e = builder::tsweep(&v, Vector3::new(size[0], 0., 0.));
    let f = builder::tsweep(&e, Vector3::new(0., size[1], 0.));
    builder::tsweep(&f, Vector3::new(0., 0., size[2]))
}
fn profile(points: &[[f64; 2]]) -> Result<Face, GeometryError> {
    if !(3..=256).contains(&points.len())
        || points
            .iter()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > 10000.)
    {
        return Err(GeometryError::InvalidParameter(
            "Profile requires 3..=256 finite CCW XY points, no repeated closing point".into(),
        ));
    }
    // Initial profile contract deliberately excludes concave/self-intersecting polygons.
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        let c = points[(i + 2) % points.len()];
        if (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) <= 1e-8 {
            return Err(unsupported(
                "profile",
                "Only strictly convex CCW profiles supported; collinear/reflex edges refused",
            ));
        }
        for j in i + 1..points.len() {
            if j == i + 1 || (i == 0 && j == points.len() - 1) {
                continue;
            }
            let d = points[j];
            let e = points[(j + 1) % points.len()];
            let cross = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
                (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
            };
            if cross(a, b, d) * cross(a, b, e) <= 0. && cross(d, e, a) * cross(d, e, b) <= 0. {
                return Err(GeometryError::InvalidTopology(
                    "Self-intersecting profile".into(),
                ));
            }
        }
    }
    let v: Vec<_> = points
        .iter()
        .map(|p| builder::vertex(Point3::new(p[0], p[1], 0.)))
        .collect();
    let w: Wire = (0..v.len())
        .map(|i| builder::line(&v[i], &v[(i + 1) % v.len()]))
        .collect();
    builder::try_attach_plane(&[w]).map_err(|e| GeometryError::InvalidTopology(e.to_string()))
}
impl TruckBrepKernel {
    fn pack(
        &self,
        solid: Solid,
        tol: f64,
        parents: &[&GeometryHandle],
        operation: &str,
    ) -> Result<GeometryHandle, GeometryError> {
        tolerance(tol)?;
        if solid.boundaries().is_empty() {
            return Err(GeometryError::InvalidTopology(
                "Empty Boolean result is not a solid".into(),
            ));
        }
        // Recheck structural closure/manifoldness, not just unchecked backend construction.
        let solid = Solid::try_new(solid.into_boundaries())
            .map_err(|e| GeometryError::InvalidTopology(e.to_string()))?;
        let boundary = solid.compress();
        let ids = boundary
            .boundaries
            .iter()
            .map(|s| ShellNames {
                shell: new_id("shell"),
                vertices: s.vertices.iter().map(|_| new_id("vertex")).collect(),
                edges: s.edges.iter().map(|_| new_id("edge")).collect(),
                faces: s.faces.iter().map(|_| new_id("face")).collect(),
            })
            .collect();
        let mut invalidated_topology: Vec<String> = parents
            .iter()
            .map(|h| {
                read(h).map(|s| {
                    let mut ids = names(&s);
                    ids.extend(s.invalidated_topology);
                    ids
                })
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        invalidated_topology.sort();
        invalidated_topology.dedup();
        let stored = StoredSolid {
            boundary,
            names: ids,
            tolerance_mm: tol,
            parent_resources: parents.iter().map(|h| h.resource_id.clone()).collect(),
            invalidated_topology,
            operation: operation.into(),
        };
        let topology = serde_json::to_value(stored)
            .map_err(|e| GeometryError::KernelFailure(e.to_string()))?;
        Ok(GeometryHandle::new(
            new_id("brep"),
            TRUCK_BACKEND,
            TRUCK_VERSION,
            GeometryPayload::BrepSolid {
                schema_version: 1,
                backend_schema: SCHEMA.into(),
                topology,
            },
        ))
    }
    /// Extrude a bounded convex CCW XY polygon, preserving surface/wire topology.
    pub fn extrude(
        &self,
        points: &[[f64; 2]],
        height_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        if !height_mm.is_finite() || !(0.01..=10000.).contains(&height_mm) {
            return Err(GeometryError::InvalidParameter(
                "Extrude height must be 0.01..=10000 mm".into(),
            ));
        }
        guarded(|| {
            self.pack(
                builder::tsweep(&profile(points)?, Vector3::new(0., 0., height_mm)),
                0.05,
                &[],
                "extrude",
            )
        })
    }
    /// Revolve a convex CCW XY profile around its X axis through a full turn.
    /// Initial contract: profile lies strictly in positive Y, so no poles/axis crossing.
    pub fn revolve(&self, points: &[[f64; 2]]) -> Result<GeometryHandle, GeometryError> {
        if points.iter().any(|p| p[1] <= 0.01) {
            return Err(unsupported(
                "revolve",
                "Profile must lie strictly above the X axis; no poles/axis crossing",
            ));
        }
        guarded(|| {
            self.pack(
                builder::rsweep(
                    &profile(points)?,
                    Point3::origin(),
                    Vector3::unit_x(),
                    Rad(7.),
                ),
                0.05,
                &[],
                "revolve",
            )
        })
    }
    pub fn validate(&self, h: &GeometryHandle) -> Result<Value, GeometryError> {
        let s = read(h)?;
        let solid = reconstruct(&s)?;
        let has_intersections = solid
            .edge_iter()
            .any(|e| matches!(e.curve(), Curve::IntersectionCurve(_)));
        let unsupported_revolution_check = solid
            .face_iter()
            .any(|f| matches!(f.surface(), Surface::RevolutedCurve(_)));
        let geometry = if has_intersections || unsupported_revolution_check {
            "INCONCLUSIVE"
        } else if guarded(|| Ok(solid.is_geometric_consistent()))? {
            "PASS"
        } else {
            "FAIL"
        };
        let mut incidence_ok = true;
        let mut degenerate_lines = 0usize;
        let mut curved_edges = 0usize;
        let mut degenerate_planar_faces = 0usize;
        let mut checked_planar_faces = 0usize;
        for b in &s.boundary.boundaries {
            for f in &b.faces {
                if let Surface::Plane(p) = &f.surface {
                    if f.boundaries
                        .iter()
                        .flatten()
                        .all(|u| matches!(b.edges[u.index].curve, Curve::Line(_)))
                    {
                        checked_planar_faces += 1;
                        let area_vector = f.boundaries.iter().fold(Vector3::zero(), |sum, wire| {
                            sum + wire.iter().fold(Vector3::zero(), |v, u| {
                                let e = &b.edges[u.index];
                                let (a, z) = if u.orientation {
                                    e.vertices
                                } else {
                                    (e.vertices.1, e.vertices.0)
                                };
                                v + b.vertices[a].to_vec().cross(b.vertices[z].to_vec()) / 2.
                            })
                        });
                        if !area_vector.dot(p.normal()).is_finite()
                            || area_vector.dot(p.normal()).abs() < 1e-12
                        {
                            degenerate_planar_faces += 1;
                        }
                    }
                }
            }
            for (i, e) in b.edges.iter().enumerate() {
                let uses: Vec<_> = b
                    .faces
                    .iter()
                    .flat_map(|f| {
                        f.boundaries
                            .iter()
                            .flatten()
                            .filter(move |u| u.index == i)
                            .map(move |u| u.orientation == f.orientation)
                    })
                    .collect();
                if uses.len() != 2 || uses[0] == uses[1] {
                    incidence_ok = false;
                }
                if matches!(e.curve, Curve::Line(_)) {
                    if (b.vertices[e.vertices.1] - b.vertices[e.vertices.0]).magnitude() < 1e-12 {
                        degenerate_lines += 1;
                    }
                } else {
                    curved_edges += 1;
                }
            }
        }
        Ok(
            json!({"vertex_edge_connectivity":"PASS","wire_loop_closure":"PASS","shell_closure":"PASS",
            "face_edge_incidence":if incidence_ok{"PASS"}else{"FAIL"},"relative_face_orientation":if incidence_ok{"PASS"}else{"FAIL"},
            "connected_solid_components":"NOT_RUN","component_explanation":"Connected closed boundary shells checked; multiple shells may be cavities, not disconnected solids",
            "planar_linear_trim_face_degeneracy":if checked_planar_faces==0{"NOT_APPLICABLE"}else if degenerate_planar_faces==0{"PASS"}else{"FAIL"},
            "checked_planar_linear_faces":checked_planar_faces,"degenerate_planar_linear_faces":degenerate_planar_faces,
            "line_edge_degeneracy":if degenerate_lines==0{"PASS"}else{"FAIL"},"degenerate_line_count":degenerate_lines,"unchecked_curved_edge_count":curved_edges,
            "structural_closed_manifold":"PASS","curve_surface_consistency":geometry,
            "self_intersection":"NOT_RUN","trim_parameter_consistency":"NOT_RUN","outward_orientation":"NOT_RUN","degenerate_geometry":"NOT_RUN",
            "overall":if geometry=="FAIL" || !incidence_ok || degenerate_lines>0 || degenerate_planar_faces>0 {"FAIL"} else {"INCONCLUSIVE"},"shell_count":s.boundary.boundaries.len(),
            "limitations":["Closure is not full geometric validity; intersection-curve IncludeCurve is unimplemented and released revolution IncludeCurve can recurse; both skipped; no self-intersection certification"]}),
        )
    }
    pub fn topology_query(&self, h: &GeometryHandle) -> Result<Value, GeometryError> {
        let s = read(h)?;
        reconstruct(&s)?;
        let shells:Vec<_>=s.boundary.boundaries.iter().zip(&s.names).map(|(b,n)| {
            let edges:Vec<_>=b.edges.iter().enumerate().map(|(i,e)|json!({"id":n.edges[i],"vertices":[n.vertices[e.vertices.0],n.vertices[e.vertices.1]],"curve_type":curve_type(&e.curve)})).collect();
            let faces:Vec<_>=b.faces.iter().enumerate().map(|(i,f)| {
                let loops:Vec<_>=f.boundaries.iter().map(|w|w.iter().map(|e|json!({"edge_id":n.edges[e.index],"orientation":e.orientation})).collect::<Vec<_>>()).collect();
                json!({"id":n.faces[i],"surface_type":surface_type(&f.surface),"orientation":f.orientation,"loops":loops})
            }).collect();
            json!({"id":n.shell,"vertex_ids":n.vertices,"edges":edges,"faces":faces})
        }).collect();
        Ok(
            json!({"resource_id":h.resource_id,"content_hash":h.content_hash,"shells":shells,
            "parent_resources":s.parent_resources,"invalidated_topology":s.invalidated_topology,
            "naming_policy":"opaque persisted IDs scoped to immutable resource; all replaced on geometry edits; split/merge history UNKNOWN"}),
        )
    }
    pub fn face_inspect(&self, h: &GeometryHandle, id: &str) -> Result<Value, GeometryError> {
        let s = read(h)?;
        reconstruct(&s)?;
        for (b, n) in s.boundary.boundaries.iter().zip(&s.names) {
            if let Some(i) = n.faces.iter().position(|x| x == id) {
                return Ok(
                    json!({"id":id,"resource_id":h.resource_id,"geometry":b.faces[i],"pcurves":"NOT_STORED; 3D oriented trim wires bound surface"}),
                );
            }
        }
        Err(GeometryError::InvalidTopology(
            "Unknown/deleted/invalidated face reference in this solid".into(),
        ))
    }
    pub fn edge_inspect(&self, h: &GeometryHandle, id: &str) -> Result<Value, GeometryError> {
        let s = read(h)?;
        reconstruct(&s)?;
        for (b, n) in s.boundary.boundaries.iter().zip(&s.names) {
            if let Some(i) = n.edges.iter().position(|x| x == id) {
                let faces: Vec<_> = b
                    .faces
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.boundaries.iter().flatten().any(|e| e.index == i))
                    .map(|(j, _)| n.faces[j].clone())
                    .collect();
                return Ok(
                    json!({"id":id,"resource_id":h.resource_id,"geometry":b.edges[i],"adjacent_faces":faces}),
                );
            }
        }
        Err(GeometryError::InvalidTopology(
            "Unknown/deleted/invalidated edge reference in this solid".into(),
        ))
    }
    pub fn conversion_report(&self, tol: f64) -> Result<Value, GeometryError> {
        tolerance(tol)?;
        Ok(
            json!({"source_representation":"brep","target_representation":"mesh","tolerance_mm":tol,
            "method":"Truck trimmed-face triangulation","lossy":true,"backend":TRUCK_BACKEND,"backend_version":TRUCK_VERSION,
            "limitations":["Requested numerical deflection, not a certified global Hausdorff bound; angular/UV guarantees unavailable"]}),
        )
    }
    pub fn mass_properties(&self, h: &GeometryHandle, tol: f64) -> Result<Value, GeometryError> {
        let m = self.tessellate(
            h,
            TessellationOptions {
                chord_tolerance_mm: tol,
                ..Default::default()
            },
        )?;
        let (v, a) = m.signed_volume_and_area();
        Ok(
            json!({"volume_mm3":v.abs(),"area_mm2":a,"centroid_mm":m.center_of_mass(),"bounds_mm":m.bounds(),
            "method":"tessellated boundary integral ESTIMATE, not exact B-Rep integration","tolerance_mm":tol,
            "inertia":"UNSUPPORTED_CAPABILITY","conversion":self.conversion_report(tol)?}),
        )
    }
    /// Native surface/topology STEP output, distinct from faceted mesh STEP.
    /// Planar enclosure independently checked in OCCT; not universal certified interchange.
    pub fn export_step(&self, h: &GeometryHandle) -> Result<Vec<u8>, GeometryError> {
        let s = read(h)?;
        reconstruct(&s)?;
        guarded(|| {
            let bytes = truck_stepio::out::CompleteStepDisplay::new(
                truck_stepio::out::StepModel::from(&s.boundary),
                Default::default(),
            )
            .to_string()
            .into_bytes();
            verify_native_step_structure(&bytes)?;
            Ok(bytes)
        })
    }
    /// Released backend has no qualified fillet implementation; never approximate it.
    pub fn fillet(
        &self,
        _geometry: &GeometryHandle,
        _edge: &str,
        _radius_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        Err(unsupported(
            "fillet",
            "No qualified fillet implementation in pinned released Truck backend",
        ))
    }
    pub fn unsupported_conversion(&self, target: &str) -> GeometryError {
        unsupported(
            "conversion",
            &format!("No validated {target} conversion; no silent mesh fitting/SDF fallback"),
        )
    }
}
fn curve_type(c: &Curve) -> &'static str {
    match c {
        Curve::Line(_) => "line",
        Curve::BSplineCurve(_) => "bspline",
        Curve::NurbsCurve(_) => "nurbs",
        Curve::IntersectionCurve(_) => "intersection",
    }
}
fn surface_type(s: &Surface) -> &'static str {
    match s {
        Surface::Plane(_) => "plane",
        Surface::BSplineSurface(_) => "bspline",
        Surface::NurbsSurface(_) => "nurbs",
        Surface::RevolutedCurve(_) => "surface_of_revolution",
    }
}
impl GeometryKernel for TruckBrepKernel {
    fn capabilities(&self) -> KernelCapabilities {
        KernelCapabilities {
        backend_name:TRUCK_BACKEND.into(),backend_version:TRUCK_VERSION.into(),representation:RepresentationFamily::Brep,
        exact_analytic_surfaces:true,persistent_topology_naming:false,
        primitives:vec!["box".into(),"cube".into(),"cone".into(),"cylinder".into(),"sphere".into(),"torus".into()],
        boolean_operations:vec!["union".into(),"difference".into(),"intersection".into()],
        feature_operations:vec!["convex_profile_extrude".into(),"positive_y_profile_full_revolve_x".into()],mesh_operations:vec![],sdf_operations:vec![],default_linear_tolerance_mm:0.05,
        limitations:vec!["EXPERIMENTAL true boundary topology; analytic planes and rational/revolution surfaces, floating-point not symbolic exactness".into(),
        "Transverse booleans only; tangent/coplanar behavior unqualified; upstream panic/refusal becomes error, never mesh fallback".into(),
        "Mass/area/bounds are tessellation ESTIMATES. Full geometric validity, pcurves, persistent naming across edits, exact inertia, fillet, sweep, native STEP import unsupported".into(),
        "Native STEP export experimental: planar enclosure independently validated in OCCT; no universal conformance certification".into()]}
    }
    fn create_primitive(&self, spec: PrimitiveSpec) -> Result<GeometryHandle, GeometryError> {
        spec.validate()?;
        let dimensions = match &spec {
            PrimitiveSpec::Box { size } => size.to_vec(),
            PrimitiveSpec::Cube { size } => vec![*size],
            PrimitiveSpec::Cylinder { radius, height, .. } => vec![*radius, *height],
            PrimitiveSpec::Cone {
                radius_bottom,
                radius_top,
                height,
                ..
            } => vec![*radius_bottom, *radius_top, *height],
            PrimitiveSpec::Sphere { radius, .. } => vec![*radius],
            PrimitiveSpec::Torus {
                major_radius,
                minor_radius,
                ..
            } => vec![*major_radius, *minor_radius],
            _ => {
                return Err(unsupported(
                    "primitive",
                    "Primitive is not qualified by the boundary adapter",
                ))
            }
        };
        if dimensions
            .iter()
            .any(|d| *d > 10000. || (*d > 0. && *d < 0.01))
        {
            return Err(GeometryError::InvalidParameter("B-Rep primitive dimensions must be 0.01..=10000 mm (zero cone endpoint radius allowed)".into()));
        }
        guarded(|| {
            let solid = match spec {
                PrimitiveSpec::Box { size } => block(size),
                PrimitiveSpec::Cube { size } => block([size; 3]),
                PrimitiveSpec::Cylinder { radius, height, .. } => {
                    let v = builder::vertex(Point3::new(radius, 0., -height / 2.));
                    let w = builder::rsweep(
                        &v,
                        Point3::new(0., 0., -height / 2.),
                        Vector3::unit_z(),
                        Rad(7.),
                    );
                    let f = builder::try_attach_plane(&[w])
                        .map_err(|e| GeometryError::InvalidTopology(e.to_string()))?;
                    builder::tsweep(&f, Vector3::new(0., 0., height))
                }
                PrimitiveSpec::Cone {
                    radius_bottom: rb,
                    radius_top: rt,
                    height,
                    ..
                } => {
                    let mut vertices = vec![builder::vertex(Point3::new(0., 0., height / 2.))];
                    if rt > 0. {
                        vertices.push(builder::vertex(Point3::new(rt, 0., height / 2.)));
                    }
                    if rb > 0. {
                        vertices.push(builder::vertex(Point3::new(rb, 0., -height / 2.)));
                    }
                    vertices.push(builder::vertex(Point3::new(0., 0., -height / 2.)));
                    let w: Wire = vertices
                        .windows(2)
                        .map(|v| builder::line(&v[0], &v[1]))
                        .collect();
                    Solid::new(vec![builder::cone(&w, Vector3::unit_z(), Rad(7.))])
                }
                PrimitiveSpec::Sphere { radius, .. } => {
                    let v = builder::vertex(Point3::new(0., radius, 0.));
                    let w: Wire = builder::rsweep(
                        &v,
                        Point3::origin(),
                        Vector3::unit_x(),
                        Rad(std::f64::consts::PI),
                    );
                    Solid::new(vec![builder::cone(&w, Vector3::unit_y(), Rad(7.))])
                }
                PrimitiveSpec::Torus {
                    major_radius: r,
                    minor_radius: t,
                    ..
                } => {
                    let v = builder::vertex(Point3::new(r, 0., t));
                    let w = builder::rsweep(&v, Point3::new(r, 0., 0.), Vector3::unit_y(), Rad(7.));
                    Solid::new(vec![builder::rsweep(
                        &w,
                        Point3::origin(),
                        Vector3::unit_z(),
                        Rad(7.),
                    )])
                }
                _ => {
                    return Err(unsupported(
                        "primitive",
                        "Primitive not qualified by this adapter; capsule and sheet refused",
                    ))
                }
            };
            self.pack(solid, 0.05, &[], "primitive")
        })
    }
    fn apply_transform(
        &self,
        h: &GeometryHandle,
        tf: &Transform3D,
    ) -> Result<GeometryHandle, GeometryError> {
        tf.validate()
            .map_err(|e| GeometryError::InvalidParameter(e.message))?;
        // Restrict to rigid positive transforms initially; do not distort analytic metric silently.
        if tf.scale.iter().any(|s| (s - 1.0).abs() > 1e-9) {
            return Err(unsupported(
                "transform",
                "Only unit-scale rigid transforms qualified",
            ));
        }
        let s = read(h)?;
        let solid = reconstruct(&s)?;
        let mat = Matrix4::from_cols(
            Vector4::from(tf.to_matrix().col(0).to_array()),
            Vector4::from(tf.to_matrix().col(1).to_array()),
            Vector4::from(tf.to_matrix().col(2).to_array()),
            Vector4::from(tf.to_matrix().col(3).to_array()),
        );
        guarded(|| {
            self.pack(
                builder::transformed(&solid, mat),
                s.tolerance_mm,
                &[h],
                "rigid_transform",
            )
        })
    }
    fn boolean_operation(
        &self,
        op: BooleanOperation,
        a: &GeometryHandle,
        b: &GeometryHandle,
        tol: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        tolerance(tol)?;
        let x = read(a)?;
        let y = read(b)?;
        let lhs = reconstruct(&x)?;
        let mut rhs = reconstruct(&y)?;
        check_mesh_size(
            [&x.boundary, &y.boundary],
            tol,
            TessellationOptions::default().max_triangles,
        )?;
        guarded(|| {
            let result = match op {
                BooleanOperation::Union => truck_shapeops::or(&lhs, &rhs, tol),
                BooleanOperation::Intersection => truck_shapeops::and(&lhs, &rhs, tol),
                BooleanOperation::Difference => {
                    rhs.not();
                    truck_shapeops::and(&lhs, &rhs, tol)
                }
            }
            .ok_or_else(|| GeometryError::BooleanFailed {
                backend: TRUCK_BACKEND.into(),
                reason: "Truck refused boundary intersection/classification; no mesh fallback"
                    .into(),
            })?;
            self.pack(result, tol, &[a, b], "boolean")
        })
    }
    fn inspect(&self, h: &GeometryHandle) -> Result<GeometryInspection, GeometryError> {
        let s = read(h)?;
        let solid = reconstruct(&s)?;
        let mesh = self.tessellate(h, TessellationOptions::default())?;
        let stats = splendor_kernel_mesh::analyze_mesh_topology(&mesh);
        let bounds = mesh
            .bounds()
            .ok_or_else(|| GeometryError::InvalidTopology("No display geometry".into()))?;
        let (volume, area) = mesh.signed_volume_and_area();
        Ok(GeometryInspection {
            representation: RepresentationFamily::Brep,
            backend_name: TRUCK_BACKEND.into(),
            backend_version: TRUCK_VERSION.into(),
            bounds,
            dimensions: bounds.dimensions(),
            volume: volume.abs(),
            surface_area: area,
            center_of_mass: mesh.center_of_mass(),
            vertex_count: s.boundary.boundaries.iter().map(|s| s.vertices.len()).sum(),
            edge_count: s.boundary.boundaries.iter().map(|s| s.edges.len()).sum(),
            triangle_count: mesh.indices.len(),
            analytic_face_count: solid.face_iter().count(),
            is_manifold: true,
            is_watertight: true,
            is_oriented: true,
            genus: stats.genus,
            degenerate_triangles: stats.degenerate_triangles,
            open_boundary_edges: stats.open_boundary_edges,
            non_manifold_edges: stats.non_manifold_edges,
            tolerance_mm: s.tolerance_mm,
            faces: vec![],
        })
    }
    fn tessellate(
        &self,
        h: &GeometryHandle,
        opts: TessellationOptions,
    ) -> Result<MeshData, GeometryError> {
        tolerance(opts.chord_tolerance_mm)?;
        let s = read(h)?;
        reconstruct(&s)?;
        check_mesh_size([&s.boundary], opts.chord_tolerance_mm, opts.max_triangles)?;
        guarded(|| {
            // The robust variant also finds surface parameters near poles and seams; the
            // plain one fails on larger spheres and tori (radius 100 mm, for example).
            let meshed = s.boundary.robust_triangulation(opts.chord_tolerance_mm);
            if meshed
                .boundaries
                .iter()
                .flat_map(|s| &s.faces)
                .any(|f| f.surface.is_none())
            {
                return Err(GeometryError::KernelFailure(
                    "Truck could not tessellate every trimmed face".into(),
                ));
            }
            let mut p = meshed.to_polygon();
            // Only positions are kept. Welding also the normals and UVs compares every pair
            // of equal values (all along a cylinder side), which needs gigabytes.
            {
                let mesh = &mut p.debug_editor();
                mesh.attributes.normals.clear();
                mesh.attributes.uv_coords.clear();
                for vertex in mesh.faces.face_iter_mut().flatten() {
                    vertex.uv = None;
                    vertex.nor = None;
                }
            }
            p.put_together_same_attrs(1e-7).remove_unused_attrs();
            let mesh = MeshData {
                positions: p.positions().iter().map(|p| [p.x, p.y, p.z]).collect(),
                indices: p
                    .faces()
                    .triangle_iter()
                    .map(|t| t.map(|v| v.pos as u32))
                    // Welding collapses the triangles at a pole to zero area.
                    .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
                    .collect(),
                normals: vec![],
                uvs: vec![],
                face_groups: vec![],
                conversion_lossy: true,
                source_representation: Some(RepresentationFamily::Brep),
            };
            if mesh.positions.len() > 1_000_000 || mesh.indices.len() > 2_000_000 {
                return Err(GeometryError::KernelFailure(
                    "Display mesh exceeds budget (post-allocation check)".into(),
                ));
            }
            Ok(mesh)
        })
    }
}

/// Structural validation of the controlled native writer, not an independent CAD checker.
pub fn verify_native_step_structure(bytes: &[u8]) -> Result<(), GeometryError> {
    let text =
        std::str::from_utf8(bytes).map_err(|e| GeometryError::InvalidTopology(e.to_string()))?;
    if !text.starts_with("ISO-10303-21;")
        || !text.trim_end().ends_with("END-ISO-10303-21;")
        || !text.contains("MANIFOLD_SOLID_BREP")
    {
        return Err(GeometryError::InvalidTopology(
            "Incomplete native STEP envelope".into(),
        ));
    }
    let mut definitions = std::collections::HashSet::new();
    let mut references = vec![];
    let mut rest = text;
    while let Some(i) = rest.find('#') {
        rest = &rest[i + 1..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(GeometryError::InvalidTopology(
                "Invalid STEP entity reference".into(),
            ));
        }
        let id = &rest[..end];
        if rest[end..].trim_start().starts_with('=') && !definitions.insert(id) {
            return Err(GeometryError::InvalidTopology(
                "Duplicate STEP entity definition".into(),
            ));
        }
        references.push(id);
        rest = &rest[end..];
    }
    if references.iter().any(|id| !definitions.contains(id)) {
        return Err(GeometryError::InvalidTopology(
            "Unresolved STEP entity reference".into(),
        ));
    }
    Ok(())
}

#[path = "topology_impl.rs"]
mod topology_impl;

#[cfg(test)]
mod tests {
    use super::*;

    /// The triangle budget is checked against this estimate, so it must not fall short of
    /// what truck builds, nor run so high that solids well within the budget are refused.
    #[test]
    fn mesh_estimate_of_revolved_solids_matches_what_is_built() {
        for spec in [
            PrimitiveSpec::Sphere {
                radius: 100.,
                segments: 32,
            },
            PrimitiveSpec::Torus {
                major_radius: 100.,
                minor_radius: 30.,
                major_segments: 32,
                minor_segments: 16,
            },
        ] {
            let handle = TruckBrepKernel.create_primitive(spec.clone()).unwrap();
            let solid = read(&handle).unwrap();
            let estimate: usize = solid
                .boundary
                .boundaries
                .iter()
                .flat_map(|shell| &shell.faces)
                .map(|face| 2 * grid_cells(&face.surface, 0.05, usize::MAX).unwrap())
                .sum();
            let built = TruckBrepKernel
                .tessellate(&handle, TessellationOptions::default())
                .unwrap()
                .indices
                .len();
            assert!(
                estimate * 10 >= built * 9 && estimate <= built * 2,
                "{spec:?}: estimated {estimate}, built {built}"
            );
        }
    }
}
