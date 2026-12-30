use std::io::ErrorKind;
use std::process::Stdio;
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::process::Command;

/// Default timeout for standard Orca CLI commands.
pub const DEFAULT_CLI_TIMEOUT_SECS: u64 = 30;

/// Extended timeout for commands that may initialize a Git worktree or launch an agent.
pub const WORKTREE_CREATE_TIMEOUT_SECS: u64 = 90;

#[derive(Debug, Error)]
pub enum CliError {
    #[error(
        "Orca CLI binary '{binary}' was not found in PATH. Enable the CLI in Orca (Settings -> General -> Orca CLI), or set the ORCA_BIN environment variable (on Linux the default binary is 'orca-ide')."
    )]
    BinaryNotFound { binary: String },

    #[error(
        "Orca runtime is not running or not reachable. Start Orca Desktop or run `orca open` / `orca serve` first. Details: {details}"
    )]
    RuntimeNotRunning { details: String },

    #[error("Orca CLI command `{subcommand}` timed out after {timeout_secs}s")]
    Timeout {
        subcommand: String,
        timeout_secs: u64,
    },

    #[error("Orca CLI command `{subcommand}` failed (exit code {exit_code:?}): {message}")]
    CommandFailed {
        subcommand: String,
        exit_code: Option<i32>,
        message: String,
        details: Option<Value>,
    },

    #[error("Invalid parameters: {0}")]
    InvalidInput(String),

    #[error(
        "Tool `{tool}` is disabled because orca-mcp is running in read-only mode (--read-only / ORCA_READ_ONLY)."
    )]
    ReadOnly { tool: String },

    #[error("Failed to spawn Orca CLI binary '{binary}': {source}")]
    SpawnFailed {
        binary: String,
        #[source]
        source: std::io::Error,
    },
}

impl CliError {
    /// Converts a CLI error into a structured JSON object suitable for MCP tool error output.
    pub fn to_error_payload(&self) -> Value {
        match self {
            CliError::BinaryNotFound { binary } => json!({
                "ok": false,
                "error": "cli_not_found",
                "binary": binary,
                "message": self.to_string(),
            }),
            CliError::RuntimeNotRunning { details } => json!({
                "ok": false,
                "error": "runtime_not_running",
                "message": self.to_string(),
                "details": details,
            }),
            CliError::Timeout {
                subcommand,
                timeout_secs,
            } => json!({
                "ok": false,
                "error": "timeout",
                "subcommand": subcommand,
                "timeoutSecs": timeout_secs,
                "message": self.to_string(),
            }),
            CliError::CommandFailed {
                subcommand,
                exit_code,
                message,
                details,
            } => json!({
                "ok": false,
                "error": "command_failed",
                "subcommand": subcommand,
                "exitCode": exit_code,
                "message": message,
                "details": details,
            }),
            CliError::InvalidInput(msg) => json!({
                "ok": false,
                "error": "invalid_input",
                "message": msg,
            }),
            CliError::ReadOnly { tool } => json!({
                "ok": false,
                "error": "read_only",
                "tool": tool,
                "message": self.to_string(),
            }),
            CliError::SpawnFailed { binary, .. } => json!({
                "ok": false,
                "error": "spawn_failed",
                "binary": binary,
                "message": self.to_string(),
            }),
        }
    }
}

/// Resolves the Orca CLI binary name using `ORCA_BIN` override or OS defaults.
///
/// On Linux Orca installs `orca-ide`; on macOS and Windows it installs `orca`.
pub fn resolve_binary_with_env(override_bin: Option<&str>, is_linux: bool) -> String {
    if let Some(bin) = override_bin.map(str::trim).filter(|s| !s.is_empty()) {
        return bin.to_string();
    }
    if is_linux {
        "orca-ide".to_string()
    } else {
        "orca".to_string()
    }
}

/// Resolves the default Orca CLI binary for the current OS and environment.
pub fn default_binary() -> String {
    let env_override = std::env::var("ORCA_BIN").ok();
    resolve_binary_with_env(env_override.as_deref(), cfg!(target_os = "linux"))
}

/// Detects whether CLI error output indicates that the Orca runtime is offline or unreachable.
pub fn looks_like_runtime_not_running(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "orca is not running",
        "runtime is not running",
        "runtime not running",
        "not reachable",
        "runtime_unavailable",
        "connection refused",
        "econnrefused",
        "run `orca open`",
        "could not connect to orca",
        "failed to connect to orca",
        "no running orca",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct CreateWorktreeParams {
    /// Short name for the new worktree (used for directory and branch naming).
    pub name: String,
    /// Repository selector (e.g., `name:my-repo` or `id:<repoId>` from `orca_list_repos`).
    #[serde(default)]
    pub repo: Option<String>,
    /// Project selector (e.g., `github:owner/repo`), alternative to `repo`.
    #[serde(default)]
    pub project: Option<String>,
    /// Target host selector when creating via `project` (e.g., `local`, `ssh:<id>`, `runtime:<envId>`).
    #[serde(default)]
    pub host: Option<String>,
    /// Base Git ref to branch from (defaults to the repository's default base branch).
    #[serde(default)]
    pub base_branch: Option<String>,
    /// Explicit Git branch name without the configured prefix.
    #[serde(default)]
    pub branch: Option<String>,
    /// Optional agent ID to launch in the new worktree (e.g., `claude`, `codex`).
    #[serde(default)]
    pub agent: Option<String>,
    /// Optional initial prompt sent to the launched agent.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Optional model ID for the launched agent.
    #[serde(default)]
    pub model: Option<String>,
    /// Optional reasoning effort for the launched agent (requires `model`).
    #[serde(default)]
    pub effort: Option<String>,
    /// Optional agent launch surface: `chat` or `terminal`.
    #[serde(default)]
    pub surface: Option<String>,
    /// Repo setup hook policy: `run`, `skip`, or `inherit`.
    #[serde(default)]
    pub setup: Option<String>,
    /// Create the worktree independently without inferring a parent worktree.
    #[serde(default)]
    pub no_parent: Option<bool>,
    /// Switch the active Orca UI view to the newly created worktree.
    #[serde(default)]
    pub activate: Option<bool>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct SendToAgentParams {
    /// Terminal handle (e.g., `term_123` from `orca_list_terminals`). Mutually exclusive with `session_id`.
    #[serde(default)]
    pub terminal: Option<String>,
    /// Orca agent session ID (e.g., `orca_session_id:...` from `orca_list_agents`) for chat agents. Mutually exclusive with `terminal`.
    #[serde(default)]
    pub session_id: Option<String>,
    /// Instruction or input text to send. Required unless `interrupt` is `true` on a terminal.
    #[serde(default)]
    pub text: Option<String>,
    /// Press Enter after sending text to a terminal (default: `true` when `text` is provided).
    #[serde(default)]
    pub enter: Option<bool>,
    /// Send Ctrl+C interrupt signal to a terminal (terminal targets only).
    #[serde(default)]
    pub interrupt: Option<bool>,
    /// Steer a busy chat agent immediately instead of queueing behind its active turn (chat targets only).
    #[serde(default)]
    pub now: Option<bool>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

/// Validated, mutually exclusive target for `orca_send_to_agent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendTarget {
    Terminal {
        handle: String,
        text: Option<String>,
        enter: bool,
        interrupt: bool,
    },
    ChatSession {
        session_id: String,
        text: String,
        now: bool,
    },
}

impl SendTarget {
    /// Parses and validates `SendToAgentParams` so illegal target/flag combinations cannot be executed.
    pub fn parse(params: &SendToAgentParams) -> Result<Self, CliError> {
        let terminal = non_empty(params.terminal.as_deref());
        let session_id = non_empty(params.session_id.as_deref());
        let interrupt = params.interrupt.unwrap_or(false);
        let now = params.now.unwrap_or(false);

        match (terminal, session_id) {
            (Some(_), Some(_)) => Err(CliError::InvalidInput(
                "Provide either `terminal` or `session_id`, not both.".to_string(),
            )),
            (None, None) => Err(CliError::InvalidInput(
                "Provide either `terminal` (from `orca_list_terminals`) or `session_id` (from `orca_list_agents`).".to_string(),
            )),
            (Some(handle), None) => {
                if now {
                    return Err(CliError::InvalidInput(
                        "`now` is only supported for chat agents (`session_id`), not terminal handles."
                            .to_string(),
                    ));
                }
                let text = params
                    .text
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string);
                if text.is_none() && !interrupt {
                    return Err(CliError::InvalidInput(
                        "Provide `text` or set `interrupt: true` when sending to a terminal."
                            .to_string(),
                    ));
                }
                let enter = params.enter.unwrap_or(text.is_some() && !interrupt);
                Ok(SendTarget::Terminal {
                    handle: handle.to_string(),
                    text,
                    enter,
                    interrupt,
                })
            }
            (None, Some(session_id)) => {
                if interrupt {
                    return Err(CliError::InvalidInput(
                        "`interrupt` is only supported for terminal handles (`terminal`), not chat sessions."
                            .to_string(),
                    ));
                }
                let text = non_empty(params.text.as_deref()).ok_or_else(|| {
                    CliError::InvalidInput(
                        "`text` is required when sending a message to a chat agent (`session_id`)."
                            .to_string(),
                    )
                })?;
                Ok(SendTarget::ChatSession {
                    session_id: session_id.to_string(),
                    text: text.to_string(),
                    now,
                })
            }
        }
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn append_environment(args: &mut Vec<String>, environment: Option<&str>) {
    if let Some(env) = non_empty(environment) {
        args.push("--environment".to_string());
        args.push(env.to_string());
    }
}

pub fn build_status_args(environment: Option<&str>) -> Vec<String> {
    let mut args = vec!["status".to_string(), "--json".to_string()];
    append_environment(&mut args, environment);
    args
}

pub fn build_host_list_args(include_wsl: bool) -> Vec<String> {
    let mut args = vec!["host".to_string(), "list".to_string(), "--json".to_string()];
    if include_wsl {
        args.push("--include-wsl".to_string());
    }
    args
}

pub fn build_repo_list_args(environment: Option<&str>) -> Vec<String> {
    let mut args = vec!["repo".to_string(), "list".to_string(), "--json".to_string()];
    append_environment(&mut args, environment);
    args
}

pub fn build_worktree_list_args(
    repo: Option<&str>,
    limit: Option<u32>,
    environment: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "worktree".to_string(),
        "list".to_string(),
        "--json".to_string(),
    ];
    if let Some(repo) = non_empty(repo) {
        args.push("--repo".to_string());
        args.push(repo.to_string());
    }
    if let Some(limit) = limit {
        args.push("--limit".to_string());
        args.push(limit.to_string());
    }
    append_environment(&mut args, environment);
    args
}

pub fn build_worktree_create_args(params: &CreateWorktreeParams) -> Result<Vec<String>, CliError> {
    let name = non_empty(Some(&params.name)).ok_or_else(|| {
        CliError::InvalidInput("`name` must be a non-empty worktree name.".to_string())
    })?;

    if non_empty(params.effort.as_deref()).is_some() && non_empty(params.model.as_deref()).is_none()
    {
        return Err(CliError::InvalidInput(
            "`effort` requires `model` to also be specified.".to_string(),
        ));
    }

    if let Some(surface) = non_empty(params.surface.as_deref())
        && !matches!(surface, "chat" | "terminal")
    {
        return Err(CliError::InvalidInput(
            "`surface` must be either `chat` or `terminal`.".to_string(),
        ));
    }

    if let Some(setup) = non_empty(params.setup.as_deref())
        && !matches!(setup, "run" | "skip" | "inherit")
    {
        return Err(CliError::InvalidInput(
            "`setup` must be one of `run`, `skip`, or `inherit`.".to_string(),
        ));
    }

    let mut args = vec![
        "worktree".to_string(),
        "create".to_string(),
        "--name".to_string(),
        name.to_string(),
        "--json".to_string(),
    ];

    if let Some(repo) = non_empty(params.repo.as_deref()) {
        args.push("--repo".to_string());
        args.push(repo.to_string());
    }
    if let Some(project) = non_empty(params.project.as_deref()) {
        args.push("--project".to_string());
        args.push(project.to_string());
    }
    if let Some(host) = non_empty(params.host.as_deref()) {
        args.push("--host".to_string());
        args.push(host.to_string());
    }
    if let Some(base_branch) = non_empty(params.base_branch.as_deref()) {
        args.push("--base-branch".to_string());
        args.push(base_branch.to_string());
    }
    if let Some(branch) = non_empty(params.branch.as_deref()) {
        args.push("--branch".to_string());
        args.push(branch.to_string());
    }
    if let Some(agent) = non_empty(params.agent.as_deref()) {
        args.push("--agent".to_string());
        args.push(agent.to_string());
    }
    if let Some(prompt) = non_empty(params.prompt.as_deref()) {
        args.push("--prompt".to_string());
        args.push(prompt.to_string());
    }
    if let Some(model) = non_empty(params.model.as_deref()) {
        args.push("--model".to_string());
        args.push(model.to_string());
    }
    if let Some(effort) = non_empty(params.effort.as_deref()) {
        args.push("--effort".to_string());
        args.push(effort.to_string());
    }
    if let Some(surface) = non_empty(params.surface.as_deref()) {
        args.push("--surface".to_string());
        args.push(surface.to_string());
    }
    if let Some(setup) = non_empty(params.setup.as_deref()) {
        args.push("--setup".to_string());
        args.push(setup.to_string());
    }
    if params.no_parent.unwrap_or(false) {
        args.push("--no-parent".to_string());
    }
    if params.activate.unwrap_or(false) {
        args.push("--activate".to_string());
    }
    append_environment(&mut args, params.environment.as_deref());
    Ok(args)
}

pub fn build_terminal_list_args(
    worktree: Option<&str>,
    limit: Option<u32>,
    include_visual_layouts: bool,
    environment: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "terminal".to_string(),
        "list".to_string(),
        "--json".to_string(),
    ];
    if let Some(worktree) = non_empty(worktree) {
        args.push("--worktree".to_string());
        args.push(worktree.to_string());
    }
    if let Some(limit) = limit {
        args.push("--limit".to_string());
        args.push(limit.to_string());
    }
    if include_visual_layouts {
        args.push("--include-visual-layouts".to_string());
    }
    append_environment(&mut args, environment);
    args
}

pub fn build_agent_list_args(
    worktree: Option<&str>,
    state: Option<&str>,
    environment: Option<&str>,
) -> Result<Vec<String>, CliError> {
    if let Some(state) = non_empty(state)
        && !matches!(state, "working" | "blocked" | "waiting" | "done")
    {
        return Err(CliError::InvalidInput(
            "`state` must be one of `working`, `blocked`, `waiting`, or `done`.".to_string(),
        ));
    }

    let mut args = vec![
        "agent".to_string(),
        "list".to_string(),
        "--json".to_string(),
    ];
    if let Some(worktree) = non_empty(worktree) {
        args.push("--worktree".to_string());
        args.push(worktree.to_string());
    }
    if let Some(state) = non_empty(state) {
        args.push("--state".to_string());
        args.push(state.to_string());
    }
    append_environment(&mut args, environment);
    Ok(args)
}

pub fn build_send_to_agent_args(params: &SendToAgentParams) -> Result<Vec<String>, CliError> {
    let target = SendTarget::parse(params)?;
    let mut args = match target {
        SendTarget::Terminal {
            handle,
            text,
            enter,
            interrupt,
        } => {
            let mut v = vec![
                "terminal".to_string(),
                "send".to_string(),
                "--terminal".to_string(),
                handle,
                "--json".to_string(),
            ];
            if let Some(text) = text {
                v.push("--text".to_string());
                v.push(text);
            }
            if enter {
                v.push("--enter".to_string());
            }
            if interrupt {
                v.push("--interrupt".to_string());
            }
            v
        }
        SendTarget::ChatSession {
            session_id,
            text,
            now,
        } => {
            let mut v = vec![
                "agent".to_string(),
                "send".to_string(),
                session_id,
                text,
                "--json".to_string(),
            ];
            if now {
                v.push("--now".to_string());
            }
            v
        }
    };
    append_environment(&mut args, params.environment.as_deref());
    Ok(args)
}

pub fn build_terminal_read_args(
    terminal: Option<&str>,
    cursor: Option<u64>,
    limit: Option<u32>,
    screen: bool,
    environment: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "terminal".to_string(),
        "read".to_string(),
        "--json".to_string(),
    ];
    if let Some(terminal) = non_empty(terminal) {
        args.push("--terminal".to_string());
        args.push(terminal.to_string());
    }
    if let Some(cursor) = cursor {
        args.push("--cursor".to_string());
        args.push(cursor.to_string());
    }
    if let Some(limit) = limit {
        args.push("--limit".to_string());
        args.push(limit.to_string());
    }
    if screen {
        args.push("--screen".to_string());
    }
    append_environment(&mut args, environment);
    args
}

pub fn build_agent_read_args(
    session_id: &str,
    limit: Option<u32>,
    environment: Option<&str>,
) -> Result<Vec<String>, CliError> {
    let session_id = non_empty(Some(session_id)).ok_or_else(|| {
        CliError::InvalidInput("`session_id` must be a non-empty Orca session ID.".to_string())
    })?;
    if let Some(limit) = limit
        && !(1..=100).contains(&limit)
    {
        return Err(CliError::InvalidInput(
            "`limit` must be between 1 and 100.".to_string(),
        ));
    }

    let mut args = vec![
        "agent".to_string(),
        "read".to_string(),
        session_id.to_string(),
        "--json".to_string(),
    ];
    if let Some(limit) = limit {
        args.push("--limit".to_string());
        args.push(limit.to_string());
    }
    append_environment(&mut args, environment);
    Ok(args)
}

/// Safe subprocess runner for the Orca CLI.
///
/// Always executes the resolved binary directly via `tokio::process::Command` with
/// argument slices (never invoking a shell) and enforces explicit execution timeouts.
#[derive(Debug, Clone)]
pub struct OrcaCli {
    binary: String,
    default_timeout: Duration,
    read_only: bool,
}

impl OrcaCli {
    pub fn new(binary: String, default_timeout: Duration) -> Self {
        Self {
            binary,
            default_timeout,
            read_only: false,
        }
    }

    /// Enables or disables read-only mode, in which tools that change Orca state are refused.
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn from_env(default_timeout: Duration) -> Self {
        Self::new(default_binary(), default_timeout)
    }

    pub fn binary(&self) -> &str {
        &self.binary
    }

    /// Runs the Orca CLI with the given argument slice and returns parsed JSON output.
    pub async fn run_json(
        &self,
        args: &[String],
        timeout_override: Option<Duration>,
    ) -> Result<Value, CliError> {
        let timeout = timeout_override.unwrap_or(self.default_timeout);
        let subcommand = format_subcommand_label(args);
        let started = Instant::now();

        let child = Command::new(&self.binary)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|err| {
                if err.kind() == ErrorKind::NotFound {
                    CliError::BinaryNotFound {
                        binary: self.binary.clone(),
                    }
                } else {
                    CliError::SpawnFailed {
                        binary: self.binary.clone(),
                        source: err,
                    }
                }
            })?;

        let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
            Ok(Ok(output)) => output,
            Ok(Err(source)) => {
                return Err(CliError::SpawnFailed {
                    binary: self.binary.clone(),
                    source,
                });
            }
            Err(_) => {
                tracing::warn!(
                    subcommand = %subcommand,
                    timeout_secs = timeout.as_secs(),
                    "orca cli command timed out"
                );
                return Err(CliError::Timeout {
                    subcommand,
                    timeout_secs: timeout.as_secs(),
                });
            }
        };

        let elapsed_ms = started.elapsed().as_millis();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        tracing::debug!(
            subcommand = %subcommand,
            success = output.status.success(),
            exit_code = ?output.status.code(),
            elapsed_ms = %elapsed_ms,
            "orca cli command finished"
        );

        let parsed_stdout = (!stdout.is_empty())
            .then(|| serde_json::from_str::<Value>(&stdout).ok())
            .flatten();

        if !output.status.success() {
            let combined_text = if !stderr.is_empty() {
                stderr.clone()
            } else {
                stdout.clone()
            };

            if looks_like_runtime_not_running(&combined_text) {
                return Err(CliError::RuntimeNotRunning {
                    details: combined_text,
                });
            }

            let message = extract_error_message(parsed_stdout.as_ref(), &stderr, &stdout);
            return Err(CliError::CommandFailed {
                subcommand,
                exit_code: output.status.code(),
                message,
                details: parsed_stdout,
            });
        }

        if let Some(json_val) = parsed_stdout {
            // Some Orca CLI responses exit 0 or non-zero with `{"ok": false, ...}`.
            if json_val.get("ok").and_then(Value::as_bool) == Some(false) {
                let message = extract_error_message(Some(&json_val), &stderr, &stdout);
                if looks_like_runtime_not_running(&message) {
                    return Err(CliError::RuntimeNotRunning { details: message });
                }
                return Err(CliError::CommandFailed {
                    subcommand,
                    exit_code: output.status.code(),
                    message,
                    details: Some(json_val),
                });
            }
            return Ok(json_val);
        }

        // Fallback if a command succeeded with plain text instead of JSON.
        Ok(json!({
            "ok": true,
            "output": stdout,
        }))
    }
}

/// Extracts only the non-flag leading subcommand tokens for safe logging (never logs prompt payloads).
fn format_subcommand_label(args: &[String]) -> String {
    let parts: Vec<&str> = args
        .iter()
        .take_while(|a| !a.starts_with('-'))
        .take(2)
        .map(String::as_str)
        .collect();
    if parts.is_empty() {
        "orca".to_string()
    } else {
        parts.join(" ")
    }
}

fn extract_error_message(parsed: Option<&Value>, stderr: &str, stdout: &str) -> String {
    if let Some(val) = parsed {
        if let Some(msg) = val
            .get("error")
            .and_then(|e| e.get("message").or(Some(e)))
            .and_then(Value::as_str)
        {
            return msg.to_string();
        }
        if let Some(msg) = val.get("message").and_then(Value::as_str) {
            return msg.to_string();
        }
    }
    if !stderr.is_empty() {
        return stderr.to_string();
    }
    if !stdout.is_empty() {
        return stdout.to_string();
    }
    "Unknown Orca CLI error".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_binary_by_os_and_override() {
        assert_eq!(resolve_binary_with_env(None, false), "orca");
        assert_eq!(resolve_binary_with_env(None, true), "orca-ide");
        assert_eq!(resolve_binary_with_env(Some("  "), true), "orca-ide");
        assert_eq!(
            resolve_binary_with_env(Some("/custom/bin/orca"), true),
            "/custom/bin/orca"
        );
    }

    #[test]
    fn builds_status_and_host_args() {
        assert_eq!(build_status_args(None), vec!["status", "--json"]);
        assert_eq!(
            build_status_args(Some("Mac Mini")),
            vec!["status", "--json", "--environment", "Mac Mini"]
        );
        assert_eq!(build_host_list_args(false), vec!["host", "list", "--json"]);
        assert_eq!(
            build_host_list_args(true),
            vec!["host", "list", "--json", "--include-wsl"]
        );
    }

    #[test]
    fn validates_worktree_create_args() {
        let missing_model = CreateWorktreeParams {
            name: "feat-x".to_string(),
            repo: Some("name:demo".to_string()),
            project: None,
            host: None,
            base_branch: None,
            branch: None,
            agent: Some("codex".to_string()),
            prompt: Some("Fix bug".to_string()),
            model: None,
            effort: Some("high".to_string()),
            surface: None,
            setup: None,
            no_parent: None,
            activate: None,
            environment: None,
        };
        assert!(build_worktree_create_args(&missing_model).is_err());

        let valid = CreateWorktreeParams {
            model: Some("gpt-5".to_string()),
            environment: Some("Mac Mini".to_string()),
            no_parent: Some(true),
            ..missing_model
        };
        let args = build_worktree_create_args(&valid).unwrap();
        assert_eq!(
            args,
            vec![
                "worktree",
                "create",
                "--name",
                "feat-x",
                "--json",
                "--repo",
                "name:demo",
                "--agent",
                "codex",
                "--prompt",
                "Fix bug",
                "--model",
                "gpt-5",
                "--effort",
                "high",
                "--no-parent",
                "--environment",
                "Mac Mini",
            ]
        );
    }

    #[test]
    fn validates_send_to_agent_exclusivity() {
        let both = SendToAgentParams {
            terminal: Some("term_1".to_string()),
            session_id: Some("orca_session_id:123".to_string()),
            text: Some("hi".to_string()),
            enter: None,
            interrupt: None,
            now: None,
            environment: None,
        };
        assert!(build_send_to_agent_args(&both).is_err());

        let neither = SendToAgentParams {
            terminal: None,
            session_id: None,
            text: Some("hi".to_string()),
            enter: None,
            interrupt: None,
            now: None,
            environment: None,
        };
        assert!(build_send_to_agent_args(&neither).is_err());

        let term_ok = SendToAgentParams {
            terminal: Some("term_1".to_string()),
            session_id: None,
            text: Some("cargo test".to_string()),
            enter: None,
            interrupt: None,
            now: None,
            environment: Some("local".to_string()),
        };
        assert_eq!(
            build_send_to_agent_args(&term_ok).unwrap(),
            vec![
                "terminal",
                "send",
                "--terminal",
                "term_1",
                "--json",
                "--text",
                "cargo test",
                "--enter",
                "--environment",
                "local",
            ]
        );

        let chat_ok = SendToAgentParams {
            terminal: None,
            session_id: Some("orca_session_id:abc".to_string()),
            text: Some("Run tests".to_string()),
            enter: None,
            interrupt: None,
            now: Some(true),
            environment: None,
        };
        assert_eq!(
            build_send_to_agent_args(&chat_ok).unwrap(),
            vec![
                "agent",
                "send",
                "orca_session_id:abc",
                "Run tests",
                "--json",
                "--now",
            ]
        );
    }

    #[test]
    fn detects_runtime_offline_messages() {
        assert!(looks_like_runtime_not_running(
            "Orca runtime is not running. Run `orca open` first."
        ));
        assert!(looks_like_runtime_not_running(
            "connect ECONNREFUSED 127.0.0.1:6768"
        ));
        assert!(!looks_like_runtime_not_running("worktree already exists"));
    }

    #[tokio::test]
    async fn reports_missing_binary_cleanly() {
        let cli = OrcaCli::new(
            "/nonexistent/path/to/orca-definitely-missing".to_string(),
            Duration::from_secs(5),
        );
        let err = cli
            .run_json(&build_status_args(None), None)
            .await
            .unwrap_err();
        assert!(matches!(err, CliError::BinaryNotFound { .. }));
        let payload = err.to_error_payload();
        assert_eq!(payload["error"], "cli_not_found");
    }

    #[tokio::test]
    async fn enforces_execution_timeout() {
        let cli = OrcaCli::new("sleep".to_string(), Duration::from_millis(100));
        let args = vec!["5".to_string()];
        let err = cli.run_json(&args, None).await.unwrap_err();
        assert!(matches!(err, CliError::Timeout { .. }));
    }
}
