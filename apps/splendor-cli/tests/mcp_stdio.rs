#[allow(dead_code)]
#[path = "../../../crates/splendor-operations/examples/enclosure.rs"]
mod recipe;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
#[test]
fn mcp_stdio_handshake_catalog_and_version_pinned_annotation() {
    let dir = tempfile::tempdir().unwrap();
    let engine = splendor_operations::Engine::open(dir.path()).unwrap();
    let manifest = recipe::build(&engine);
    let asset = manifest["asset_id"].as_str().unwrap();
    let version = manifest["scene_version"].as_str().unwrap();
    let annotation = json!({"annotation_id":"ann_mcp_target","asset_id":asset,"scene_version":version,"created_at":"2026-12-09T00:00:00Z","position":{"value":[0,0,33],"unit":"mm","frame":"world"},"entity_id":"removable_lid","text":"Increase lid clearance","status":"open"});
    assert!(engine
        .invoke("viewer.annotation.create", json!({"annotation":annotation}))
        .error
        .is_none());
    drop(engine);
    // Launch exactly what a client receives, from a different working directory.
    let generated = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
        .args(["mcp-config", "claude", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(generated.status.success());
    let config: Value = serde_json::from_slice(&generated.stdout).unwrap();
    let server = &config["mcpServers"]["splendor"];
    let cwd = tempfile::tempdir().unwrap();
    let mut child = Command::new(server["command"].as_str().unwrap())
        .args(
            server["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap()),
        )
        .env(
            "SPLENDOR_DATA_DIR",
            server["env"]["SPLENDOR_DATA_DIR"].as_str().unwrap(),
        )
        .current_dir(cwd.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let mut send = |v: Value| {
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    };
    let recv = || -> Value {
        let line = rx
            .recv_timeout(Duration::from_secs(15))
            .expect("MCP response timeout");
        serde_json::from_str(&line).expect("stdout must contain JSON-RPC only")
    };
    send(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"splendor-test","version":"1"}}}),
    );
    let init = recv();
    assert!(init["result"]["capabilities"]["tools"].is_object());
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}));
    let list = recv();
    assert!(list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["name"] == "viewer.annotation.list"));
    send(
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"viewer.annotation.list","arguments":{"asset_id":asset}}}),
    );
    let result = recv();
    let envelope: Value =
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(envelope["data"][0]["entity_id"], "removable_lid");
    assert_eq!(envelope["data"][0]["scene_version"], version);
    for name in [
        "geometry.brep.primitive.create",
        "geometry.brep.boolean",
        "geometry.brep.validate",
        "geometry.brep.feature.rebuild",
        "geometry.brep.topology.query",
        "geometry.brep.topology.resolve",
        "geometry.brep.topology.lineage",
    ] {
        assert!(list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == name));
    }
    let unpack = |v: Value| -> Value {
        serde_json::from_str(v["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    send(
        json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"scene.create","arguments":{"id":"mcp_brep"}}}),
    );
    let created = unpack(recv());
    assert!(created["error"].is_null());
    send(
        json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"geometry.brep.primitive.create","arguments":{"scene_id":"mcp_brep","expected_scene_version":created["resulting_scene_version"],"entity_id":"box","spec":{"primitive":"box","size":[100,70,30]}}}}),
    );
    let solid = unpack(recv());
    assert!(solid["error"].is_null(), "{solid}");
    send(
        json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"geometry.brep.inspect","arguments":{"scene_id":"mcp_brep","entity_id":"box"}}}),
    );
    let inspected = unpack(recv());
    assert_eq!(inspected["data"]["inspection"]["analytic_face_count"], 6);
    assert_eq!(
        inspected["data"]["validation"]["structural_closed_manifold"],
        "PASS"
    );
    send(
        json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"geometry.brep.topology.query","arguments":{"scene_id":"mcp_brep","entity_id":"box","selector":{"schema_version":1,"kind":"face","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01,"geometry_type":"plane","normal":{"direction":[0,0,1],"angular_tolerance_rad":0.001},"require_unique":true}}}}),
    );
    let selected = unpack(recv());
    assert!(selected["error"].is_null(), "{selected}");
    let reference = &selected["data"]["candidates"][0]["reference"];
    send(
        json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"geometry.brep.topology.resolve","arguments":{"scene_id":"mcp_brep","entity_id":"box","reference":reference}}}),
    );
    assert_eq!(unpack(recv())["data"]["outcome"], "valid");
    send(
        json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"geometry.brep.topology.lineage","arguments":{"scene_id":"mcp_brep","entity_id":"box","source_resource_id":reference["resource_id"]}}}),
    );
    let lineage = unpack(recv());
    assert!(lineage["error"].is_null(), "{lineage}");
    assert!(lineage["data"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["relation"] == "preserved"));
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn an_oversized_request_is_refused_and_the_session_continues() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
        .arg("mcp")
        .env("SPLENDOR_DATA_DIR", dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if tx.send(line.unwrap()).is_err() {
                break;
            }
        }
    });
    let mut send = |v: Value| writeln!(stdin, "{v}").unwrap();
    let recv = || -> Value {
        let line = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("MCP response timeout");
        serde_json::from_str(&line).unwrap()
    };
    let create = |id: u32, scene: String| json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":"scene.create","arguments":{"id":scene}}});
    send(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"splendor-test","version":"1"}}}),
    );
    recv();
    send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    // Far over the line limit: dropped unread, but the request is still answered.
    send(create(2, "x".repeat(8 << 20)));
    let refused = recv();
    assert_eq!(refused["id"], 2);
    assert_eq!(refused["error"]["code"], -32600);
    // Over the engine's request limit only: the structured Splendor error.
    send(create(3, "x".repeat(2 << 20)));
    let limited = recv();
    let envelope: Value =
        serde_json::from_str(limited["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(envelope["error"]["code"], "RESOURCE_LIMIT_EXCEEDED");
    send(create(4, "after".into()));
    let created = recv();
    assert_eq!(created["result"]["isError"], false, "{created}");
    child.kill().unwrap();
    child.wait().unwrap();
}

#[test]
fn setup_is_side_effect_free_and_rejects_bad_arguments() {
    let dir = tempfile::tempdir().unwrap();
    for client in ["claude", "codex", "opencode", "hermes"] {
        let out = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
            .args(["mcp-config", client, "--data-dir", "data with spaces"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?}", out);
        assert!(String::from_utf8(out.stdout)
            .unwrap()
            .contains("data with spaces"));
    }
    for args in [
        vec!["mcp-config"],
        vec!["mcp-config", "nope"],
        vec!["mcp-config", "claude", "--data-dir"],
        vec!["mcp-config", "claude", "--oops"],
        vec!["mcp-config", "claude", "--data-dir", "x", "extra"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "setup must not open a DB or write configuration"
    );
}

#[test]
fn a_one_shot_cli_call_runs_its_submitted_job_to_completion() {
    let dir = tempfile::tempdir().unwrap();
    let call = |tool: &str, args: Value| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
            .args(["call", tool, &args.to_string()])
            .env("SPLENDOR_DATA_DIR", dir.path())
            .output()
            .unwrap();
        serde_json::from_slice(&output.stdout).unwrap()
    };
    assert_eq!(call("scene.create", json!({"id": "s"}))["status"], "ok");
    let job = call("qa.submit", json!({"scene_id": "s"}));
    assert_eq!(job["status"], "ok", "{job}");
    let finished = call("jobs.get", json!({"job_id": job["data"]["job_id"]}));
    assert_eq!(finished["data"]["state"], "SUCCEEDED", "{finished}");
}
