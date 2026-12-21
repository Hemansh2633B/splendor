//! Emit canonical additive schemas.
fn main() {
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "topology-reference-v1":schemars::schema_for!(splendor_kernel_brep::TopologyReference),
            "topology-lineage-v1":schemars::schema_for!(splendor_kernel_brep::TopologyLineage),
            "topology-selector-v1":schemars::schema_for!(splendor_kernel_brep::TopologySelector)
        }))
        .unwrap()
    );
}
