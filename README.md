<div align="center">
  <img src="assets/logo.svg" width="88" alt="Orca Connector">
  <h1>Orca Connector</h1>
  <p>Inspect worktrees, follow coding agents, and send instructions to Orca from your MCP client.</p>

[![CI](https://github.com/apoloss/orca-connector/actions/workflows/ci.yml/badge.svg)](https://github.com/apoloss/orca-connector/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/apoloss/orca-connector)](https://github.com/apoloss/orca-connector/releases/latest)
[![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-b7410e)](Cargo.toml)
[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

[Quick start](#quick-start) · [Grok Bot](#connect-grok-bot) · [Tools](#tools) · [Configuration](#configuration) · [Troubleshooting](#troubleshooting)

</div>

`orca-mcp` is a Rust [Model Context Protocol](https://modelcontextprotocol.io/) server. It calls the [Orca](https://orca.dev) CLI on the machine where it runs and can reach remote environments already paired with Orca.

> **Try asking** Which worktrees have active agents? Check the latest output for each one and tell me which agents are waiting for input.

| Where is your client? | Connection | What you need |
| --- | --- | --- |
| On the same machine as Orca | [Local stdio](#local-stdio) | An MCP client that can launch a command |
| Grok Bot or another remote client | [Streamable HTTP](#streamable-http) | An HTTPS endpoint and a bearer token |

## Quick start

### Check Orca

Open Orca, enable **Settings → General → Orca CLI**, and check that the runtime responds.

| Platform | Command |
| --- | --- |
| macOS and Windows | `orca status --json` |
| Linux | `orca-ide status --json` |

### Install orca-mcp

Download the archive for your platform from **[GitHub Releases](https://github.com/apoloss/orca-connector/releases/latest)**. Verify it against the release's `SHA256SUMS`, extract it, and place the executable on your `PATH`. Run `orca-mcp --version` to confirm the installation.

<details>
<summary>macOS and Linux · download and verify with Bash</summary>

```bash
# Choose aarch64-apple-darwin, x86_64-apple-darwin or x86_64-unknown-linux-gnu.
VERSION=v0.1.2
TARGET=aarch64-apple-darwin
NAME="orca-mcp-$VERSION-$TARGET"
BASE="https://github.com/apoloss/orca-connector/releases/download/$VERSION"

curl -fsSLO "$BASE/$NAME.tar.gz" &&
curl -fsSLO "$BASE/SHA256SUMS" &&
grep -F "  $NAME.tar.gz" SHA256SUMS | shasum -a 256 -c - &&
tar -xzf "$NAME.tar.gz" &&
sudo install -m 755 "$NAME/orca-mcp" /usr/local/bin/orca-mcp
```

</details>

<details>
<summary>Windows x64 · download and verify with PowerShell</summary>

```powershell
$Version = "v0.1.2"
$Name = "orca-mcp-$Version-x86_64-pc-windows-msvc"
$Base = "https://github.com/apoloss/orca-connector/releases/download/$Version"

Invoke-WebRequest "$Base/$Name.zip" -OutFile "$Name.zip"
Invoke-WebRequest "$Base/SHA256SUMS" -OutFile SHA256SUMS
(Get-FileHash "$Name.zip" -Algorithm SHA256).Hash.ToLower()   # must match the line below
Select-String "$Name.zip" SHA256SUMS

Expand-Archive "$Name.zip" -DestinationPath .
# Then move "$Name\orca-mcp.exe" to a folder on your PATH
```

</details>

<details>
<summary>Cargo or Homebrew</summary>

With Rust 1.88 or later, run

```bash
cargo install --locked --git https://github.com/apoloss/orca-connector
```

With Homebrew, run this from the repository root on macOS or Linux.

```bash
brew install --formula ./Formula/orca-mcp.rb
```

</details>

### Local stdio

Add this entry to your client's MCP configuration. The client starts the server when it connects. No token or listening port is required.

```json
{
  "mcpServers": {
    "orca": {
      "command": "orca-mcp",
      "args": ["--stdio", "--read-only"]
    }
  }
}
```

Reconnect the client and ask it to run `orca_status`, then `orca_list_worktrees`. You should see **eight tools** in read-only mode. To test without configuring a client, run [MCP Inspector](https://github.com/modelcontextprotocol/inspector) with Node.js installed.

```bash
npx @modelcontextprotocol/inspector orca-mcp --stdio --read-only
```

> [!WARNING]
> Write access is enabled by default. Removing `--read-only` lets clients create worktrees and send input to live terminals or agents. Terminal input can execute commands. Even in read-only mode, transcripts and terminal output may contain secrets.

## Streamable HTTP

Generate a token and keep it in a secret manager. Configure the same value in the server environment and the client's authentication settings.

**Bash**

```bash
export ORCA_MCP_TOKEN="$(openssl rand -hex 32)"
orca-mcp --read-only
```

**PowerShell**

```powershell
$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
$env:ORCA_MCP_TOKEN = [Convert]::ToBase64String($bytes)
orca-mcp --read-only
```

From another terminal, check both routes. Use `curl.exe` in Windows PowerShell.

```bash
curl -fsS http://127.0.0.1:8787/health     # Public health check
curl -i http://127.0.0.1:8787/mcp          # Expected HTTP 401 without a token
```

### Connect Grok Bot

Keep the server on loopback and forward HTTPS traffic to `http://127.0.0.1:8787`. For example, run one of these commands in a separate terminal.

```bash
cloudflared tunnel --url http://127.0.0.1:8787
# Or use Tailscale Funnel
tailscale funnel 8787
```

Once you know the public hostname, restart the server in the original shell with that hostname allowed.

```bash
orca-mcp --read-only --allowed-hosts orca.example.com
```

In Grok Bot, open **Connect apps → Add a custom connector → Remote HTTPS**. Replace the example hostname and token below, then save the connection.

| Setting | Value |
| --- | --- |
| URL | `https://orca.example.com/mcp` |
| Header | `Authorization` |
| Value | `Bearer <your-token>` |

Ask Grok Bot to check Orca's status and list the paired hosts.

<details>
<summary>Grok Build plugin and team distribution</summary>

The [plugin manifest](.cursor-plugin/plugin.json) declares two variables used by [mcp.json](mcp.json). Set `ORCA_MCP_URL` to the full HTTPS URL including `/mcp` and `ORCA_MCP_TOKEN` to the raw secret. The plugin adds the `Bearer` prefix.

For private distribution, choose **Plugins (Team) → Create → Custom MCP → Team marketplace** in the Grok Dashboard. Configure shared credentials only if everyone should have access to the same Orca runtime. For individual runtimes, import the repository and have each user configure their own variables.

The repository includes the [agent skill](skills/orca/SKILL.md) and [logo](assets/logo.svg). Run the [development checks](#development) before submitting the repository to the [marketplace](https://cursor.com/marketplace/publish).

</details>

## Tools

| Inspection tool | What it returns |
| --- | --- |
| `orca_status` | App, runtime, and workspace readiness |
| `orca_list_hosts` | Local machine, SSH targets, and paired remote servers |
| `orca_list_repos` | Repositories registered in Orca |
| `orca_list_worktrees` | Worktrees, optionally filtered by `repo` |
| `orca_list_agents` | Agent states and session IDs, filterable by `worktree` and `state` |
| `orca_read_agent` | Conversation history for a `session_id` |
| `orca_list_terminals` | Terminal handles, previews, and associated worktrees |
| `orca_read_terminal` | Recent output for a `terminal`, or the rendered screen with `screen: true` |

To inspect a remote runtime, call `orca_list_hosts` first and pass the selected `environment` to subsequent runtime calls.

| Write tool | Action |
| --- | --- |
| `orca_create_worktree` | Create a named worktree from a repository or project. Optionally launch an agent such as Claude Code or Codex. |
| `orca_send_to_agent` | Send input to a terminal by `terminal` or a chat agent by `session_id`. |

For example, to investigate a failed build, use `orca_list_terminals` to find the terminal in the affected worktree. Pass its handle to `orca_read_terminal` with `screen: true`. Confirm the target before sending any input.

## Configuration

| Flag | Environment variable | Default |
| --- | --- | --- |
| `--stdio` | — | Streamable HTTP |
| `--host` | `HOST` | `127.0.0.1` |
| `--port` | `PORT` | `8787` |
| `--timeout-secs` | `ORCA_TIMEOUT_SECS` | 30 seconds |
| `--allowed-hosts` | `ORCA_ALLOWED_HOSTS` | No Host filtering |
| `--read-only` | `ORCA_READ_ONLY` | `false` |
| — | `ORCA_BIN` | `orca-ide` on Linux, `orca` elsewhere |
| — | `ORCA_MCP_TOKEN` | Required for HTTP |

The server refuses to start in HTTP mode with an empty token. Every request to `/mcp` requires bearer authentication. The optional Host allowlist accepts comma-separated hostnames and always permits loopback. Read-only mode hides both write tools and rejects direct calls to them.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Client cannot launch the server | Use the absolute path to `orca-mcp` in the client's `command` field. |
| Server starts but `orca_status` fails | Open Orca, verify the CLI command above, and set `ORCA_BIN` to the full CLI path if necessary. |
| HTTP 401 | Check the token in the running server's environment. Include `Bearer` exactly once in the header. |
| Only eight tools appear | Check both `--read-only` and `ORCA_READ_ONLY` before restarting the server. |

## Development

Run the same checks locally from the repository root.

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

See the [CI workflow](.github/workflows/ci.yml) and [release workflow](.github/workflows/release.yml) for build and packaging details.

## License

Released under the [MIT License](LICENSE).
