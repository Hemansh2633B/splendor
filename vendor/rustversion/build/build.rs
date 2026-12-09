fn main() {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".to_string());
    let out = std::process::Command::new(rustc)
        .arg("--version")
        .output()
        .expect("failed to run rustc");
    let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let version = version.strip_prefix("rustc ").unwrap_or(&version);
    let parts: Vec<&str> = version.split('.').collect();
    let minor: u16 = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let patch: u16 = parts.get(2).and_then(|s| s.split('.').next().and_then(|s| s.parse().ok())).unwrap_or(0);
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let path = std::path::Path::new(&out_dir).join("version.expr");
    std::fs::write(
        &path,
        format!("Version {{ minor: {}, patch: {}, channel: crate::version::Channel::Stable }}", minor, patch),
    )
    .expect("write version.expr");
    println!("cargo:rerun-if-changed=build.rs");
}
