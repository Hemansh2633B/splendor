//! Stylized A80/Supra Mk4 study, not Toyota CAD or dimensional certification.
//! Fresh SPLENDOR_DATA_DIR required. All geometry uses the public dispatcher.
use serde_json::{json, Value};
use splendor_operations::Engine;
use splendor_scene::MaterialDef;
use std::time::Instant;
struct Builder<'a> {
    engine: &'a Engine,
    log: Vec<Value>,
}
impl Builder<'_> {
    fn call(&mut self, tool: &str, mut args: Value) -> Value {
        args["scene_id"] = json!("supra_mk4");
        if let Ok(s) = self.engine.scene("supra_mk4", "main") {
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
    fn part(
        &mut self,
        id: &str,
        spec: Value,
        p: [f64; 3],
        scale: [f64; 3],
        q: [f64; 4],
        color: [f64; 4],
    ) {
        self.call("geometry.primitive.create",json!({"entity_id":id,"name":id.replace('_'," "),"tags":["supra_mk4","stylized_mesh"],"spec":spec}));
        self.call(
            "geometry.transform",
            json!({"entity_id":id,"transform":{"translation":p,"rotation":q,"scale":scale}}),
        );
        let mut m = MaterialDef::default_neutral();
        m.id = format!("mat_{id}");
        m.name = id.replace('_', " ");
        m.base_color = color;
        m.metallic = if color[0] > 0.5 { 0.65 } else { 0.15 };
        m.roughness = 0.3;
        self.call("material.assign", json!({"entity_id":id,"material":m}));
    }
    fn ellipsoid(&mut self, id: &str, p: [f64; 3], s: [f64; 3], c: [f64; 4]) {
        self.part(
            id,
            json!({"primitive":"sphere","radius":1,"segments":24}),
            p,
            s,
            [0., 0., 0., 1.],
            c,
        );
    }
    fn block(&mut self, id: &str, p: [f64; 3], size: [f64; 3], c: [f64; 4]) {
        self.part(
            id,
            json!({"primitive":"box","size":size}),
            p,
            [1.; 3],
            [0., 0., 0., 1.],
            c,
        );
    }
}
pub fn build(engine: &Engine) -> Value {
    let mut b = Builder {
        engine,
        log: vec![],
    };
    b.call(
        "scene.create",
        json!({"id":"supra_mk4","name":"Supra Mk4 • A80-inspired headless study"}),
    );
    let paint = [0.92, 0.37, 0.025, 1.];
    let black = [0.022, 0.026, 0.033, 1.];
    let glass = [0.035, 0.085, 0.115, 1.];
    let silver = [0.63, 0.68, 0.73, 1.];
    let red = [0.65, 0.008, 0.018, 1.];
    let clear = [0.72, 0.84, 0.92, 1.];
    let s = std::f64::consts::FRAC_1_SQRT_2;
    b.block("body_shell", [0., 0., 570.], [3650., 1760., 440.], paint);
    for (id, x) in [("nose_form", 1760.), ("tail_form", -1760.)] {
        b.ellipsoid(id, [x, 0., 570.], [490., 880., 220.], paint);
        b.call(
            "geometry.boolean",
            json!({"lhs":"body_shell","rhs":id,"operation":"union"}),
        );
    }
    // Two real cross-body mesh cuts form both wheel openings; cutter entities are hidden by Boolean.
    for (id, x) in [("front_arch_tool", 1275.), ("rear_arch_tool", -1275.)] {
        b.part(
            id,
            json!({"primitive":"cylinder","radius":380,"height":2300,"segments":40}),
            [x, 0., 340.],
            [1.; 3],
            [s, 0., 0., s],
            black,
        );
        b.call(
            "geometry.boolean",
            json!({"lhs":"body_shell","rhs":id,"operation":"difference"}),
        );
    }
    b.ellipsoid(
        "long_rounded_hood",
        [1030., 0., 758.],
        [1040., 830., 130.],
        paint,
    );
    b.ellipsoid(
        "rear_haunch_deck",
        [-1550., 0., 750.],
        [650., 840., 135.],
        paint,
    );
    b.ellipsoid(
        "swept_glass_canopy",
        [-360., 0., 870.],
        [1150., 735., 390.],
        glass,
    );
    b.ellipsoid(
        "targa_roof_panel",
        [-470., 0., 1200.],
        [610., 604., 75.],
        paint,
    );
    for (side, sign) in [("left", 1.), ("right", -1.)] {
        b.block(
            &format!("{side}_side_skirt"),
            [0., sign * 875., 375.],
            [1750., 65., 95.],
            paint,
        );
        b.ellipsoid(
            &format!("{side}_mirror"),
            [380., sign * 930., 1030.],
            [145., 95., 65.],
            paint,
        );
        b.block(
            &format!("{side}_mirror_arm"),
            [380., sign * 865., 1000.],
            [80., 160., 35.],
            black,
        );
        b.block(
            &format!("{side}_b_pillar"),
            [-690., sign * 690., 1015.],
            [55., 45., 280.],
            paint,
        );
        b.ellipsoid(
            &format!("{side}_roof_rail"),
            [-450., sign * 620., 1155.],
            [650., 34., 70.],
            paint,
        );
        b.block(
            &format!("{side}_door_handle"),
            [-650., sign * 874., 820.],
            [135., 22., 30.],
            black,
        );
        b.ellipsoid(
            &format!("{side}_headlight_housing"),
            [2020., sign * 540., 785.],
            [150., 260., 80.],
            black,
        );
        for j in 0..3 {
            b.ellipsoid(
                &format!("{side}_projector_{j}"),
                [
                    2190. - j as f64 * 14.,
                    sign * (420. + j as f64 * 110.),
                    798.,
                ],
                [52., 46., 43.],
                clear,
            );
        }
        b.block(
            &format!("{side}_wing_upright"),
            [-1700., sign * 585., 955.],
            [110., 65., 350.],
            paint,
        );
        b.block(
            &format!("{side}_wing_endplate"),
            [-1720., sign * 810., 1150.],
            [300., 28., 125.],
            paint,
        );
        for (j, y) in [390., 650.].iter().enumerate() {
            b.part(
                &format!("{side}_tail_bezel_{j}"),
                json!({"primitive":"cylinder","radius":99,"height":30,"segments":32}),
                [-2186., sign * y, 700.],
                [1.; 3],
                [0., s, 0., s],
                black,
            );
            b.part(
                &format!("{side}_round_tail_light_{j}"),
                json!({"primitive":"cylinder","radius":79,"height":35,"segments":32}),
                [-2206., sign * y, 700.],
                [1.; 3],
                [0., s, 0., s],
                red,
            );
        }
    }
    b.block(
        "high_rear_wing",
        [-1720., 0., 1150.],
        [270., 1640., 58.],
        paint,
    );
    b.block(
        "rear_lamp_fascia",
        [-2145., 0., 680.],
        [55., 1600., 220.],
        paint,
    );
    b.block(
        "rear_number_plate",
        [-2190., 0., 600.],
        [20., 330., 115.],
        [0.85, 0.86, 0.82, 1.],
    );
    b.block(
        "front_central_intake",
        [2190., 0., 500.],
        [40., 900., 150.],
        black,
    );
    b.block(
        "front_splitter",
        [2090., 0., 372.],
        [270., 1530., 35.],
        black,
    );
    for (id, y) in [("left_brake_duct", 665.), ("right_brake_duct", -665.)] {
        b.ellipsoid(id, [2075., y, 500.], [75., 150., 75.], black);
    }
    b.part("single_exhaust_tip",json!({"primitive":"torus","major_radius":58,"minor_radius":12,"major_segments":24,"minor_segments":8}),[-2210.,-590.,395.],[1.;3],[0.,s,0.,s],silver);
    for (axle, x) in [("front", 1275.), ("rear", -1275.)] {
        for (side, sign) in [("left", 1.), ("right", -1.)] {
            let y = sign * 883.;
            let name = format!("{axle}_{side}");
            b.part(&format!("{name}_tire"),json!({"primitive":"torus","major_radius":257,"minor_radius":82,"major_segments":40,"minor_segments":16}),[x,y,340.],[1.;3],[s,0.,0.,s],black);
            b.part(
                &format!("{name}_brake_disc"),
                json!({"primitive":"cylinder","radius":215,"height":45,"segments":32}),
                [x, y + sign * 55., 340.],
                [1.; 3],
                [s, 0., 0., s],
                [0.16, 0.17, 0.19, 1.],
            );
            b.part(&format!("{name}_rim_lip"),json!({"primitive":"torus","major_radius":218,"minor_radius":18,"major_segments":32,"minor_segments":8}),[x,y+sign*77.,340.],[1.;3],[s,0.,0.,s],silver);
            for j in 0..5 {
                let a = j as f64 * std::f64::consts::TAU / 5.;
                b.part(
                    &format!("{name}_spoke_{j}"),
                    json!({"primitive":"box","size":[205,36,38]}),
                    [x + 105. * a.cos(), y + sign * 80., 340. - 105. * a.sin()],
                    [1.; 3],
                    [0., (a / 2.).sin(), 0., (a / 2.).cos()],
                    silver,
                );
            }
            b.part(
                &format!("{name}_hub"),
                json!({"primitive":"cylinder","radius":47,"height":38,"segments":24}),
                [x, y + sign * 86., 340.],
                [1.; 3],
                [s, 0., 0., s],
                silver,
            );
        }
    }
    b.call("scene.snapshot", json!({"label":"supra-mk4-complete"}));
    let inspect = b.call("geometry.inspect", json!({"entity_id":"body_shell"}));
    let bounds = b.call("scene.bounds", json!({}));
    let qa = b.call("qa.run", json!({}));
    let bundle = b.call("viewer.bundle.create", json!({}));
    let mut exports = vec![];
    for format in ["glb", "stl", "obj", "step", "iges", "3mf", "fbx", "usda"] {
        let artifact = b.call("export.create", json!({"format":format}));
        let verification = b.call("export.verify", json!({"export_id":artifact["export_id"]}));
        assert_eq!(verification["valid"], true);
        exports.push(json!({"artifact":artifact,"verification":verification}));
    }
    let doc = engine.scene("supra_mk4", "main").unwrap();
    let visible = doc.entities.values().filter(|e| e.visible).count();
    let triangle_count: usize = engine
        .parts(&doc)
        .unwrap()
        .iter()
        .filter_map(|p| p.world_mesh.as_ref())
        .map(|m| m.indices.len())
        .sum();
    json!({"scene":"supra_mk4","scene_version":doc.version_id,"visible_parts":visible,"triangle_count":triangle_count,"total_entities":doc.entities.len(),"body_inspection":inspect,"bounds":bounds,"qa":qa,"bundle":bundle,"exports":exports,"calls":b.log,"limitations":["Stylized A80-inspired primitive/CSG mesh assembly, not Toyota OEM CAD or an accurate body-surface reconstruction.","Approximate proportions only; decorative overlapping parts are not a single watertight manufacturing assembly.","Car STEP is faceted; IGES is triangle outlines, not analytic automotive surfaces. Native B-Rep exercise is a separate scene."]})
}
fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor-data/supra".into());
    let e = Engine::open(root).unwrap();
    println!("{}", serde_json::to_string_pretty(&build(&e)).unwrap());
}
