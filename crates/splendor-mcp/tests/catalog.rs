//! MCP discovery must advertise exactly the tools the dispatcher implements, with closed,
//! self-contained schemas.
use serde_json::Value;
use std::collections::BTreeSet;

fn references(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(r)) = map.get("$ref") {
                found.push(r.clone());
            }
            map.values().for_each(|v| references(v, found));
        }
        Value::Array(items) => items.iter().for_each(|v| references(v, found)),
        _ => {}
    }
}

#[test]
fn discovery_matches_the_dispatcher_catalog() {
    let advertised: BTreeSet<_> = splendor_mcp::TOOLS.iter().copied().collect();
    let implemented: BTreeSet<_> = splendor_operations::TOOL_NAMES.iter().copied().collect();
    assert_eq!(advertised, implemented);
    for name in &implemented {
        let schema = splendor_operations::tool_schema(name);
        assert_eq!(schema["type"], "object", "{name}");
        assert_eq!(schema["additionalProperties"], false, "{name}");
        for field in schema["required"].as_array().unwrap() {
            let field = field.as_str().unwrap();
            assert!(schema["properties"].get(field).is_some(), "{name}: {field}");
        }
        let mut found = Vec::new();
        references(&schema, &mut found);
        for reference in found {
            let pointer = reference.strip_prefix('#').expect("local reference");
            assert!(schema.pointer(pointer).is_some(), "{name}: {reference}");
        }
    }
}
