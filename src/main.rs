use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use orca_mcp::auth::BearerToken;
use orca_mcp::cli::{DEFAULT_CLI_TIMEOUT_SECS, OrcaCli};
use orca_mcp::http::serve_http;
use orca_mcp::server::OrcaMcpServer;
use rmcp::{ServiceExt, transport::stdio};
use tracing_subscriber::EnvFilter;

/// Open-source MCP server bridging Grok Bot and local/remote Orca runtimes.
#[derive(Debug, Parser)]
#[command(name = "orca-mcp", version, about)]
struct Args {
    /// Run using stdio transport instead of Streamable HTTP (for local MCP clients and testing).
    #[arg(long)]
    stdio: bool,

    /// Bind host address for Streamable HTTP mode.
    #[arg(long, env = "HOST", default_value = "127.0.0.1")]
    host: IpAddr,

    /// Bind port for Streamable HTTP mode.
    #[arg(long, env = "PORT", default_value_t = 8787)]
    port: u16,

    /// Default timeout in seconds for each Orca CLI invocation.
    #[arg(long, env = "ORCA_TIMEOUT_SECS", default_value_t = DEFAULT_CLI_TIMEOUT_SECS)]
    timeout_secs: u64,

    /// Optional comma-separated list of allowed HTTP Host headers (for example, your tunnel hostname).
    #[arg(long, env = "ORCA_ALLOWED_HOSTS", value_delimiter = ',')]
    allowed_hosts: Vec<String>,

    /// Expose only read tools: hide and refuse `orca_create_worktree` and `orca_send_to_agent`.
    #[arg(long, env = "ORCA_READ_ONLY")]
    read_only: bool,
}

#[tokio::main]
async fn main() -> ExitCode {
    let args = Args::parse();
    init_tracing(args.stdio);

    let cli = OrcaCli::from_env(Duration::from_secs(args.timeout_secs.max(1)))
        .with_read_only(args.read_only);
    tracing::info!(
        binary = %cli.binary(),
        transport = if args.stdio { "stdio" } else { "streamable-http" },
        read_only = args.read_only,
        "starting orca-mcp"
    );

    if args.stdio {
        let server = OrcaMcpServer::new(cli);
        match server.serve(stdio()).await {
            Ok(running) => {
                if let Err(err) = running.waiting().await {
                    tracing::error!(error = %err, "stdio server terminated with error");
                    return ExitCode::FAILURE;
                }
                ExitCode::SUCCESS
            }
            Err(err) => {
                tracing::error!(error = %err, "failed to start stdio MCP server");
                ExitCode::FAILURE
            }
        }
    } else {
        let token = match BearerToken::from_env() {
            Ok(token) => Arc::new(token),
            Err(err) => {
                tracing::error!("{err}");
                return ExitCode::FAILURE;
            }
        };

        let allowed_hosts: Vec<String> = args
            .allowed_hosts
            .into_iter()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .collect();
        if allowed_hosts.is_empty() {
            tracing::warn!(
                "no --allowed-hosts set: the Host header is not validated. Set it to your tunnel hostname when exposing orca-mcp publicly."
            );
        }

        let addr = SocketAddr::new(args.host, args.port);
        if let Err(err) = serve_http(addr, cli, token, allowed_hosts).await {
            tracing::error!(error = %err, "HTTP server exited with error");
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }
}

fn init_tracing(is_stdio: bool) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("orca_mcp=info,warn"));

    // Always write logs to stderr so stdio MCP JSON-RPC frames on stdout are never corrupted.
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr);

    if is_stdio {
        builder.with_ansi(false).init();
    } else {
        builder.init();
    }
}
