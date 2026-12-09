#[allow(dead_code)]
#[path = "../examples/car.rs"]
mod recipe;
#[test]
fn car_has_named_parts_valid_geometry_and_all_exports() {
    let dir = tempfile::tempdir().unwrap();
    let engine = splendor_operations::Engine::open(dir.path()).unwrap();
    let report = recipe::build(&engine);
    assert_eq!(report["exports"].as_array().unwrap().len(), 8);
    assert_eq!(report["qa"]["summary"]["fail"], 0);
    let scene = engine.scene("demo_car", "main").unwrap();
    assert_eq!(scene.entities.len(), 25);
    for id in [
        "lower_body",
        "glass_cabin",
        "front_left_tire",
        "rear_right_tire",
    ] {
        let response = engine.invoke(
            "geometry.inspect",
            serde_json::json!({"scene_id":"demo_car","entity_id":id}),
        );
        assert!(response.error.is_none());
    }
    let bounds = scene.overall_bounds().unwrap().dimensions();
    assert!(bounds[0] > 4000. && bounds[0] < 4500.);
    assert!(bounds[1] > 1800. && bounds[1] < 2200.);
    assert!(bounds[2] > 1400. && bounds[2] < 1700.);
}
