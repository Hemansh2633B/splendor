use splendor_core::{sha256_hex, LengthUnit};
use splendor_export::{serialize_export, verify_exported_bytes, ExportFormat, ExportablePart};
use splendor_kernel::{GeometryKernel, PrimitiveSpec};
use splendor_kernel_mesh::ManifoldMeshKernel;
use splendor_scene::SceneDocument;
fn fixture() -> (SceneDocument, Vec<ExportablePart>) {
    let k = ManifoldMeshKernel::new();
    let g = k
        .create_primitive(PrimitiveSpec::Cube { size: 10. })
        .unwrap();
    let m = k.tessellate(&g, Default::default()).unwrap();
    let scene = SceneDocument::new_empty(
        "scene_exchange",
        "Exchange",
        Default::default(),
        Default::default(),
    );
    let p = ExportablePart {
        entity_id: "part_cube".into(),
        name: "Cube ' \" < & 測試".into(),
        parent_id: None,
        tags: vec![],
        local_mesh: Some(m.clone()),
        world_mesh: Some(m),
        source_representation: None,
        material_id: None,
    };
    (scene, vec![p])
}
#[test]
fn all_exchange_formats_write_real_payloads_and_verify() {
    let (scene, parts) = fixture();
    for f in [
        ExportFormat::Step,
        ExportFormat::Iges,
        ExportFormat::Fbx,
        ExportFormat::Usd,
        ExportFormat::ThreeMf,
    ] {
        let (bytes, preserved, limitations) = serialize_export(&scene, &parts, f).unwrap();
        if f == ExportFormat::Step {
            let text = std::str::from_utf8(&bytes).unwrap();
            assert_eq!(text.matches("FACE_SURFACE(").count(), 12);
            assert_eq!(text.matches("PLANE(").count(), 12);
            assert!(
                !text.contains("=FACE("),
                "boundary-only faces lose geometry in OCCT"
            );
        }
        assert!(!preserved.is_empty());
        assert!(!limitations.is_empty());
        let report = verify_exported_bytes("test", f, &bytes, &sha256_hex(&bytes));
        assert!(report.valid, "{f:?}: {:?}", report.diagnostics);
        assert_eq!(
            report.parsed_node_or_solid_count,
            if f == ExportFormat::Iges { 12 } else { 1 }
        );
        assert_eq!(
            report.parsed_triangle_count,
            if f == ExportFormat::Iges { 0 } else { 12 }
        );
        assert!(!verify_exported_bytes("bad_hash", f, &bytes, "incorrect").valid);
        let truncated = &bytes[..bytes.len() / 2];
        assert!(
            !verify_exported_bytes("truncated", f, truncated, &sha256_hex(truncated)).valid,
            "{f:?}"
        );
    }
}
#[test]
fn units_are_explicit_and_mesh_input_is_validated() {
    let (mut scene, mut parts) = fixture();
    scene.units.length = LengthUnit::In;
    let (step, _, _) = serialize_export(&scene, &parts, ExportFormat::Step).unwrap();
    assert!(String::from_utf8(step)
        .unwrap()
        .contains("1.270000000000000E2"));
    let (usd, _, _) = serialize_export(&scene, &parts, ExportFormat::Usd).unwrap();
    assert!(String::from_utf8(usd)
        .unwrap()
        .contains("metersPerUnit = 0.0254"));
    parts[0].world_mesh.as_mut().unwrap().indices[0][0] = u32::MAX;
    for f in [
        ExportFormat::Step,
        ExportFormat::Iges,
        ExportFormat::Fbx,
        ExportFormat::Usd,
        ExportFormat::ThreeMf,
    ] {
        assert!(serialize_export(&scene, &parts, f).is_err());
    }
}
#[test]
fn solid_formats_reject_open_or_reversed_meshes() {
    let (scene, mut parts) = fixture();
    for t in &mut parts[0].world_mesh.as_mut().unwrap().indices {
        t.swap(0, 1);
    }
    for f in [ExportFormat::Step, ExportFormat::ThreeMf] {
        assert!(serialize_export(&scene, &parts, f).is_err());
    }
    parts[0].world_mesh.as_mut().unwrap().indices.pop();
    for f in [ExportFormat::Step, ExportFormat::ThreeMf] {
        assert!(serialize_export(&scene, &parts, f).is_err());
    }
}
#[test]
fn archive_crc_and_step_references_are_checked() {
    let (scene, parts) = fixture();
    let (mut archive, _, _) = serialize_export(&scene, &parts, ExportFormat::ThreeMf).unwrap();
    let index = archive.windows(6).position(|w| w == b"<model").unwrap();
    archive[index + 1] = b'x';
    assert!(
        !verify_exported_bytes(
            "crc",
            ExportFormat::ThreeMf,
            &archive,
            &sha256_hex(&archive)
        )
        .valid
    );
    let (step, _, _) = serialize_export(&scene, &parts, ExportFormat::Step).unwrap();
    let step = String::from_utf8(step)
        .unwrap()
        .replacen("#1=", "#999999=", 1)
        .into_bytes();
    assert!(
        !verify_exported_bytes("reference", ExportFormat::Step, &step, &sha256_hex(&step)).valid
    );
}

#[test]
fn unsupported_profiles_and_invalid_xml_names_are_rejected() {
    assert!(ExportFormat::parse_str("usdz").is_err());
    assert!(ExportFormat::parse_str("usdc").is_err());
    assert_eq!(ExportFormat::parse_str("usd").unwrap().extension(), "usda");
    let (scene, mut parts) = fixture();
    parts[0].name.push('\0');
    assert!(serialize_export(&scene, &parts, ExportFormat::ThreeMf).is_err());
    assert!(serialize_export(&scene, &[], ExportFormat::Step).is_err());
}
