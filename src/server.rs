use std::time::Duration;

use rmcp::{
    ErrorData as McpError, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use crate::cli::{
    CliError, CreateWorktreeParams, OrcaCli, SendToAgentParams, WORKTREE_CREATE_TIMEOUT_SECS,
    build_agent_list_args, build_agent_read_args, build_host_list_args, build_repo_list_args,
    build_send_to_agent_args, build_status_args, build_terminal_list_args,
    build_terminal_read_args, build_worktree_create_args, build_worktree_list_args,
};

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct EnvironmentParams {
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListHostsParams {
    /// Include Windows Subsystem for Linux (WSL) hosts when available.
    #[serde(default)]
    pub include_wsl: Option<bool>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListWorktreesParams {
    /// Filter worktrees by repository selector (e.g., `name:my-repo` or `id:<repoId>`).
    #[serde(default)]
    pub repo: Option<String>,
    /// Maximum number of worktrees to return.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListTerminalsParams {
    /// Scope terminals to a worktree selector (e.g., `active`, `path:/abs/path`, `branch:main`).
    #[serde(default)]
    pub worktree: Option<String>,
    /// Maximum number of terminals to return.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Include tab and pane visual layout topology in the JSON response.
    #[serde(default)]
    pub include_visual_layouts: Option<bool>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ListAgentsParams {
    /// Scope agents to a worktree selector (e.g., `active`, `path:/abs/path`).
    #[serde(default)]
    pub worktree: Option<String>,
    /// Optional agent state filter: `working`, `blocked`, `waiting`, or `done`.
    #[serde(default)]
    pub state: Option<String>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct ReadTerminalParams {
    /// Terminal handle (e.g., `term_123` from `orca_list_terminals`). Defaults to the active terminal.
    #[serde(default)]
    pub terminal: Option<String>,
    /// Byte/line cursor from a previous `orca_read_terminal` response to fetch incremental output.
    #[serde(default)]
    pub cursor: Option<u64>,
    /// Maximum output bytes/entries to return.
    #[serde(default)]
    pub limit: Option<u32>,
    /// Return the rendered terminal screen instead of raw accumulated stream output (recommended for TUIs and prompts).
    #[serde(default)]
    pub screen: Option<bool>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ReadAgentParams {
    /// Orca agent session ID (e.g., `orca_session_id:...` from `orca_list_agents`).
    pub session_id: String,
    /// Number of newest conversation entries to return (1-100, default 20).
    #[serde(default)]
    pub limit: Option<u32>,
    /// Saved remote Orca environment name or ID (from `orca_list_hosts`). Defaults to local.
    #[serde(default)]
    pub environment: Option<String>,
}

/// Tools that change Orca state. They are hidden and refused in read-only mode.
pub const WRITE_TOOLS: [&str; 2] = ["orca_create_worktree", "orca_send_to_agent"];

/// MCP server exposing Orca CLI operations as structured tools.
#[derive(Clone)]
pub struct OrcaMcpServer {
    cli: OrcaCli,
    tool_router: ToolRouter<Self>,
}

fn format_cli_result(result: Result<Value, CliError>) -> Result<CallToolResult, McpError> {
    match result {
        Ok(value) => {
            let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
            Ok(CallToolResult::success(vec![ContentBlock::text(pretty)]))
        }
        Err(err) => {
            let payload = err.to_error_payload();
            let pretty =
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
            Ok(CallToolResult::error(vec![ContentBlock::text(pretty)]))
        }
    }
}

#[tool_router]
impl OrcaMcpServer {
    pub fn new(cli: OrcaCli) -> Self {
        let mut tool_router = Self::tool_router();
        if cli.is_read_only() {
            for name in WRITE_TOOLS {
                tool_router.remove_route(name);
            }
        }
        Self { cli, tool_router }
    }

    fn read_only_error(tool: &str) -> Result<CallToolResult, McpError> {
        format_cli_result(Err(CliError::ReadOnly {
            tool: tool.to_string(),
        }))
    }

    pub fn tool_names(&self) -> Vec<String> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(|t| t.name.into_owned())
            .collect()
    }

    #[tool(
        name = "orca_status",
        description = "Check Orca app, runtime, and workspace graph readiness. Call this first before running other Orca tools.",
        annotations(
            title = "Orca Runtime Status",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_status(
        &self,
        Parameters(params): Parameters<EnvironmentParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_status_args(params.environment.as_deref());
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_list_hosts",
        description = "List targetable Orca hosts: this local machine, saved SSH targets, and paired Remote Orca Servers along with their exact environment/host selectors.",
        annotations(
            title = "List Orca Hosts",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_list_hosts(
        &self,
        Parameters(params): Parameters<ListHostsParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_host_list_args(params.include_wsl.unwrap_or(false));
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_list_repos",
        description = "List Git repositories registered in Orca along with their IDs, paths, and display names.",
        annotations(
            title = "List Orca Repositories",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_list_repos(
        &self,
        Parameters(params): Parameters<EnvironmentParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_repo_list_args(params.environment.as_deref());
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_list_worktrees",
        description = "List Orca-managed Git worktrees, optionally filtered by repository selector or targeted at a remote environment.",
        annotations(
            title = "List Orca Worktrees",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_list_worktrees(
        &self,
        Parameters(params): Parameters<ListWorktreesParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_worktree_list_args(
            params.repo.as_deref(),
            params.limit,
            params.environment.as_deref(),
        );
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_create_worktree",
        description = "Create a new Orca-managed Git worktree in a repository, optionally launching an AI coding agent (such as claude or codex) with an initial prompt.",
        annotations(
            title = "Create Orca Worktree",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn orca_create_worktree(
        &self,
        Parameters(params): Parameters<CreateWorktreeParams>,
    ) -> Result<CallToolResult, McpError> {
        if self.cli.is_read_only() {
            return Self::read_only_error("orca_create_worktree");
        }
        let args = match build_worktree_create_args(&params) {
            Ok(args) => args,
            Err(err) => return format_cli_result(Err(err)),
        };
        format_cli_result(
            self.cli
                .run_json(
                    &args,
                    Some(Duration::from_secs(WORKTREE_CREATE_TIMEOUT_SECS)),
                )
                .await,
        )
    }

    #[tool(
        name = "orca_list_terminals",
        description = "List live Orca terminal sessions (shells, dev servers, and terminal agents like Claude Code or Codex) with their terminal handles, worktrees, and previews.",
        annotations(
            title = "List Orca Terminals",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_list_terminals(
        &self,
        Parameters(params): Parameters<ListTerminalsParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_terminal_list_args(
            params.worktree.as_deref(),
            params.limit,
            params.include_visual_layouts.unwrap_or(false),
            params.environment.as_deref(),
        );
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_list_agents",
        description = "List Orca agent sessions (both chat agents and terminal agents) with their Orca session IDs and current states (working, blocked, waiting, done).",
        annotations(
            title = "List Orca Agents",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_list_agents(
        &self,
        Parameters(params): Parameters<ListAgentsParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = match build_agent_list_args(
            params.worktree.as_deref(),
            params.state.as_deref(),
            params.environment.as_deref(),
        ) {
            Ok(args) => args,
            Err(err) => return format_cli_result(Err(err)),
        };
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_send_to_agent",
        description = "Send an instruction or input to a running Orca terminal (`terminal` handle) or chat agent (`session_id`). Supports submitting with Enter, sending Ctrl+C (`interrupt`) to terminals, or steering a busy chat (`now`).",
        annotations(
            title = "Send Input to Orca Agent or Terminal",
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn orca_send_to_agent(
        &self,
        Parameters(params): Parameters<SendToAgentParams>,
    ) -> Result<CallToolResult, McpError> {
        if self.cli.is_read_only() {
            return Self::read_only_error("orca_send_to_agent");
        }
        let args = match build_send_to_agent_args(&params) {
            Ok(args) => args,
            Err(err) => return format_cli_result(Err(err)),
        };
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_read_terminal",
        description = "Read recent output or the rendered screen (`screen: true`) from an Orca terminal handle.",
        annotations(
            title = "Read Orca Terminal Output",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_read_terminal(
        &self,
        Parameters(params): Parameters<ReadTerminalParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = build_terminal_read_args(
            params.terminal.as_deref(),
            params.cursor,
            params.limit,
            params.screen.unwrap_or(false),
            params.environment.as_deref(),
        );
        format_cli_result(self.cli.run_json(&args, None).await)
    }

    #[tool(
        name = "orca_read_agent",
        description = "Read structured conversation history from an Orca chat or terminal agent by its `session_id` (works even while the agent is idle or asleep).",
        annotations(
            title = "Read Orca Agent Transcript",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn orca_read_agent(
        &self,
        Parameters(params): Parameters<ReadAgentParams>,
    ) -> Result<CallToolResult, McpError> {
        let args = match build_agent_read_args(
            &params.session_id,
            params.limit,
            params.environment.as_deref(),
        ) {
            Ok(args) => args,
            Err(err) => return format_cli_result(Err(err)),
        };
        format_cli_result(self.cli.run_json(&args, None).await)
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for OrcaMcpServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                env!("CARGO_PKG_NAME"),
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "Orca MCP Connector: inspect Orca hosts, repositories, worktrees, terminals, and AI coding agents (Claude Code, Codex, etc.), create worktrees, and send or read agent output. Always call `orca_status` first to verify Orca is running.",
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_all_expected_mcp_tools() {
        let server = OrcaMcpServer::new(OrcaCli::new("orca".to_string(), Duration::from_secs(30)));
        let mut names = server.tool_names();
        names.sort();
        assert_eq!(
            names,
            vec![
                "orca_create_worktree",
                "orca_list_agents",
                "orca_list_hosts",
                "orca_list_repos",
                "orca_list_terminals",
                "orca_list_worktrees",
                "orca_read_agent",
                "orca_read_terminal",
                "orca_send_to_agent",
                "orca_status",
            ]
        );
    }

    fn read_only_server() -> OrcaMcpServer {
        let cli = OrcaCli::new("orca-missing-binary".to_string(), Duration::from_secs(5));
        OrcaMcpServer::new(cli.with_read_only(true))
    }

    #[test]
    fn read_only_mode_hides_write_tools() {
        let names = read_only_server().tool_names();
        assert_eq!(names.len(), 8);
        for tool in WRITE_TOOLS {
            assert!(!names.iter().any(|name| name == tool));
        }
    }

    #[tokio::test]
    async fn read_only_mode_refuses_write_calls_without_running_the_cli() {
        let params: SendToAgentParams =
            serde_json::from_value(serde_json::json!({"terminal": "term_1", "text": "ls"}))
                .unwrap();
        let result = read_only_server()
            .orca_send_to_agent(Parameters(params))
            .await
            .unwrap();
        let rendered = serde_json::to_string(&result).unwrap();
        assert!(rendered.contains("read_only"));
        assert!(!rendered.contains("cli_not_found"));
    }
}
