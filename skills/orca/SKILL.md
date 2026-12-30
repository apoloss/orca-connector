---
name: orca
description: Control and inspect Orca (stablyai/orca) workspaces, hosts, Git worktrees, terminals, and running AI coding agents (Claude Code, Codex, etc.) through the Orca MCP server. Use when the user asks to check Orca status, list hosts or repos, create or inspect worktrees, check terminal output, or send instructions to coding agents in Orca.
---

# Orca Connector Skill

Use the `orca_*` MCP tools to inspect and coordinate work inside Orca across the local machine, SSH targets, and paired Remote Orca Servers.

## First Step: Always Check Runtime Readiness

Before performing any discovery or action, call `orca_status` first:

1. Verify that Orca is running and its workspace graph is ready (`graph.state == "ready"`).
2. If `orca_status` returns `cli_not_found`, instruct the user to enable the CLI inside Orca (`Settings -> General -> Orca CLI`) or set `ORCA_BIN`.
3. If `orca_status` returns `runtime_not_running`, ask the user to start Orca Desktop or run `orca open` / `orca serve` before retrying.

## Tool Selection Guide

- **`orca_status`**: Check readiness of the local runtime or a paired remote runtime (`environment`).
- **`orca_list_hosts`**: Discover this machine, registered SSH targets, and paired Remote Orca Servers. Use the returned `environment` names/IDs on subsequent tool calls when the user asks about a remote host.
- **`orca_list_repos`**: List registered repositories to obtain exact `repo` selectors (`id:<repoId>` or `name:<displayName>`) before listing or creating worktrees.
- **`orca_list_worktrees`**: Inspect active Orca-managed Git worktrees (filterable by `repo` and `environment`).
- **`orca_create_worktree`**: Create a new Git worktree in a repository, optionally launching an agent (`agent`: e.g. `claude` or `codex`) with an initial `prompt`, `model`, `effort`, and `surface`.
- **`orca_list_terminals`**: List live terminal tabs/panes (shells, dev servers, and terminal agents) and retrieve their `term_*` handles.
- **`orca_list_agents`**: List both chat agents and terminal agents with their `orca_session_id:*` identifiers and states (`working`, `blocked`, `waiting`, `done`).
- **`orca_read_terminal`**: Inspect terminal output by `terminal` handle. Prefer `screen: true` when checking how a TUI, prompt, or progress output currently renders; use `cursor` for incremental stream reads.
- **`orca_read_agent`**: Read structured conversation transcripts by `session_id` (works for both chat and terminal agents, even when idle or asleep).
- **`orca_send_to_agent`**:
  - Pass `terminal` (`term_*`) to send commands or prompts to a live terminal or terminal agent (`enter: true` by default).
  - Pass `session_id` (`orca_session_id:*`) to send a message to an Orca chat agent (`now: true` steers an active turn instead of queueing).

## Safety and Confirmation Rules

Always ask the user for explicit confirmation before executing any destructive, disruptive, or resource-creating action:

- Sending `interrupt: true` (Ctrl+C) to a running terminal.
- Sending shell commands via `orca_send_to_agent` that delete files, reset Git state, push/force-push, deploy, or modify production systems.
- Interrupting a busy chat agent mid-turn with `now: true`.
- Creating a new worktree (`orca_create_worktree`), especially when launching an AI agent with a prompt or running repo setup hooks (`setup: "run"`).

If a tool call returns `"error": "read_only"`, or `orca_create_worktree` and `orca_send_to_agent` are not available, the server was started in read-only mode. Tell the user that this must be changed on the machine running `orca-mcp` (restart it without `--read-only`); do not try to work around it.

When reporting results back to the user, include the exact `environment`, worktree path/branch, and terminal handle or `session_id` so follow-up commands stay unambiguous.
