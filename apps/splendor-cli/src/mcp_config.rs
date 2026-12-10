use serde_json::json;
use std::path::Path;

pub const HELP: &str = "Usage: splendor-cli mcp-config <claude|codex|opencode|hermes> [--data-dir PATH]\nPrints a mergeable config snippet; never edits client settings.\nPaths are absolute. Install the binary in its permanent location first.\nSee docs/MCP_SETUP.md for client config locations and verification.";

pub fn render(client: &str, binary: &Path, data: &Path) -> Result<String, String> {
    let binary = binary.to_str().ok_or("Executable path must be UTF-8")?;
    let data = data.to_str().ok_or("Data path must be UTF-8")?;
    let server = json!({"command":binary,"args":["mcp"],"env":{"SPLENDOR_DATA_DIR":data}});
    let config = match client {
        "claude" => json!({"mcpServers":{"splendor":server}}),
        "hermes" => json!({"mcp_servers":{"splendor":server}}),
        "opencode" => {
            json!({"$schema":"https://opencode.ai/config.json","mcp":{"splendor":{"type":"local","command":[binary,"mcp"],"environment":{"SPLENDOR_DATA_DIR":data},"enabled":true}}})
        }
        "codex" => {
            // JSON strings are also TOML basic strings for ordinary platform paths.
            // Reject control characters whose JSON escapes TOML does not accept.
            if binary.chars().chain(data.chars()).any(char::is_control) {
                return Err("Codex config paths must not contain control characters".into());
            }
            return Ok(format!("[mcp_servers.splendor]\ncommand = {}\nargs = [\"mcp\"]\n\n[mcp_servers.splendor.env]\nSPLENDOR_DATA_DIR = {}\n",json!(binary),json!(data)));
        }
        _ => return Err(format!("Unknown MCP client: {client}\n{HELP}")),
    };
    Ok(format!(
        "{}\n",
        serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?
    ))
}

pub fn run(
    args: impl Iterator<Item = String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut args = args;
    let client = args.next().ok_or(HELP)?;
    if client == "--help" || client == "-h" {
        println!("{HELP}");
        return Ok(());
    }
    let mut data = std::env::var_os("SPLENDOR_DATA_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| ".splendor".into());
    if let Some(flag) = args.next() {
        if flag != "--data-dir" {
            return Err(HELP.into());
        }
        data = args.next().ok_or("--data-dir requires a path")?.into();
    }
    if args.next().is_some() {
        return Err(HELP.into());
    }
    let data = std::path::absolute(data)?;
    let binary = std::env::current_exe()?;
    print!("{}", render(&client, &binary, &data)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths_are_escaped_and_clients_have_correct_shapes() {
        let bin = Path::new("/tmp/space and \"quote\"/splendor-cli");
        let data = Path::new("/tmp/my data");
        for client in ["claude", "hermes", "opencode"] {
            let value: serde_json::Value =
                serde_json::from_str(&render(client, bin, data).unwrap()).unwrap();
            let entry = match client {
                "claude" => &value["mcpServers"]["splendor"],
                "hermes" => &value["mcp_servers"]["splendor"],
                _ => &value["mcp"]["splendor"],
            };
            if client == "opencode" {
                assert_eq!(entry["command"][0], bin.to_str().unwrap());
                assert_eq!(
                    entry["environment"]["SPLENDOR_DATA_DIR"],
                    data.to_str().unwrap()
                );
            } else {
                assert_eq!(entry["command"], bin.to_str().unwrap());
                assert_eq!(entry["args"], json!(["mcp"]));
                assert_eq!(entry["env"]["SPLENDOR_DATA_DIR"], data.to_str().unwrap());
            }
        }
        let toml = render("codex", bin, data).unwrap();
        assert!(toml.contains("[mcp_servers.splendor.env]"));
        assert!(toml.contains("\\\"quote\\\""));
        assert!(render("unknown", bin, data).is_err());
        assert!(render("codex", Path::new("/tmp/\nbin"), data).is_err());
    }
}
