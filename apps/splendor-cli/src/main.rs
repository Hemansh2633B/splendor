mod mcp_config;
mod storage;
use std::sync::Arc;
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut args = std::env::args().skip(1);
    let command = args.next().unwrap_or_else(|| "help".into());
    if command == "mcp-config" {
        return mcp_config::run(args);
    }
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        println!("Splendor headless runtime\n  call TOOL JSON\n  mcp\n  mcp-config CLIENT [--data-dir PATH]\n  storage verify|gc|backup|restore\nSet SPLENDOR_DATA_DIR to choose local storage. See docs/MCP_SETUP.md.");
        return Ok(());
    }
    let root = std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor".into());
    if command == "storage" {
        if !storage::run(args, root.as_ref())? {
            std::process::exit(1);
        }
        return Ok(());
    }
    if !matches!(command.as_str(), "call" | "mcp") {
        return Err(format!("Unknown command: {command}. Run splendor-cli --help").into());
    }
    let engine = Arc::new(splendor_operations::Engine::open(root)?);
    match command.as_str() {
        "mcp" => splendor_mcp::serve_stdio(engine).await?,
        "call" => {
            let tool = args.next().ok_or("usage: splendor-cli call TOOL [JSON]")?;
            let input = args.next().unwrap_or_else(|| "{}".into());
            let result = engine.invoke(&tool, serde_json::from_str(&input)?);
            println!("{}", serde_json::to_string_pretty(&result)?);
            // Submitted jobs run in this process, so exiting now would abandon them.
            engine.jobs.wait_idle().await;
            if result.error.is_some() { std::process::exit(1); }
        }
        _ => eprintln!("Splendor headless runtime\n  call TOOL JSON\n  mcp\nSet SPLENDOR_DATA_DIR to choose the local storage directory."),
    }
    Ok(())
}
