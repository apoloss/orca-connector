# orca-connector (`orca-mcp`)

Open-source **Model Context Protocol (MCP)** server in Rust and **Grok Build plugin** that connects **Grok Bot** to local and remote [Orca (`stablyai/orca`)](https://orca.dev) runtimes.

Inspect hosts, repositories, Git worktrees, live terminals, and running AI coding agents (Claude Code, Codex, and more), create worktrees, read terminal/agent output, and send instructions directly from Grok Bot.

## Exposed MCP Tools

| Tool | Orca CLI Command | Description |
| :--- | :--- | :--- |
| `orca_status` | `orca status --json` | Check Orca app, runtime, and workspace graph readiness |
| `orca_list_hosts` | `orca host list --json` | List local machine, SSH targets, and paired Remote Orca Servers |
| `orca_list_repos` | `orca repo list --json` | List repositories registered in Orca |
| `orca_list_worktrees` | `orca worktree list --json` | List Orca-managed Git worktrees (filterable by `repo` and `environment`) |
| `orca_create_worktree` | `orca worktree create --json` | Create a new worktree, optionally launching an agent (`claude`, `codex`, etc.) |
| `orca_list_terminals` | `orca terminal list --json` | List live terminal sessions (`term_*` handles, previews, worktrees) |
| `orca_list_agents` | `orca agent list --json` | List chat and terminal agents with `orca_session_id:*` and states |
| `orca_send_to_agent` | `orca terminal send` / `orca agent send` | Send input to a live terminal (`terminal`) or a chat agent (`session_id`) |
| `orca_read_terminal` | `orca terminal read --json` | Read recent output or rendered screen (`screen: true`) from a terminal |
| `orca_read_agent` | `orca agent read --json` | Read structured conversation transcript by `session_id` |

All runtime tools accept an optional `environment` parameter (discovered via `orca_list_hosts`) to target paired Remote Orca Servers. `orca_create_worktree` also supports `host` when creating from a `project`.

## Security Model

- **Fail-closed Bearer auth in HTTP mode**: `orca-mcp` refuses to start in Streamable HTTP mode unless `ORCA_MCP_TOKEN` is set to a non-empty value. Every request to `/mcp` is verified against `Authorization: Bearer <token>` using constant-time comparison (`subtle::ConstantTimeEq`).
- **No shell interpolation**: Orca CLI commands are always invoked directly via `tokio::process::Command` with explicit argument slices (never `sh -c`) and strict execution timeouts (`kill_on_drop`).
- **Optional read-only mode**: start with `--read-only` (or `ORCA_READ_ONLY=true`) to expose only the inspection tools. `orca_create_worktree` and `orca_send_to_agent` are removed from the tool list and refused by the server, so a connected client cannot type into terminals, message agents, or create worktrees.
- **Host header allowlist**: `--allowed-hosts` restricts the accepted `Host` header (loopback is always allowed). It is off by default so tunnels work without configuration; set it to your tunnel hostname whenever the server is reachable from the internet.
- **No secret logging**: Tokens, `Authorization` headers, and prompt contents are never logged.

---

## 1. Prerequisites

1. Install [Orca](https://orca.dev) and make sure it is running.
2. Enable the Orca CLI inside the desktop app:
   - Open **Orca** -> **Settings** -> **General** -> **Orca CLI** and activate it.
3. Verify the CLI works from your terminal:
   ```bash
   # macOS / Windows
   orca status --json

   # Linux (Orca installs the binary as `orca-ide`)
   orca-ide status --json
   ```
   `orca-mcp` automatically selects `orca-ide` on Linux and `orca` on macOS/Windows. You can override the executable path at any time with `ORCA_BIN=/path/to/orca`.

---

## 2. Installation and Local Startup

### Option A: Prebuilt Binary from GitHub Releases

Download the tarball for your platform from [GitHub Releases](https://github.com/apoloss/orca-connector/releases) and verify its checksum:

```bash
VERSION="v0.1.0"
# Targets: aarch64-apple-darwin | x86_64-apple-darwin | x86_64-unknown-linux-gnu
TARGET="aarch64-apple-darwin"

curl -fsSLO "https://github.com/apoloss/orca-connector/releases/download/${VERSION}/orca-mcp-${VERSION}-${TARGET}.tar.gz"
curl -fsSLO "https://github.com/apoloss/orca-connector/releases/download/${VERSION}/SHA256SUMS"
shasum -a 256 --check --ignore-missing SHA256SUMS

tar -xzf "orca-mcp-${VERSION}-${TARGET}.tar.gz"
sudo mv "orca-mcp-${VERSION}-${TARGET}/orca-mcp" /usr/local/bin/orca-mcp
```

On Windows, releases after `v0.1.0` also ship `orca-mcp-<version>-x86_64-pc-windows-msvc.zip`. Verify it against `SHA256SUMS` and put `orca-mcp.exe` on your `PATH` (PowerShell):

```powershell
$Version = "<version>"   # a release newer than v0.1.0
$Name = "orca-mcp-$Version-x86_64-pc-windows-msvc"
$Base = "https://github.com/apoloss/orca-connector/releases/download/$Version"

Invoke-WebRequest "$Base/$Name.zip" -OutFile "$Name.zip"
Invoke-WebRequest "$Base/SHA256SUMS" -OutFile SHA256SUMS
(Get-FileHash "$Name.zip" -Algorithm SHA256).Hash.ToLower()   # must match the line below
Select-String "$Name.zip" SHA256SUMS

Expand-Archive "$Name.zip" -DestinationPath .
# Then move "$Name\orca-mcp.exe" to a folder on your PATH
```

For `v0.1.0` on Windows, use Option B.

### Option B: Cargo (from Git)

```bash
cargo install --locked --git https://github.com/apoloss/orca-connector
```

### Option C: Homebrew

The formula in [`Formula/orca-mcp.rb`](Formula/orca-mcp.rb) pins the `v0.1.0` release checksums (macOS and Linux):

```bash
brew install --formula ./Formula/orca-mcp.rb
```

### Generate a Secret Token and Start the Server

Generate a 256-bit Bearer token:

```bash
export ORCA_MCP_TOKEN="$(openssl rand -hex 32)"
echo "$ORCA_MCP_TOKEN"
```

Start the **Streamable HTTP** server (default bind: `127.0.0.1:8787`):

```bash
orca-mcp
# Optional flags / env vars:
#   --host 127.0.0.1 (HOST)
#   --port 8787      (PORT)
#   --timeout-secs 30 (ORCA_TIMEOUT_SECS)
#   --allowed-hosts orca-mcp.yourdomain.com (ORCA_ALLOWED_HOSTS)
#   --read-only      (ORCA_READ_ONLY=true)   inspection tools only
```

Verify locally:

```bash
# Health check (unauthenticated)
curl -fsS http://127.0.0.1:8787/health

# Unauthorized check (must return 401)
curl -i http://127.0.0.1:8787/mcp
```

For local MCP clients or MCP Inspector, you can also run over **stdio**:

```bash
orca-mcp --stdio
```

### Expose Securely Over HTTPS (Required for Remote Grok Bot)

Keep `orca-mcp` bound to `127.0.0.1:8787` and terminate TLS with a secure tunnel:

#### Option 1: Cloudflare Tunnel (`cloudflared`)

Quick ephemeral HTTPS URL for testing:

```bash
cloudflared tunnel --url http://127.0.0.1:8787
```

For a stable custom hostname (recommended for daily use and teams), create a named tunnel in Cloudflare Zero Trust pointing `https://orca-mcp.yourdomain.com` to `http://127.0.0.1:8787`:

```bash
cloudflared tunnel login
cloudflared tunnel create orca-mcp
cloudflared tunnel route dns orca-mcp orca-mcp.yourdomain.com
cloudflared tunnel run --url http://127.0.0.1:8787 orca-mcp
```

#### Option 2: Tailscale Funnel

```bash
tailscale funnel 8787
```

When the server is reachable through a tunnel, restrict the `Host` header to the tunnel hostname, and add `--read-only` unless you need to send input to agents remotely:

```bash
orca-mcp --allowed-hosts orca-mcp.yourdomain.com --read-only
```

Your public MCP endpoint will be:

```text
https://<your-tunnel-domain>/mcp
```

---

## 3. Immediate Personal Use in Grok Bot (Without Publishing)

You can connect your running `orca-mcp` server to Grok Bot right away without publishing a plugin:

1. Open the **Grok Bot Desktop App**.
2. Go to **Connect apps** -> **Add a custom connector**.
3. Select **Remote HTTPS**.
4. Enter your public MCP endpoint URL:
   - URL: `https://<your-tunnel-domain>/mcp`
5. Add the authentication header:
   - Header name: `Authorization`
   - Header value: `Bearer <your-ORCA_MCP_TOKEN>`
6. Save and test by asking Grok Bot: `"Check my Orca status and list my active worktrees."`

---

## 4. Private Team Distribution (Team Marketplace)

To distribute this connector privately to your organization with managed credentials:

1. Open the **Grok Dashboard**.
2. Navigate to **Plugins (Team)** -> **Create** -> **Custom MCP**.
3. Select **Team marketplace** (do **not** choose `Team mcp.json`, which bypasses managed team plugin distribution).
4. Configure authentication with your team's endpoint URL (`ORCA_MCP_URL`) and Bearer token (`ORCA_MCP_TOKEN`) — or import this repository directly so teammates configure their own `ORCA_MCP_URL` and `ORCA_MCP_TOKEN` variables under **Plugins -> Configure**.
5. Under **Team distribution**, toggle **On by default** so every team member receives the connector automatically.

---

## 5. Public Publication on the Grok Build Marketplace

This repository is pre-packaged as a valid Grok Build plugin at the repository root:

```text
orca-connector/
├── .cursor-plugin/
│   └── plugin.json        # Plugin manifest + typed variables schema
├── assets/
│   └── logo.svg           # Relative-path vector logo
├── mcp.json               # Remote MCP config referencing ${ORCA_MCP_URL} & ${ORCA_MCP_TOKEN}
├── skills/
│   └── orca/
│       └── SKILL.md       # Agent skill with YAML frontmatter and safety rules
├── Formula/
│   └── orca-mcp.rb        # Homebrew formula template
├── .github/workflows/
│   ├── ci.yml             # fmt, clippy, unit & integration tests
│   └── release.yml        # Cross-platform release archives + SHA256SUMS on v* tags
├── src/                   # Rust MCP server (rmcp + axum + tokio)
├── tests/                 # Integration & manifest validation tests
├── Cargo.toml
├── Cargo.lock
├── LICENSE
└── README.md
```

### Pre-Submission Checklist

Before submitting to the Marketplace:

- [x] Push this repository publicly to GitHub (`https://github.com/apoloss/orca-connector`).
- [x] Tag and push `v0.1.0` (`git tag v0.1.0 && git push origin v0.1.0`) so GitHub Actions builds and publishes release binaries and `SHA256SUMS`.
- [x] Update `sha256` values in `Formula/orca-mcp.rb` from the release `SHA256SUMS`.
- [x] Verify `.cursor-plugin/plugin.json` is valid JSON with unique lowercase kebab-case `name` (`"orca-connector"`).
- [x] Verify `assets/logo.svg` is committed and referenced by relative path (`"assets/logo.svg"`, no `..` or absolute paths).
- [x] Verify every `${VAR}` placeholder in `mcp.json` (`ORCA_MCP_URL`, `ORCA_MCP_TOKEN`) is declared under `variables.properties` in `.cursor-plugin/plugin.json`, with no hardcoded secrets.
- [x] Verify `skills/orca/SKILL.md` has valid YAML frontmatter (`name` and `description`).
- [ ] Verify all checks pass end-to-end: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and live `/health` + `/mcp` smoke tests.

### Quick Test for Reviewers

No tunnel or Grok account is needed to exercise the server. With Orca running and its CLI enabled (see [Prerequisites](#1-prerequisites)):

```bash
export ORCA_MCP_TOKEN="$(openssl rand -hex 32)"
orca-mcp --read-only &

# 1. Health check, unauthenticated: {"status":"ok",...}
curl -fsS http://127.0.0.1:8787/health

# 2. No token: must print 401
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8787/mcp

# 3. Authenticated MCP initialize: returns the server info and an mcp-session-id header
curl -i http://127.0.0.1:8787/mcp \
  -H "Authorization: Bearer $ORCA_MCP_TOKEN" \
  -H "Content-Type: application/json" \
  -H "Accept: application/json, text/event-stream" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"curl","version":"0.1.0"}}}'
```

For an interactive session, point [MCP Inspector](https://github.com/modelcontextprotocol/inspector) at the stdio transport and call `orca_status`:

```bash
npx @modelcontextprotocol/inspector orca-mcp --stdio --read-only
```

Drop `--read-only` to also test `orca_create_worktree` and `orca_send_to_agent`. To test inside Grok Bot, follow [section 3](#3-immediate-personal-use-in-grok-bot-without-publishing).

### Submit to the Marketplace

1. Open the Grok Build Marketplace publish page (`https://cursor.com/marketplace/publish`).
2. Submit your public repository URL: `https://github.com/apoloss/orca-connector`.

---

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

## License

MIT — see [LICENSE](LICENSE).
