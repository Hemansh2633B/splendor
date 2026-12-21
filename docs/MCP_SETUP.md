# Connect Splendor to your coding agent

Splendor is a **local stdio MCP server**. Your agent launches it on demand. No
account, API key, cloud service, HTTP port or running viewer is needed. The Rust
server performs modeling headlessly; the browser viewer is optional.

## 1. Install once

From the repository, with its pinned Rust toolchain:

```sh
cargo install --path apps/splendor-cli --locked --offline
splendor-cli --help
```

Cargo installs into `~/.cargo/bin` by default; ensure that directory is on PATH.
On Windows the executable is `splendor-cli.exe`. Alternatively build with
`cargo build -p splendor-cli --release --offline` and invoke that executable by
its full path. **Generate config using the binary you will keep installed**:
moving/deleting it later breaks the client connection.

## 2. Generate your client's settings

Run **one** command, replacing the directory with the location for your local
models. Paths with spaces are supported; quote them in your shell.

```sh
splendor-cli mcp-config claude   --data-dir ./splendor-models
splendor-cli mcp-config codex    --data-dir ./splendor-models
splendor-cli mcp-config opencode --data-dir ./splendor-models
splendor-cli mcp-config hermes   --data-dir ./splendor-models
```

The output contains the installed executable's **absolute path** and an absolute
storage path, so agents starting in another directory use the same models.
Without `--data-dir`, uses `SPLENDOR_DATA_DIR` or `.splendor` under your current
directory. Generation does not open a database, create storage or modify any
client settings. **Merge** the snippet as below; do not overwrite an existing
configuration with shell redirection. Generated machine-specific paths should
normally not be committed.

### Claude Code

Merge the generated JSON's `mcpServers.splendor` entry into your project's
`.mcp.json`, preserving other servers. Approve the project MCP server when Claude
Code prompts, restart the session, and use `/mcp` to check it.

For personal/user scope, Claude Code also supports its own registration command:

```sh
claude mcp add --transport stdio --scope user splendor -- /absolute/path/to/splendor-cli mcp
```

That shorter command inherits storage settings; prefer the generated configuration
when you need a fixed storage directory. Do not point Claude at the review HTTP
server: it is not an MCP streamable-HTTP endpoint.

### Codex CLI

Merge the generated TOML into `~/.codex/config.toml` (or the config under your
custom `CODEX_HOME`). Do not duplicate an existing `[mcp_servers.splendor]` table;
update it instead. Restart Codex and check `/mcp` or `codex mcp list`.

### OpenCode

Merge the generated JSON into your project's `opencode.json`, preserving other
settings and `mcp` entries. It uses OpenCode's local command-array/environment
format, not the Claude `mcpServers` format. Restart and run `opencode mcp list`.
This generator targets the `opencode.json` v1-compatible format; installations
using a newer incompatible configuration schema may require migration.

### Hermes Agent (NousResearch)

Merge the generated `mcp_servers.splendor` object into `~/.hermes/config.yaml`
(or the active profile's config). Output is JSON, a YAML-compatible mapping. For
an existing YAML file, use the equivalent YAML structure rather than pasting a
second root JSON object:

```yaml
mcp_servers:
  splendor:
    command: /absolute/path/to/splendor-cli
    args: [mcp]
    env:
      SPLENDOR_DATA_DIR: /absolute/path/to/splendor-models
```

Keep any other `mcp_servers` entries. Restart Hermes and accept its MCP trust
prompt if shown. This refers to NousResearch Hermes Agent, not another product
named Hermes.

## 3. Try a real tool

Ask your agent:

> Use Splendor to report system capabilities. Then create a millimeter scene
> and a 100 × 70 × 30 mm box. Inspect it and tell me its scene version. Do not
> overwrite an existing scene.

The agent should discover `system.capabilities`, `scene.create`, and the geometry
tools. Writes require version-aware arguments; let the agent inspect tool schemas
instead of guessing. The experimental B-Rep tool family is separate from mesh
modeling; limitations are documented in [BREP_ENGINEERING.md](BREP_ENGINEERING.md).

## Troubleshooting and safety

- **Command not found / disconnected:** use an absolute installed binary path;
  regenerate after moving/reinstalling it. Check that the agent can execute it.
- **Wrong or empty models:** all clients and the optional review server must use
  the same `SPLENDOR_DATA_DIR`. Relative client working directories are unreliable;
  the generator removes that ambiguity.
- **Permission errors:** choose a local directory writable by the agent. The first
  MCP launch creates storage; config generation deliberately does not.
- **Handshake errors:** use command `splendor-cli` with argument `mcp`, not `call`,
  `mcp-config`, `cargo run`, a shell wrapper printing banners, or an HTTP URL.
  Stdio stdout is reserved for JSON-RPC; diagnostics go to stderr.
- **Long geometry operations:** raise your client's MCP request timeout if needed;
  cancelling a client request is not a guaranteed kernel process resource limit.
- Trust only local configurations/binaries you control. MCP tools can read and
  mutate models in the configured storage. Review generated settings before
  approval. No credentials are needed or embedded by this generator.

## Verification scope

Automated Rust tests validate the four configuration shapes, escaping, bad CLI
arguments, and absence of setup filesystem side effects. An integration test
launches the real server using generated Claude-format settings **from a different
working directory**, negotiates MCP, lists tools and exercises calls. These tests
verify the protocol/configuration contract, not end-to-end execution inside four
installed third-party agent applications. Client configuration formats can change.

Source references: [Claude Code MCP](https://code.claude.com/docs/en/mcp),
[Codex MCP](https://developers.openai.com/codex/mcp),
[OpenCode v1 config types](https://github.com/anomalyco/opencode/blob/dev/packages/core/src/v1/config/mcp.ts),
[Hermes MCP](https://github.com/NousResearch/hermes-agent/tree/main/tools/mcp).

## Version-aware face/edge selection

Once connected, ask the agent to use `geometry.brep.topology.query` with a typed
selector and save the returned full reference, not an array index. After editing,
call `geometry.brep.topology.resolve`; unknown correspondence requires an explicit
new semantic selection, not silent identity substitution. See
[selector examples and tool contracts](TOPOLOGY_IDENTITY.md#mcp-tools).
