//! Concurrency benchmark over the public `Engine::invoke` API.
//!
//! Workloads (each in a fresh temporary data directory):
//! 1. `independent_writes`: N threads, one scene each, sequential primitive creation.
//! 2. `reads_during_qa`: `scene.inspect` latency while another thread runs `qa.run`
//!    on an overlapping assembly.
//! 3. `parallel_exports`: N threads exporting independent scenes to GLB.
//!
//! Every sphere has a distinct radius, so no two resources share a geometry blob.
//!
//! Run: `cargo run --release -p splendor-operations --example concurrency_bench --offline`
use serde_json::{json, Value};
use splendor_operations::Engine;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Instant,
};

fn ok(engine: &Engine, tool: &str, args: Value) -> Value {
    let response = engine.invoke(tool, args);
    assert!(
        response.error.is_none(),
        "{tool} failed: {:?}",
        response.error
    );
    serde_json::to_value(response).expect("response serializes")
}

fn scene(engine: &Engine, id: &str) -> String {
    ok(engine, "scene.create", json!({ "id": id }))["resulting_scene_version"]
        .as_str()
        .expect("version")
        .to_owned()
}

fn sphere(engine: &Engine, scene: &str, version: &str, n: usize, segments: u32, x: f64) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let radius = 10.0 + NEXT.fetch_add(1, Ordering::Relaxed) as f64 * 1e-4;
    let created = ok(
        engine,
        "geometry.primitive.create",
        json!({"scene_id": scene, "expected_scene_version": version, "entity_id": format!("s{n}"),
               "spec": {"primitive": "sphere", "radius": radius, "segments": segments}}),
    );
    let moved = ok(
        engine,
        "geometry.transform",
        json!({"scene_id": scene, "expected_scene_version": created["resulting_scene_version"],
               "entity_id": format!("s{n}"), "transform": {"translation": [x, 0.0, 0.0]}}),
    );
    moved["resulting_scene_version"]
        .as_str()
        .expect("version")
        .to_owned()
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[index.min(sorted.len() - 1)]
}

fn independent_writes(threads: usize, per_thread: usize) -> Value {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = Arc::new(Engine::open(dir.path()).expect("open"));
    let versions: Vec<_> = (0..threads)
        .map(|t| scene(&engine, &format!("w{t}")))
        .collect();
    let start = Instant::now();
    std::thread::scope(|s| {
        for (t, mut version) in versions.into_iter().enumerate() {
            let engine = &engine;
            s.spawn(move || {
                for n in 0..per_thread {
                    version = sphere(engine, &format!("w{t}"), &version, n, 64, n as f64 * 25.0);
                }
            });
        }
    });
    let secs = start.elapsed().as_secs_f64();
    let ops = threads * per_thread * 2;
    json!({"threads": threads, "mutations": ops, "seconds": secs, "mutations_per_s": ops as f64 / secs})
}

fn reads_during_qa() -> Value {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = Arc::new(Engine::open(dir.path()).expect("open"));
    let mut version = scene(&engine, "qa");
    // Overlapping neighbours force pairwise boolean checks.
    for n in 0..24 {
        version = sphere(&engine, "qa", &version, n, 64, n as f64 * 12.0);
    }
    let _ = version;
    scene(&engine, "other");
    let done = AtomicBool::new(false);
    let (qa_seconds, mut latencies) = std::thread::scope(|s| {
        let qa = s.spawn(|| {
            let start = Instant::now();
            ok(&engine, "qa.run", json!({"scene_id": "qa"}));
            done.store(true, Ordering::SeqCst);
            start.elapsed().as_secs_f64()
        });
        // Give the QA thread a head start so reads overlap it.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let mut latencies = vec![];
        while !done.load(Ordering::SeqCst) {
            let start = Instant::now();
            ok(&engine, "scene.inspect", json!({"scene_id": "other"}));
            latencies.push(start.elapsed().as_secs_f64() * 1e3);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (qa.join().expect("qa thread"), latencies)
    });
    latencies.sort_by(f64::total_cmp);
    json!({"qa_seconds": qa_seconds, "reads_completed_during_qa": latencies.len(),
           "read_ms_p50": percentile(&latencies, 0.5), "read_ms_max": percentile(&latencies, 1.0)})
}

fn parallel_exports(threads: usize, rounds: usize) -> Value {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = Arc::new(Engine::open(dir.path()).expect("open"));
    for t in 0..threads {
        let mut version = scene(&engine, &format!("e{t}"));
        for n in 0..8 {
            version = sphere(&engine, &format!("e{t}"), &version, n, 128, n as f64 * 25.0);
        }
    }
    let start = Instant::now();
    std::thread::scope(|s| {
        for t in 0..threads {
            let engine = &engine;
            s.spawn(move || {
                for _ in 0..rounds {
                    ok(
                        engine,
                        "export.create",
                        json!({"scene_id": format!("e{t}"), "format": "glb"}),
                    );
                }
            });
        }
    });
    let secs = start.elapsed().as_secs_f64();
    json!({"threads": threads, "exports": threads * rounds, "seconds": secs,
           "exports_per_s": (threads * rounds) as f64 / secs})
}

fn main() {
    let cpus = std::thread::available_parallelism().map_or(0, usize::from);
    let report = json!({
        "cpus": cpus,
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "independent_writes": independent_writes(4, 10),
        "reads_during_qa": reads_during_qa(),
        "parallel_exports": parallel_exports(4, 3),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).expect("serializes")
    );
}
