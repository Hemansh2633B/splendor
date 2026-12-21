use super::*;
use crate::topology::*;
use splendor_core::{ErrorCode, SplendorError};
fn checked(h: &GeometryHandle) -> Result<StoredSolid, SplendorError> {
    let s = read(h).map_err(|e| e.into_splendor_error("topology"))?;
    reconstruct(&s).map_err(|e| e.into_splendor_error("topology"))?;
    Ok(s)
}
fn array(v: Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}
fn vector(v: [f64; 3]) -> Vector3 {
    Vector3::new(v[0], v[1], v[2])
}
fn box_of(points: &[Point3]) -> Option<BoxRange> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in points {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (!points.is_empty()).then_some(BoxRange { min, max })
}
impl TruckBrepKernel {
    /// Measurements never establish correspondence. Curved edges are sampled.
    pub fn topology_descriptors(
        &self,
        h: &GeometryHandle,
        scope: &TopologyScope,
        tol: f64,
    ) -> Result<Vec<TopologyDescriptor>, SplendorError> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tolerance(tol).map_err(|e| e.into_splendor_error("topology"))?;
        let s = checked(h)?;
        let mut out = vec![];
        for (b, n) in s.boundary.boundaries.iter().zip(&s.names) {
            let samples: Vec<Vec<Point3>> = b
                .edges
                .iter()
                .map(|e| {
                    if matches!(e.curve, Curve::Line(_)) {
                        vec![b.vertices[e.vertices.0], b.vertices[e.vertices.1]]
                    } else {
                        e.curve.parameter_division(e.curve.range_tuple(), tol).1
                    }
                })
                .collect();
            let face_types: Vec<String> = b
                .faces
                .iter()
                .map(|f| surface_type(&f.surface).into())
                .collect();
            for kind in [
                TopologyKind::Vertex,
                TopologyKind::Edge,
                TopologyKind::Face,
                TopologyKind::Shell,
            ] {
                let ids = match kind {
                    TopologyKind::Vertex => &n.vertices,
                    TopologyKind::Edge => &n.edges,
                    TopologyKind::Face => &n.faces,
                    TopologyKind::Shell => std::slice::from_ref(&n.shell),
                };
                for (i, id) in ids.iter().enumerate() {
                    let mut d = TopologyDescriptor {
                        reference: scope.reference(h, kind, id.clone()),
                        geometry_type: String::new(),
                        units: "mm; area:mm2; angle:rad".into(),
                        coordinate_frame: "resource_local".into(),
                        position_mm: None,
                        bounds_mm: None,
                        normal: None,
                        direction: None,
                        plane_offset_mm: None,
                        area_mm2: None,
                        length_mm: None,
                        adjacent_ids: vec![],
                        adjacent_face_surface_types: vec![],
                        measurement_method:
                            "topological incidence; measurements unavailable unless populated"
                                .into(),
                        matched_predicates: vec![],
                    };
                    match kind {
                        TopologyKind::Vertex => {
                            d.geometry_type = "point".into();
                            d.position_mm = Some(array(b.vertices[i].to_vec()));
                            d.bounds_mm = box_of(&[b.vertices[i]]);
                            for (j, e) in b.edges.iter().enumerate() {
                                if e.vertices.0 == i || e.vertices.1 == i {
                                    d.adjacent_ids.push(n.edges[j].clone());
                                }
                            }
                            for (j, f) in b.faces.iter().enumerate() {
                                if f.boundaries.iter().flatten().any(|e| {
                                    let v = b.edges[e.index].vertices;
                                    v.0 == i || v.1 == i
                                }) {
                                    d.adjacent_ids.push(n.faces[j].clone());
                                    d.adjacent_face_surface_types.push(face_types[j].clone());
                                }
                            }
                            d.measurement_method = "stored boundary vertex".into();
                        }
                        TopologyKind::Edge => {
                            let e = &b.edges[i];
                            let pts = &samples[i];
                            d.geometry_type = curve_type(&e.curve).into();
                            d.length_mm =
                                Some(pts.windows(2).map(|w| (w[1] - w[0]).magnitude()).sum());
                            d.bounds_mm = box_of(pts);
                            d.adjacent_ids = vec![
                                n.vertices[e.vertices.0].clone(),
                                n.vertices[e.vertices.1].clone(),
                            ];
                            if matches!(e.curve, Curve::Line(_)) {
                                let v = b.vertices[e.vertices.1] - b.vertices[e.vertices.0];
                                if v.magnitude() > 1e-12 {
                                    d.direction = Some(array(v.normalize()));
                                }
                                d.measurement_method = "line endpoint exact floating-point".into();
                            } else {
                                d.measurement_method=format!("curve polyline ESTIMATE at {tol} mm; bounds not certified extrema");
                            }
                            for (j, f) in b.faces.iter().enumerate() {
                                if f.boundaries.iter().flatten().any(|x| x.index == i) {
                                    d.adjacent_ids.push(n.faces[j].clone());
                                    d.adjacent_face_surface_types.push(face_types[j].clone());
                                }
                            }
                            // Position means endpoint midpoint, not an arc-length centroid.
                            d.position_mm = Some(array(
                                (b.vertices[e.vertices.0].to_vec()
                                    + b.vertices[e.vertices.1].to_vec())
                                    / 2.,
                            ));
                        }
                        TopologyKind::Face => {
                            let f = &b.faces[i];
                            d.geometry_type = face_types[i].clone();
                            for e in f.boundaries.iter().flatten() {
                                d.adjacent_ids.push(n.edges[e.index].clone());
                                let v = b.edges[e.index].vertices;
                                d.adjacent_ids
                                    .extend([n.vertices[v.0].clone(), n.vertices[v.1].clone()]);
                                for (j, other) in b.faces.iter().enumerate() {
                                    if j != i
                                        && other
                                            .boundaries
                                            .iter()
                                            .flatten()
                                            .any(|x| x.index == e.index)
                                    {
                                        d.adjacent_ids.push(n.faces[j].clone());
                                        d.adjacent_face_surface_types.push(face_types[j].clone());
                                    }
                                }
                            }
                            if let Surface::Plane(p) = &f.surface {
                                let normal = p.normal() * if f.orientation { 1. } else { -1. };
                                d.normal = Some(array(normal));
                                d.plane_offset_mm = Some(normal.dot(p.origin().to_vec()));
                                let mut area = 0.;
                                let mut moment = Vector3::zero();
                                let mut all = vec![];
                                let mut straight = true;
                                for wire in &f.boundaries {
                                    let mut pts = vec![];
                                    for edge in wire {
                                        let mut v = samples[edge.index].clone();
                                        straight &=
                                            matches!(b.edges[edge.index].curve, Curve::Line(_));
                                        if !edge.orientation {
                                            v.reverse();
                                        }
                                        if !v.is_empty() {
                                            v.pop();
                                        }
                                        pts.extend(v);
                                    }
                                    if pts.len() >= 3 {
                                        for j in 1..pts.len() - 1 {
                                            let a = (pts[j] - pts[0])
                                                .cross(pts[j + 1] - pts[0])
                                                .dot(p.normal())
                                                / 2.;
                                            area += a;
                                            moment += (pts[0].to_vec()
                                                + pts[j].to_vec()
                                                + pts[j + 1].to_vec())
                                                * (a / 3.);
                                        }
                                    }
                                    all.extend(pts);
                                }
                                if area.abs() > 1e-12 {
                                    d.position_mm = Some(array(moment / area));
                                    d.area_mm2 = Some(area.abs());
                                }
                                d.bounds_mm = box_of(&all);
                                d.measurement_method = if straight {
                                    "planar oriented polygon integral, floating-point".into()
                                } else {
                                    format!("planar sampled trim polygon ESTIMATE at {tol} mm; bounds not certified extrema")
                                };
                            }
                        }
                        TopologyKind::Shell => {
                            d.geometry_type = "closed_shell".into();
                            d.adjacent_ids = n.faces.clone();
                        }
                    }
                    d.adjacent_ids.sort();
                    d.adjacent_ids.dedup();
                    d.adjacent_face_surface_types.sort();
                    d.adjacent_face_surface_types.dedup();
                    out.push(d);
                }
            }
        }
        out.sort_by(|a, b| a.reference.topology_id.cmp(&b.reference.topology_id));
        Ok(out)
        })).unwrap_or_else(|_|Err(SplendorError::new(ErrorCode::GeometryKernelFailure,"Topology descriptor evaluation panicked; no selection returned")))
    }
    pub fn select_topology(
        &self,
        h: &GeometryHandle,
        scope: &TopologyScope,
        s: &TopologySelector,
    ) -> Result<TopologySelection, SplendorError> {
        s.validate()?;
        let all = self.topology_descriptors(h, scope, s.distance_tolerance_mm)?;
        for id in &s.adjacent_ids {
            if !all.iter().any(|d| &d.reference.topology_id == id) {
                return Err(invalid("Adjacency ID absent from current resource"));
            }
        }
        let mut matches = vec![];
        for mut d in all.into_iter().filter(|d| d.reference.kind == s.kind) {
            if s.geometry_type
                .as_ref()
                .is_some_and(|t| t != &d.geometry_type)
            {
                continue;
            }
            let mut ok = true;
            let mut reasons = vec!["kind".into()];
            if s.geometry_type.is_some() {
                reasons.push("geometry_type".into());
            }
            macro_rules! range {
                ($predicate:expr,$value:expr,$tol:expr,$name:expr) => {
                    if let Some(r) = $predicate {
                        let v = $value.ok_or_else(|| {
                            SplendorError::unsupported(concat!("Descriptor unavailable: ", $name))
                        })?;
                        if v < r.min - $tol || v > r.max + $tol {
                            ok = false;
                        } else {
                            reasons.push($name.into());
                        }
                    }
                };
            }
            range!(&s.area_mm2, d.area_mm2, s.area_tolerance_mm2, "area_mm2");
            range!(
                &s.length_mm,
                d.length_mm,
                s.distance_tolerance_mm,
                "length_mm"
            );
            range!(
                &s.plane_offset_mm,
                d.plane_offset_mm,
                s.distance_tolerance_mm,
                "plane_offset_mm"
            );
            for (predicate, value, name) in [
                (&s.normal, d.normal, "normal"),
                (&s.direction, d.direction, "direction"),
            ] {
                if let Some(p) = predicate {
                    let v = vector(value.ok_or_else(|| {
                        SplendorError::unsupported(format!(
                            "{name} undefined for candidate kind/geometry"
                        ))
                    })?);
                    let dot = v.dot(vector(p.direction).normalize());
                    let angle = if name == "direction" { dot.abs() } else { dot }
                        .clamp(-1., 1.)
                        .acos();
                    if angle > p.angular_tolerance_rad {
                        ok = false;
                    } else {
                        reasons.push(name.into());
                    }
                }
            }
            if let Some(p) = &s.position_mm {
                let v = d.position_mm.ok_or_else(|| {
                    SplendorError::unsupported("Position unavailable for this geometry")
                })?;
                if !(0..3).all(|i| {
                    v[i] >= p.min[i] - s.distance_tolerance_mm
                        && v[i] <= p.max[i] + s.distance_tolerance_mm
                }) {
                    ok = false;
                } else {
                    reasons.push("position_mm".into());
                }
            }
            if let Some(p) = &s.bounds_mm {
                let b = d.bounds_mm.as_ref().ok_or_else(|| {
                    SplendorError::unsupported("Bounds unavailable for this geometry")
                })?;
                if !(0..3).all(|i| {
                    b.min[i] >= p.min[i] - s.distance_tolerance_mm
                        && b.max[i] <= p.max[i] + s.distance_tolerance_mm
                }) {
                    ok = false;
                } else {
                    reasons.push("bounds_mm contained".into());
                }
            }
            if let Some(p) = &s.distance_from {
                let v = vector(
                    d.position_mm
                        .ok_or_else(|| SplendorError::unsupported("Position unavailable"))?,
                );
                let dist = (v - vector(p.point_mm)).magnitude();
                if dist < p.range_mm.min - s.distance_tolerance_mm
                    || dist > p.range_mm.max + s.distance_tolerance_mm
                {
                    ok = false;
                } else {
                    reasons.push("distance_from".into());
                }
            }
            if !s.adjacent_ids.iter().all(|id| d.adjacent_ids.contains(id)) {
                ok = false;
            } else if !s.adjacent_ids.is_empty() {
                reasons.push("adjacent_ids".into());
            }
            if let Some(t) = &s.adjacent_face_surface_type {
                if !d.adjacent_face_surface_types.contains(t) {
                    ok = false;
                } else {
                    reasons.push("adjacent_face_surface_type".into());
                }
            }
            if ok {
                d.matched_predicates = reasons;
                matches.push(d);
            }
        }
        if s.require_unique && matches.len() != 1 {
            return Err(SplendorError::new(
                if matches.is_empty() {
                    ErrorCode::TopologyNoMatch
                } else {
                    ErrorCode::TopologyAmbiguous
                },
                "Unique topology selector requires exactly one candidate",
            )
            .with_details(json!({"candidate_count":matches.len(),"candidates":matches})));
        }
        Ok(TopologySelection {
            schema_version: 1,
            scope: scope.clone(),
            candidates: matches,
        })
    }
    pub fn validate_reference(
        &self,
        h: &GeometryHandle,
        r: &TopologyReference,
    ) -> Result<(), SplendorError> {
        if r.schema_version != 1
            || r.topology_schema_version != 1
            || r.scene_id.is_empty()
            || r.entity_id.is_empty()
            || r.resolved_scene_version.is_empty()
        {
            return Err(invalid("Malformed or unsupported reference schema/scope"));
        }
        if r.resource_id != h.resource_id
            || r.content_hash != h.content_hash
            || r.backend != h.backend_name
            || r.backend_version != h.backend_version
        {
            return Err(invalid("Reference origin resource/hash/backend mismatch"));
        }
        let s = checked(h)?;
        let found = s.names.iter().any(|n| match r.kind {
            TopologyKind::Vertex => n.vertices.contains(&r.topology_id),
            TopologyKind::Edge => n.edges.contains(&r.topology_id),
            TopologyKind::Face => n.faces.contains(&r.topology_id),
            TopologyKind::Shell => n.shell == r.topology_id,
        });
        if !found {
            return Err(invalid("Topology ID/kind absent from origin resource"));
        }
        Ok(())
    }
    pub fn resolve_topology(
        &self,
        origin: &GeometryHandle,
        current: &GeometryHandle,
        scope: &TopologyScope,
        r: &TopologyReference,
        selector: Option<&TopologySelector>,
    ) -> Result<TopologyResolution, SplendorError> {
        self.validate_reference(origin, r)?;
        checked(current)?;
        if r.scene_id != scope.scene_id || r.entity_id != scope.entity_id {
            return Err(invalid("Reference scene/entity scope mismatch"));
        }
        let same = origin.resource_id == current.resource_id
            && origin.content_hash == current.content_hash;
        let new = same.then(|| scope.reference(current, r.kind, r.topology_id.clone()));
        let lineage = self.reference_lineage(origin, current, scope, r)?;
        let semantic_candidates = selector
            .map(|s| self.select_topology(current, scope, s))
            .transpose()?;
        Ok(TopologyResolution {
            schema_version: 1,
            outcome: if same {
                if r.resolved_scene_version == scope.scene_version {
                    TopologyOutcome::Valid
                } else {
                    TopologyOutcome::Preserved
                }
            } else {
                TopologyOutcome::Unknown
            },
            original: r.clone(),
            current: new,
            lineage,
            semantic_candidates,
        })
    }
    pub fn reference_lineage(
        &self,
        origin: &GeometryHandle,
        current: &GeometryHandle,
        scope: &TopologyScope,
        r: &TopologyReference,
    ) -> Result<TopologyLineage, SplendorError> {
        self.validate_reference(origin, r)?;
        let s = checked(current)?;
        let same = origin.resource_id == current.resource_id
            && origin.content_hash == current.content_hash;
        Ok(TopologyLineage{schema_version:1,operation_id:format!("resource-operation:{}",current.resource_id),source:r.clone(),destination_resource_id:current.resource_id.clone(),results:if same{vec![scope.reference(current,r.kind,r.topology_id.clone())]}else{vec![]},relation:if same{LineageRelation::Preserved}else{LineageRelation::Unknown},method:if same{MappingMethod::ProvenIdentity}else{MappingMethod::Unknown},backend:current.backend_name.clone(),backend_version:current.backend_version.clone(),confidence:if same{"proven_resource_identity"}else{"unknown"}.into(),evidence:vec![format!("destination operation: {}",s.operation),format!("direct parent: {}",s.parent_resources.contains(&origin.resource_id))],explanation:if same{"Unchanged hash-checked immutable local geometry; scene placement does not change resource topology"}else{"Pinned Truck does not expose sufficient durable source-to-result history. No deleted, split or merged relation is inferred; semantic candidates are not identity."}.into()})
    }
}
impl TopologySelector {
    pub fn validate(&self) -> Result<(), SplendorError> {
        if self.schema_version != 1 || self.units != "mm" {
            return Err(SplendorError::invalid_argument(
                "Selector requires schema_version=1 and units=mm",
            ));
        }
        if (self.normal.is_some() || self.plane_offset_mm.is_some() || self.area_mm2.is_some())
            && self.kind != TopologyKind::Face
        {
            return Err(SplendorError::unsupported(
                "Normal, plane offset and area predicates require face kind",
            ));
        }
        if (self.direction.is_some() || self.length_mm.is_some()) && self.kind != TopologyKind::Edge
        {
            return Err(SplendorError::unsupported(
                "Direction and length predicates require edge kind",
            ));
        }
        if let Some(t) = &self.adjacent_face_surface_type {
            if !["plane", "bspline", "nurbs", "surface_of_revolution"].contains(&t.as_str()) {
                return Err(SplendorError::unsupported(
                    "Unknown adjacent face surface type",
                ));
            }
        }
        if self.convexity.is_some() {
            return Err(SplendorError::unsupported(
                "Convexity/concavity predicate is not qualified",
            ));
        }
        if !self.distance_tolerance_mm.is_finite()
            || !(0.01..=1.).contains(&self.distance_tolerance_mm)
            || !self.area_tolerance_mm2.is_finite()
            || self.area_tolerance_mm2 < 0.
        {
            return Err(SplendorError::invalid_argument("Explicit distance tolerance 0.01..1 mm and nonnegative finite area tolerance required"));
        }
        let mut ranges: Vec<&NumericRange> =
            [&self.area_mm2, &self.length_mm, &self.plane_offset_mm]
                .into_iter()
                .flatten()
                .collect();
        if let Some(d) = &self.distance_from {
            ranges.push(&d.range_mm);
            if d.point_mm.iter().any(|v| !v.is_finite()) {
                return Err(SplendorError::invalid_argument("Nonfinite distance point"));
            }
        }
        if ranges
            .iter()
            .any(|r| !r.min.is_finite() || !r.max.is_finite() || r.min > r.max)
        {
            return Err(SplendorError::invalid_argument("Invalid numeric range"));
        }
        for b in [&self.position_mm, &self.bounds_mm].into_iter().flatten() {
            if (0..3).any(|i| !b.min[i].is_finite() || !b.max[i].is_finite() || b.min[i] > b.max[i])
            {
                return Err(SplendorError::invalid_argument(
                    "Invalid position/bounds range",
                ));
            }
        }
        for p in [&self.normal, &self.direction].into_iter().flatten() {
            if p.direction.iter().any(|v| !v.is_finite())
                || vector(p.direction).magnitude() < 1e-12
                || !p.angular_tolerance_rad.is_finite()
                || !(0. ..=std::f64::consts::PI).contains(&p.angular_tolerance_rad)
            {
                return Err(SplendorError::invalid_argument(
                    "Invalid direction or explicit angular tolerance",
                ));
            }
        }
        if self.adjacent_ids.len() > 256 {
            return Err(SplendorError::invalid_argument(
                "At most 256 adjacency constraints",
            ));
        }
        if let Some(t) = &self.geometry_type {
            let allowed = match self.kind {
                TopologyKind::Face => vec!["plane", "bspline", "nurbs", "surface_of_revolution"],
                TopologyKind::Edge => vec!["line", "bspline", "nurbs", "intersection"],
                TopologyKind::Vertex => vec!["point"],
                TopologyKind::Shell => vec!["closed_shell"],
            };
            if !allowed.contains(&t.as_str()) {
                return Err(SplendorError::unsupported(
                    "Unknown geometry_type predicate",
                ));
            }
        }
        Ok(())
    }
}
