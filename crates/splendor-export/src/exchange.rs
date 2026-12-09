//! Limited, explicit mesh-based exchange writers. These are not analytic CAD exporters.
use crate::{ExportFormat, ExportablePart};
use splendor_core::SplendorError;
use splendor_kernel::MeshData;
use splendor_scene::SceneDocument;
use std::{collections::BTreeMap, fmt::Write as _};
type Output = (Vec<u8>, Vec<String>, Vec<String>);
fn meshes(parts: &[ExportablePart]) -> impl Iterator<Item = (&ExportablePart, &MeshData)> {
    parts.iter().filter_map(|p| {
        p.world_mesh
            .as_ref()
            .filter(|m| !m.indices.is_empty())
            .map(|m| (p, m))
    })
}
fn quoted(value: &str) -> String {
    serde_json::to_string(value).expect("string serialization")
}
fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
fn step_string(value: &str) -> String {
    // STEP portable string escape: encode non-ASCII as ISO 10646 UTF-16 escape blocks.
    let mut s = String::new();
    for c in value.chars() {
        if c.is_ascii() && !c.is_control() && c != '\\' {
            s.push(c);
            if c == '\'' {
                s.push(c);
            }
        } else {
            s.push_str("\\X2\\");
            for u in c.encode_utf16(&mut [0; 2]) {
                let _ = write!(s, "{u:04X}");
            }
            s.push_str("\\X0\\");
        }
    }
    s
}
fn real(n: f64) -> String {
    format!("{n:.15E}")
}
fn ids(values: &[usize]) -> String {
    values
        .iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",")
}
fn closed(mesh: &MeshData) -> bool {
    let mut edges = BTreeMap::<(u32, u32), (usize, i32)>::new();
    let mut volume = 0.;
    for t in &mesh.indices {
        let a = glam::DVec3::from_array(mesh.positions[t[0] as usize]);
        let b = glam::DVec3::from_array(mesh.positions[t[1] as usize]);
        let c = glam::DVec3::from_array(mesh.positions[t[2] as usize]);
        if (b - a).cross(c - a).length_squared() <= 1e-24 {
            return false;
        }
        volume += a.dot(b.cross(c)) / 6.;
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let v = edges.entry((a.min(b), a.max(b))).or_default();
            v.0 += 1;
            v.1 += if a < b { 1 } else { -1 };
        }
    }
    volume > 0.
        && edges
            .values()
            .all(|&(count, balance)| count == 2 && balance == 0)
}
pub fn serialize(
    scene: &SceneDocument,
    parts: &[ExportablePart],
    format: ExportFormat,
) -> Result<Output, SplendorError> {
    if meshes(parts).next().is_none() {
        return Err(SplendorError::invalid_argument(
            "Exchange export requires at least one nonempty mesh",
        ));
    }
    if format == ExportFormat::ThreeMf && parts.iter().any(|p| [&p.name, &p.entity_id].iter().any(|s| s.chars().any(|c| !matches!(c as u32, 0x9 | 0xA | 0xD | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF)))) {
        return Err(SplendorError::invalid_argument("3MF names must contain valid XML 1.0 characters"));
    }
    if scene.coordinates.up_axis.as_str() != "+Z"
        || scene.coordinates.handedness != splendor_core::Handedness::Right
    {
        return Err(SplendorError::unsupported(
            "Exchange writers currently require right-handed +Z-up documents",
        ));
    }
    match format {
        ExportFormat::Step => step(scene, parts),
        ExportFormat::Iges => iges(scene, parts),
        ExportFormat::Fbx => fbx(scene, parts),
        ExportFormat::Usd => usda(scene, parts),
        ExportFormat::ThreeMf => three_mf(scene, parts),
        _ => Err(SplendorError::unsupported("Not an exchange writer")),
    }
}
fn usda(scene: &SceneDocument, parts: &[ExportablePart]) -> Result<Output, SplendorError> {
    let mut s=format!("#usda 1.0\n(\n    defaultPrim = \"Splendor\"\n    metersPerUnit = {}\n    upAxis = \"Z\"\n)\ndef Xform \"Splendor\" {{\n    custom string splendor:scene_version = {}\n",scene.units.length.to_mm_factor()/1000.,quoted(&scene.version_id));
    for (i, (p, m)) in meshes(parts).enumerate() {
        // Generated prim names are valid USD identifiers even when entity IDs contain punctuation.
        let _=writeln!(s,"    def Mesh \"Part_{i}\" {{\n        custom string splendor:entity_id = {}\n        custom string splendor:display_name = {}\n        uniform token subdivisionScheme = \"none\"\n        uniform token orientation = \"rightHanded\"",quoted(&p.entity_id),quoted(&p.name));
        let points = m
            .positions
            .iter()
            .map(|p| format!("({}, {}, {})", real(p[0]), real(p[1]), real(p[2])))
            .collect::<Vec<_>>()
            .join(", ");
        let _=writeln!(s,"        point3f[] points = [{points}]\n        int[] faceVertexCounts = [{}]\n        int[] faceVertexIndices = [{}]",vec!["3";m.indices.len()].join(", "),m.indices.iter().flatten().map(u32::to_string).collect::<Vec<_>>().join(", "));
        if let Some(mat) = p
            .material_id
            .as_ref()
            .and_then(|id| scene.materials.get(id))
        {
            let c = mat.base_color;
            let _=writeln!(s,"        color3f[] primvars:displayColor = [({}, {}, {})] (\n            interpolation = \"constant\"\n        )\n        float[] primvars:displayOpacity = [{}] (\n            interpolation = \"constant\"\n        )",real(c[0]),real(c[1]),real(c[2]),real(c[3]));
        }
        s.push_str("    }\n");
    }
    s.push_str("}\n");
    Ok((s.into_bytes(),vec!["world_space_meshes".into(),"entity_ids".into(),"units_and_up_axis".into()],vec!["ASCII USDA, not binary USDC or USDZ. Hierarchy/transforms are flattened; no CAD history, UVs, textures, normals, or full PBR shading. Display color/opacity only where assigned.".into()]))
}
fn fbx(scene: &SceneDocument, parts: &[ExportablePart]) -> Result<Output, SplendorError> {
    let count = meshes(parts).count();
    let mut s=format!("; FBX 7.4.0 project file\nFBXHeaderExtension:  {{\n    FBXHeaderVersion: 1003\n    FBXVersion: 7400\n    Creator: \"Splendor mesh exporter\"\n}}\nGlobalSettings:  {{\n    Version: 1000\n    Properties70:  {{\n        P: \"UpAxis\", \"int\", \"Integer\", \"\",2\n        P: \"UpAxisSign\", \"int\", \"Integer\", \"\",1\n        P: \"FrontAxis\", \"int\", \"Integer\", \"\",1\n        P: \"FrontAxisSign\", \"int\", \"Integer\", \"\",-1\n        P: \"CoordAxis\", \"int\", \"Integer\", \"\",0\n        P: \"CoordAxisSign\", \"int\", \"Integer\", \"\",1\n        P: \"UnitScaleFactor\", \"double\", \"Number\", \"\",{}\n    }}\n}}\nDocuments:  {{\n    Count: 1\n    Document: 1, \"Scene\", \"Scene\" {{\n        RootNode: 0\n    }}\n}}\nReferences:  {{\n}}\nDefinitions:  {{\n    Version: 100\n    Count: {}\n    ObjectType: \"Geometry\" {{\n        Count: {count}\n    }}\n    ObjectType: \"Model\" {{\n        Count: {count}\n    }}\n}}\nObjects:  {{\n",real(scene.units.length.to_mm_factor()/10.),2*count);
    for (i, (p, m)) in meshes(parts).enumerate() {
        let geometry = 1000 + i * 2;
        let model = geometry + 1;
        let _=writeln!(s,"    Geometry: {geometry}, {}, \"Mesh\" {{\n        GeometryVersion: 124\n        Vertices: *{} {{\n            a: {}\n        }}\n        PolygonVertexIndex: *{} {{\n            a: {}\n        }}\n    }}",quoted(&format!("Geometry::{}",p.entity_id)),m.positions.len()*3,m.positions.iter().flatten().map(|v|real(*v)).collect::<Vec<_>>().join(","),m.indices.len()*3,m.indices.iter().flat_map(|t|[t[0] as i64,t[1] as i64,-(t[2] as i64)-1]).map(|v|v.to_string()).collect::<Vec<_>>().join(","));
        let _=writeln!(s,"    Model: {model}, {}, \"Mesh\" {{\n        Version: 232\n        Properties70:  {{\n            P: \"Lcl Translation\", \"Lcl Translation\", \"\", \"A\",0,0,0\n            P: \"Lcl Rotation\", \"Lcl Rotation\", \"\", \"A\",0,0,0\n            P: \"Lcl Scaling\", \"Lcl Scaling\", \"\", \"A\",1,1,1\n        }}\n        Shading: T\n        Culling: \"CullingOff\"\n    }}",quoted(&format!("Model::{}",p.entity_id)));
    }
    s.push_str("}\nConnections:  {\n");
    for i in 0..count {
        let g = 1000 + i * 2;
        let _ = writeln!(s, "    C: \"OO\",{g},{}\n    C: \"OO\",{},0", g + 1, g + 1);
    }
    s.push_str("}\n");
    // Comment separator also avoids overly broad binary sniffers in common importers.
    s = s.replacen(
        "project file\n",
        &format!("project file\n;{}\n", "-".repeat(240)),
        1,
    );
    // Widely used ASCII FBX parsers require tab-indented node nesting.
    let s = s
        .lines()
        .map(|line| {
            let spaces = line.bytes().take_while(|b| *b == b' ').count();
            format!("{}{}\n", "\t".repeat(spaces / 4), &line[spaces..])
        })
        .collect::<String>();
    Ok((s.into_bytes(),vec!["named_world_space_meshes".into(),"units_and_up_axis".into()],vec!["ASCII FBX 7.4 mesh subset. Flattened hierarchy; no materials, explicit normals, UVs, animation, rigging, or CAD history. Importer support for ASCII FBX varies.".into()]))
}
struct Step {
    text: String,
    next: usize,
}
impl Step {
    fn add(&mut self, entity: String) -> usize {
        let id = self.next;
        self.next += 1;
        let _ = writeln!(self.text, "#{id}={entity};");
        id
    }
}
fn step(scene: &SceneDocument, parts: &[ExportablePart]) -> Result<Output, SplendorError> {
    let mut d = Step {
        text: String::new(),
        next: 1,
    };
    let app=d.add("APPLICATION_CONTEXT('configuration controlled 3d designs of mechanical parts and assemblies')".into());
    d.add(format!("APPLICATION_PROTOCOL_DEFINITION('international standard','config_control_design',1994,#{app})"));
    let length = d.add("(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.))".into());
    let angle = d.add("(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.))".into());
    let solid_angle = d.add("(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT())".into());
    let uncertainty=d.add(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#{length},'distance_accuracy_value','')"));
    let context=d.add(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty})) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle},#{solid_angle})) REPRESENTATION_CONTEXT('',''))"));
    let product_context = d.add(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"));
    let definition_context = d.add(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
    ));
    for (p, m) in meshes(parts) {
        if !closed(m) {
            return Err(SplendorError::invalid_argument(format!(
                "Faceted STEP requires a closed, consistently oriented positive-volume mesh: {}",
                p.entity_id
            )));
        }
        let scale = scene.units.length.to_mm_factor();
        let mut points = Vec::new();
        for v in &m.positions {
            points.push(d.add(format!(
                "CARTESIAN_POINT('',({},{},{}))",
                real(v[0] * scale),
                real(v[1] * scale),
                real(v[2] * scale)
            )));
        }
        let mut faces = Vec::new();
        for t in &m.indices {
            let ring = d.add(format!(
                "POLY_LOOP('',({}))",
                ids(&t.map(|v| points[v as usize]))
            ));
            let bound = d.add(format!("FACE_OUTER_BOUND('',#{ring},.T.)"));
            let a = glam::DVec3::from_array(m.positions[t[0] as usize]);
            let b = glam::DVec3::from_array(m.positions[t[1] as usize]);
            let c = glam::DVec3::from_array(m.positions[t[2] as usize]);
            let normal = (b - a).cross(c - a).normalize();
            let tangent = (b - a).normalize();
            let n = d.add(format!(
                "DIRECTION('',({},{},{}))",
                real(normal.x),
                real(normal.y),
                real(normal.z)
            ));
            let u = d.add(format!(
                "DIRECTION('',({},{},{}))",
                real(tangent.x),
                real(tangent.y),
                real(tangent.z)
            ));
            let axis = d.add(format!(
                "AXIS2_PLACEMENT_3D('',#{},#{n},#{u})",
                points[t[0] as usize]
            ));
            let plane = d.add(format!("PLANE('',#{axis})"));
            faces.push(d.add(format!("FACE_SURFACE('',(#{bound}),#{plane},.T.)")));
        }
        let shell = d.add(format!("CLOSED_SHELL('',({}))", ids(&faces)));
        let brep = d.add(format!(
            "FACETED_BREP('{}',#{shell})",
            step_string(&p.entity_id)
        ));
        let product = d.add(format!(
            "PRODUCT('{}','{}','',(#{product_context}))",
            step_string(&p.entity_id),
            step_string(&p.name)
        ));
        let formation = d.add(format!("PRODUCT_DEFINITION_FORMATION('','',#{product})"));
        let definition = d.add(format!(
            "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
        ));
        let shape = d.add(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        let representation = d.add(format!(
            "FACETED_BREP_SHAPE_REPRESENTATION('',(#{brep}),#{context})"
        ));
        d.add(format!(
            "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
        ));
    }
    let header=format!("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Splendor faceted mesh exchange'),'2;1');\nFILE_NAME('model.step','{}',(''),(''),'Splendor','Splendor','');\nFILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));\nENDSEC;\nDATA;\n",chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S"));
    Ok((format!("{header}{}ENDSEC;\nEND-ISO-10303-21;\n",d.text).into_bytes(),vec!["faceted_closed_shells".into(),"product_ids_and_names".into(),"millimeter_units".into()],vec!["STEP AP203 FACETED_BREP subset, not analytic/NURBS CAD. Triangle faces only; requires closed oriented positive-volume meshes. Flattened products, no material/assembly/feature history. Self-intersection and shell nesting are not certified.".into()]))
}
// IGES 5.3 fixed-width records: Type 106 form 12 is a 3D piecewise-linear curve.
fn iges(scene: &SceneDocument, parts: &[ExportablePart]) -> Result<Output, SplendorError> {
    fn record(data: &str, section: char, number: usize) -> String {
        format!("{data:<72}{section}{number:>7}\n")
    }
    let mut s = record(
        "Splendor IGES triangle outlines (not surfaces or solids)",
        'S',
        1,
    );
    let timestamp = chrono::Utc::now().format("%Y%m%d.%H%M%S").to_string();
    let global=format!("1H,,1H;,8HSplendor,10Hmodel.iges,8HSplendor,8HSplendor,32,38,6,308,15,8HSplendor,1.0,2,2HMM,1,1.0,15H{timestamp},1.0E-6,1.0E20,0H,0H,11,0,15H{timestamp};");
    let chunks: Vec<_> = global.as_bytes().chunks(72).collect();
    for (i, c) in chunks.iter().enumerate() {
        s.push_str(&record(std::str::from_utf8(c).unwrap(), 'G', i + 1));
    }
    let mut directory = String::new();
    let mut parameters = String::new();
    let mut entity = 0;
    let mut pn = 1;
    for (_, m) in meshes(parts) {
        for t in &m.indices {
            let dn = entity * 2 + 1;
            entity += 1;
            let scale = scene.units.length.to_mm_factor();
            let mut data = "106,2,4".to_owned();
            for idx in [t[0], t[1], t[2], t[0]] {
                for v in m.positions[idx as usize] {
                    let _ = write!(data, ",{}", real(v * scale));
                }
            }
            data.push(';');
            let blocks: Vec<_> = data.as_bytes().chunks(64).collect();
            let first = format!(
                "{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}00000000",
                106, pn, 0, 0, 0, 0, 0, 0
            );
            let second = format!(
                "{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:<8}{:>8}",
                106,
                0,
                0,
                blocks.len(),
                12,
                0,
                0,
                "TRIANGLE",
                entity
            );
            directory.push_str(&record(&first, 'D', dn));
            directory.push_str(&record(&second, 'D', dn + 1));
            for b in blocks {
                let _ = writeln!(
                    parameters,
                    "{:<64}{:>8}P{:>7}",
                    std::str::from_utf8(b).unwrap(),
                    dn,
                    pn
                );
                pn += 1;
            }
        }
    }
    s.push_str(&directory);
    s.push_str(&parameters);
    s.push_str(&record(
        &format!(
            "S{:>7}G{:>7}D{:>7}P{:>7}",
            1,
            chunks.len(),
            entity * 2,
            pn - 1
        ),
        'T',
        1,
    ));
    Ok((s.into_bytes(),vec!["millimeter_world_coordinates".into(),"closed_triangle_polylines".into()],vec!["IGES 5.3 Type 106 form 12 triangle outlines ONLY: wireframe curves, not filled faces, surfaces, or CAD solids. Part identity/hierarchy, materials, and history are lost. Use STEP/3MF for solid/mesh exchange.".into()]))
}
fn three_mf(scene: &SceneDocument, parts: &[ExportablePart]) -> Result<Output, SplendorError> {
    let mut model="<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\"><resources>".to_owned();
    let mut count = 0;
    let scale = scene.units.length.to_mm_factor();
    for (p, m) in meshes(parts) {
        if !closed(m) {
            return Err(SplendorError::invalid_argument(format!("3MF model objects require closed, consistently oriented positive-volume meshes: {}",p.entity_id)));
        }
        count += 1;
        let _ = write!(
            model,
            "<object id=\"{count}\" type=\"model\" name=\"{}\" partnumber=\"{}\"><mesh><vertices>",
            xml(&p.name),
            xml(&p.entity_id)
        );
        for p in &m.positions {
            let _ = write!(
                model,
                "<vertex x=\"{}\" y=\"{}\" z=\"{}\"/>",
                real(p[0] * scale),
                real(p[1] * scale),
                real(p[2] * scale)
            );
        }
        model.push_str("</vertices><triangles>");
        for t in &m.indices {
            let _ = write!(
                model,
                "<triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>",
                t[0], t[1], t[2]
            );
        }
        model.push_str("</triangles></mesh></object>");
    }
    model.push_str("</resources><build>");
    for id in 1..=count {
        let _ = write!(model, "<item objectid=\"{id}\"/>");
    }
    model.push_str("</build></model>");
    let content="<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Override PartName=\"/3D/3dmodel.model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>";
    let rels="<?xml version=\"1.0\" encoding=\"UTF-8\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>";
    let archive = zip_store(&[
        ("[Content_Types].xml", content.as_bytes()),
        ("_rels/.rels", rels.as_bytes()),
        ("3D/3dmodel.model", model.as_bytes()),
    ])?;
    Ok((archive,vec!["millimeter_units".into(),"named_mesh_objects".into(),"build_items".into()],vec!["3MF Core mesh subset in an uncompressed OPC ZIP. No materials/textures, assembly hierarchy, manufacturing extensions, or CAD history. Closed mesh checks do not prove printability.".into()]))
}
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320u32.wrapping_mul(crc & 1));
        }
    }
    !crc
}
fn u16le(out: &mut Vec<u8>, n: u16) {
    out.extend(n.to_le_bytes());
}
fn u32le(out: &mut Vec<u8>, n: u32) {
    out.extend(n.to_le_bytes());
}
fn zip_store(files: &[(&str, &[u8])]) -> Result<Vec<u8>, SplendorError> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in files {
        let offset = u32::try_from(out.len())
            .map_err(|_| SplendorError::invalid_argument("ZIP32 size exceeded"))?;
        let size = u32::try_from(data.len())
            .map_err(|_| SplendorError::invalid_argument("ZIP32 entry too large"))?;
        let crc = crc32(data);
        u32le(&mut out, 0x04034b50);
        for n in [20, 0, 0, 0, 33] {
            u16le(&mut out, n);
        }
        for n in [crc, size, size] {
            u32le(&mut out, n);
        }
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend(name.as_bytes());
        out.extend(data);
        u32le(&mut central, 0x02014b50);
        for n in [20, 20, 0, 0, 0, 33] {
            u16le(&mut central, n);
        }
        for n in [crc, size, size] {
            u32le(&mut central, n);
        }
        for n in [name.len() as u16, 0, 0, 0, 0] {
            u16le(&mut central, n);
        }
        u32le(&mut central, 0);
        u32le(&mut central, offset);
        central.extend(name.as_bytes());
    }
    let offset = u32::try_from(out.len())
        .map_err(|_| SplendorError::invalid_argument("ZIP32 size exceeded"))?;
    out.extend(&central);
    u32le(&mut out, 0x06054b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, files.len() as u16);
    u16le(&mut out, files.len() as u16);
    u32le(&mut out, central.len() as u32);
    u32le(&mut out, offset);
    u16le(&mut out, 0);
    Ok(out)
}

/// Subset-level structural checks, not a full CAD/DCC standards validator.
pub fn verify(format: ExportFormat, bytes: &[u8]) -> Result<(usize, usize), String> {
    if format == ExportFormat::ThreeMf {
        return verify_zip(bytes);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "Exchange file is not UTF-8")?;
    match format {
        ExportFormat::Step => {
            if !text.starts_with("ISO-10303-21;\nHEADER;")
                || !text.ends_with("END-ISO-10303-21;\n")
                || !text.contains("FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));")
                || !text.contains("GLOBAL_UNIT_ASSIGNED_CONTEXT")
            {
                return Err("STEP header, schema, units or footer missing".into());
            }
            let mut entities = BTreeMap::new();
            for line in text.lines().filter(|l| l.starts_with('#')) {
                let (id, entity) = line[1..]
                    .split_once('=')
                    .ok_or("Invalid STEP entity record")?;
                let id = id.parse::<usize>().map_err(|_| "Invalid STEP entity ID")?;
                if !entity.ends_with(';') || entities.insert(id, entity).is_some() {
                    return Err("Duplicate or unterminated STEP entity".into());
                }
            }
            // Ignore quoted strings when collecting entity references.
            for entity in entities.values() {
                let mut chars = entity.chars().peekable();
                let mut quoted = false;
                while let Some(c) = chars.next() {
                    if c == '\'' {
                        if quoted && chars.peek() == Some(&'\'') {
                            chars.next();
                        } else {
                            quoted = !quoted;
                        }
                    }
                    if !quoted && c == '#' {
                        let mut id = String::new();
                        while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                            id.push(chars.next().unwrap());
                        }
                        if !entities.contains_key(
                            &id.parse::<usize>().map_err(|_| "Invalid STEP reference")?,
                        ) {
                            return Err("Dangling STEP entity reference".into());
                        }
                    }
                }
                if quoted {
                    return Err("Unterminated STEP string".into());
                }
            }
            let solids = entities
                .values()
                .filter(|v| v.starts_with("FACETED_BREP("))
                .count();
            let faces = entities
                .values()
                .filter(|v| v.starts_with("FACE_SURFACE("))
                .count();
            if solids == 0 || faces == 0 {
                return Err("STEP has no faceted solids".into());
            }
            Ok((solids, faces))
        }
        ExportFormat::Iges => {
            let mut counts = BTreeMap::<u8, usize>::new();
            let mut order = 0;
            for line in text.lines() {
                if line.len() != 80 || !line.is_ascii() {
                    return Err("IGES records must be 80 ASCII columns".into());
                }
                let section = line.as_bytes()[72];
                let rank = match section {
                    b'S' => 1,
                    b'G' => 2,
                    b'D' => 3,
                    b'P' => 4,
                    b'T' => 5,
                    _ => return Err("Unknown IGES section".into()),
                };
                if rank < order {
                    return Err("IGES sections out of order".into());
                }
                order = rank;
                let n = counts.entry(section).or_default();
                *n += 1;
                if line[73..80].trim().parse::<usize>().ok() != Some(*n) {
                    return Err("IGES sequence mismatch".into());
                }
            }
            let dn = *counts.get(&b'D').unwrap_or(&0);
            let pn = *counts.get(&b'P').unwrap_or(&0);
            if dn == 0 || !dn.is_multiple_of(2) || pn == 0 || counts.get(&b'T') != Some(&1) {
                return Err("IGES directory/parameter/termination missing".into());
            }
            let term = text.lines().last().unwrap();
            for (i, key) in b"SGDP".iter().enumerate() {
                if term[i * 8 + 1..i * 8 + 8].trim().parse::<usize>().ok()
                    != counts.get(key).copied()
                {
                    return Err("IGES termination counts mismatch".into());
                }
            }
            // Each directory pair must reference an existing run of parameter records.
            let directory: Vec<_> = text.lines().filter(|l| l.as_bytes()[72] == b'D').collect();
            let parameters: Vec<_> = text.lines().filter(|l| l.as_bytes()[72] == b'P').collect();
            for (i, pair) in directory.chunks(2).enumerate() {
                let start = pair[0][8..16]
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| "Bad IGES pointer")?;
                let count = pair[1][24..32]
                    .trim()
                    .parse::<usize>()
                    .map_err(|_| "Bad IGES parameter count")?;
                if start == 0
                    || count == 0
                    || start.checked_add(count - 1).is_none_or(|end| end > pn)
                {
                    return Err("IGES parameter pointer out of bounds".into());
                }
                let mut data = String::new();
                for line in &parameters[start - 1..start - 1 + count] {
                    if line[64..72].trim().parse::<usize>().ok() != Some(i * 2 + 1) {
                        return Err("IGES parameter owner mismatch".into());
                    }
                    data.push_str(line[..64].trim_end());
                }
                if !data.starts_with("106,2,4,")
                    || !data.ends_with(';')
                    || data.trim_end_matches(';').split(',').count() != 15
                {
                    return Err("Invalid IGES triangle polyline".into());
                }
            }
            // Wireframe has no filled triangles; don't report it as a solid/mesh.
            Ok((dn / 2, 0))
        }
        ExportFormat::Usd => {
            if !text.starts_with("#usda 1.0\n")
                || !text.contains("metersPerUnit = ")
                || !text.contains("upAxis = \"Z\"")
            {
                return Err("USDA header or units missing".into());
            }
            let nodes = text.matches("def Mesh ").count();
            let mut triangles = 0;
            for line in text
                .lines()
                .filter(|l| l.trim_start().starts_with("int[] faceVertexCounts"))
            {
                let data = array_data(line)?;
                let values = parse_numbers(data)?;
                if values.iter().any(|v| *v != 3.) {
                    return Err("USDA nontriangle face in subset".into());
                }
                triangles += values.len();
            }
            if nodes == 0 || triangles == 0 || !text.ends_with("}\n") {
                return Err("USDA has no complete triangle meshes".into());
            }
            Ok((nodes, triangles))
        }
        ExportFormat::Fbx => {
            if !text.starts_with("; FBX 7.4.0 project file\n")
                || !text.contains("FBXVersion: 7400")
                || !text.contains("Connections:  {")
            {
                return Err("FBX header or connections missing".into());
            }
            let nodes = text
                .lines()
                .filter(|l| l.trim_start().starts_with("Geometry:"))
                .count();
            let mut triangles = 0;
            let lines: Vec<_> = text.lines().collect();
            for (i, line) in lines
                .iter()
                .enumerate()
                .filter(|(_, l)| l.trim_start().starts_with("PolygonVertexIndex:"))
            {
                let count = line
                    .split('*')
                    .nth(1)
                    .and_then(|v| v.split_whitespace().next())
                    .and_then(|v| v.parse::<usize>().ok())
                    .ok_or("Invalid FBX array length")?;
                let values = parse_numbers(
                    lines
                        .get(i + 1)
                        .and_then(|l| l.trim().strip_prefix("a: "))
                        .ok_or("Missing FBX indices")?,
                )?;
                if count != values.len()
                    || count % 3 != 0
                    || values
                        .chunks(3)
                        .any(|t| t[0] < 0. || t[1] < 0. || t[2] >= 0.)
                {
                    return Err("Invalid FBX triangle indices".into());
                }
                triangles += count / 3;
            }
            if nodes == 0 || triangles == 0 || !text.ends_with("}\n") {
                return Err("FBX has no complete meshes".into());
            }
            Ok((nodes, triangles))
        }
        _ => Err("Not an exchange format".into()),
    }
}
fn array_data(line: &str) -> Result<&str, String> {
    line.rsplit_once('[')
        .and_then(|(_, s)| s.split_once(']').map(|(a, _)| a))
        .ok_or("Missing array brackets".into())
}
fn parse_numbers(data: &str) -> Result<Vec<f64>, String> {
    data.split(',')
        .map(|v| {
            v.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .ok_or("Nonfinite or invalid number".into())
        })
        .collect()
}
fn read16(bytes: &[u8], offset: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(
        bytes
            .get(offset..offset + 2)
            .ok_or("Truncated ZIP")?
            .try_into()
            .unwrap(),
    ))
}
fn read32(bytes: &[u8], offset: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        bytes
            .get(offset..offset + 4)
            .ok_or("Truncated ZIP")?
            .try_into()
            .unwrap(),
    ))
}
fn verify_zip(bytes: &[u8]) -> Result<(usize, usize), String> {
    let mut offset = 0;
    let mut entries = BTreeMap::new();
    let mut offsets = BTreeMap::new();
    while read32(bytes, offset)? == 0x04034b50 {
        if read16(bytes, offset + 6)? != 0 || read16(bytes, offset + 8)? != 0 {
            return Err("3MF verifier supports stored ZIP entries without flags only".into());
        }
        let crc = read32(bytes, offset + 14)?;
        let size = read32(bytes, offset + 18)? as usize;
        if read32(bytes, offset + 22)? as usize != size {
            return Err("ZIP size mismatch".into());
        }
        let name_len = read16(bytes, offset + 26)? as usize;
        let extra = read16(bytes, offset + 28)? as usize;
        let start = offset + 30;
        let end = start + name_len;
        let name = std::str::from_utf8(bytes.get(start..end).ok_or("Truncated ZIP filename")?)
            .map_err(|_| "Invalid ZIP filename")?;
        let data_start = end + extra;
        let data = bytes
            .get(data_start..data_start + size)
            .ok_or("Truncated ZIP data")?;
        if crc32(data) != crc || entries.insert(name, data).is_some() {
            return Err("ZIP CRC mismatch or duplicate entry".into());
        }
        offsets.insert(name, offset);
        offset = data_start + size;
    }
    let central_start = offset;
    let mut count = 0;
    while read32(bytes, offset)? == 0x02014b50 {
        let name_len = read16(bytes, offset + 28)? as usize;
        let extra = read16(bytes, offset + 30)? as usize;
        let comment = read16(bytes, offset + 32)? as usize;
        let name = std::str::from_utf8(
            bytes
                .get(offset + 46..offset + 46 + name_len)
                .ok_or("Truncated central directory")?,
        )
        .map_err(|_| "Bad central name")?;
        let local = read32(bytes, offset + 42)? as usize;
        if offsets.remove(name) != Some(local) {
            return Err("ZIP central directory reference mismatch".into());
        }
        if read32(bytes, offset + 16)? != crc32(entries[name])
            || read32(bytes, offset + 24)? as usize != entries[name].len()
        {
            return Err("ZIP central size or CRC mismatch".into());
        }
        offset += 46 + name_len + extra + comment;
        count += 1;
    }
    if read32(bytes, offset)? != 0x06054b50
        || offset + 22 != bytes.len()
        || !offsets.is_empty()
        || read16(bytes, offset + 10)? as usize != count
        || read32(bytes, offset + 12)? as usize != offset - central_start
        || read32(bytes, offset + 16)? as usize != central_start
    {
        return Err("Invalid ZIP end directory".into());
    }
    if !entries.contains_key("[Content_Types].xml") || !entries.contains_key("_rels/.rels") {
        return Err("Missing 3MF OPC relationships/content types".into());
    }
    let model = std::str::from_utf8(entries.get("3D/3dmodel.model").ok_or("Missing 3MF model")?)
        .map_err(|_| "Invalid model UTF-8")?;
    if !model.contains("unit=\"millimeter\"")
        || !model.ends_with("</build></model>")
        || !model.contains("http://schemas.microsoft.com/3dmanufacturing/core/2015/02")
    {
        return Err("Invalid 3MF model root".into());
    }
    let nodes = model.matches("<object ").count();
    let triangles = model.matches("<triangle ").count();
    if nodes == 0 || triangles == 0 || model.matches("<item ").count() != nodes {
        return Err("3MF object/build/triangle counts invalid".into());
    }
    Ok((nodes, triangles))
}
