use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use orca_mcp::auth::BearerToken;
use orca_mcp::cli::OrcaCli;
use orca_mcp::http::build_router;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;

#[cfg(unix)]
fn create_fake_orca_script(dir: &Path, script_body: &str) -> String {
    use std::os::unix::fs::PermissionsExt;

    let path = dir.join("fake-orca");
    fs::write(&path, script_body).expect("write fake orca script");
    let mut perms = fs::metadata(&path).expect("metadata").permissions();
    perms.set_mode(0o755);
    fs::set_permissions(&path, perms).expect("chmod +x");
    path.to_string_lossy().into_owned()
}

fn build_test_app(binary: String, token: &str) -> axum::Router {
    let cli = OrcaCli::new(binary, Duration::from_secs(5));
    let expected = Arc::new(BearerToken::parse(token).unwrap());
    build_router(cli, expected, Vec::new(), CancellationToken::new())
}

async fn read_body_text(resp: axum::response::Response) -> String {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Extracts the first JSON-RPC payload whether the server responds with `application/json`
/// or `text/event-stream` (`data: {...}`).
fn parse_mcp_json_response(body: &str) -> Value {
    let trimmed = body.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        return v;
    }
    for line in trimmed.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            let payload = data.trim();
            if !payload.is_empty()
                && let Ok(v) = serde_json::from_str::<Value>(payload)
            {
                return v;
            }
        }
    }
    panic!("could not parse MCP JSON response from body: {body}");
}

#[tokio::test]
async fn health_endpoint_is_unauthenticated_and_ok() {
    let app = build_test_app("orca".to_string(), "test-secret-token");

    let response = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_str(&read_body_text(response).await).unwrap();
    assert_eq!(body["status"], "ok");
    assert_eq!(body["service"], "orca-mcp");
}

#[tokio::test]
async fn mcp_endpoint_rejects_missing_or_invalid_bearer_token() {
    let app = build_test_app("orca".to_string(), "super-secret-token");

    // 1. Missing Authorization header
    let resp_missing = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_missing.status(), StatusCode::UNAUTHORIZED);
    assert!(
        resp_missing
            .headers()
            .contains_key(header::WWW_AUTHENTICATE)
    );

    // 2. Wrong Bearer token
    let resp_wrong = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::AUTHORIZATION, "Bearer wrong-token")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp_wrong.status(), StatusCode::UNAUTHORIZED);
}

#[cfg(unix)]
#[tokio::test]
async fn mcp_http_session_lists_tools_and_executes_cli_calls() {
    let temp = TempDir::new().unwrap();
    let fake_bin = create_fake_orca_script(
        temp.path(),
        r#"#!/bin/sh
if [ "$1" = "status" ]; then
  echo '{"ok":true,"result":{"graph":{"state":"ready"},"runtime":{"connected":true}}}'
  exit 0
fi
if [ "$1" = "host" ] && [ "$2" = "list" ]; then
  echo '{"ok":true,"result":{"hosts":[{"kind":"local","id":"local","name":"this machine"}]}}'
  exit 0
fi
echo "Orca runtime is not running. Run \`orca open\` first." >&2
exit 1
"#,
    );

    let token = "integration-test-token-42";
    let app = build_test_app(fake_bin, token);

    // 1. Initialize MCP session
    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "integration-test", "version": "0.1.0" }
        }
    });
    let init_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:8787")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from(init_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(init_resp.status(), StatusCode::OK);
    let session_id = init_resp
        .headers()
        .get("mcp-session-id")
        .expect("mcp-session-id header")
        .to_str()
        .unwrap()
        .to_string();

    // 2. Send notifications/initialized
    let initialized_payload = json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    let notif_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:8787")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("mcp-session-id", &session_id)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from(initialized_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(notif_resp.status().is_success());

    // 3. Call tools/list
    let list_payload = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });
    let list_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:8787")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("mcp-session-id", &session_id)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from(list_payload.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json = parse_mcp_json_response(&read_body_text(list_resp).await);
    let tool_names: HashSet<String> = list_json["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for expected_tool in [
        "orca_status",
        "orca_list_hosts",
        "orca_list_repos",
        "orca_list_worktrees",
        "orca_create_worktree",
        "orca_list_terminals",
        "orca_list_agents",
        "orca_send_to_agent",
        "orca_read_terminal",
        "orca_read_agent",
    ] {
        assert!(
            tool_names.contains(expected_tool),
            "missing tool {expected_tool}"
        );
    }

    // 4. Call orca_status (succeeds)
    let status_call = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "orca_status",
            "arguments": {}
        }
    });
    let status_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:8787")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("mcp-session-id", &session_id)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from(status_call.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_resp.status(), StatusCode::OK);
    let status_json = parse_mcp_json_response(&read_body_text(status_resp).await);
    assert_eq!(status_json["result"]["isError"], json!(false));
    let content_text = status_json["result"]["content"][0]["text"]
        .as_str()
        .unwrap();
    let parsed_content: Value = serde_json::from_str(content_text).unwrap();
    assert_eq!(parsed_content["result"]["graph"]["state"], "ready");

    // 5. Call orca_list_worktrees (triggers runtime_not_running error in fake script)
    let err_call = json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "orca_list_worktrees",
            "arguments": {}
        }
    });
    let err_resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/mcp")
                .header(header::HOST, "127.0.0.1:8787")
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header("mcp-session-id", &session_id)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ACCEPT, "application/json, text/event-stream")
                .body(Body::from(err_call.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(err_resp.status(), StatusCode::OK);
    let err_json = parse_mcp_json_response(&read_body_text(err_resp).await);
    assert_eq!(err_json["result"]["isError"], json!(true));
    let err_text = err_json["result"]["content"][0]["text"].as_str().unwrap();
    let parsed_err: Value = serde_json::from_str(err_text).unwrap();
    assert_eq!(parsed_err["error"], "runtime_not_running");
}

async fn post_mcp(
    app: &axum::Router,
    token: &str,
    session_id: Option<&str>,
    payload: Value,
) -> axum::response::Response {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header(header::HOST, "127.0.0.1:8787")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream");
    if let Some(session_id) = session_id {
        builder = builder.header("mcp-session-id", session_id);
    }
    let request = builder.body(Body::from(payload.to_string())).unwrap();
    app.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn read_only_mode_hides_write_tools_from_tools_list() {
    let token = "read-only-test-token";
    let cli = OrcaCli::new("orca-missing-binary".to_string(), Duration::from_secs(5));
    let cli = cli.with_read_only(true);
    let expected = Arc::new(BearerToken::parse(token).unwrap());
    let app = build_router(cli, expected, Vec::new(), CancellationToken::new());

    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "integration-test", "version": "0.1.0" }
        }
    });
    let init_resp = post_mcp(&app, token, None, init).await;
    assert_eq!(init_resp.status(), StatusCode::OK);
    let session_id = init_resp
        .headers()
        .get("mcp-session-id")
        .expect("mcp-session-id header")
        .to_str()
        .unwrap()
        .to_string();

    let initialized = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let notif_resp = post_mcp(&app, token, Some(&session_id), initialized).await;
    assert!(notif_resp.status().is_success());

    let list = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} });
    let list_resp = post_mcp(&app, token, Some(&session_id), list).await;
    assert_eq!(list_resp.status(), StatusCode::OK);
    let list_json = parse_mcp_json_response(&read_body_text(list_resp).await);
    let tool_names: HashSet<String> = list_json["result"]["tools"]
        .as_array()
        .expect("tools array")
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(tool_names.len(), 8);
    assert!(!tool_names.contains("orca_create_worktree"));
    assert!(!tool_names.contains("orca_send_to_agent"));
}

#[test]
fn plugin_manifests_and_skill_are_valid_and_consistent() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));

    // Validate .cursor-plugin/plugin.json
    let plugin_path = manifest_dir.join(".cursor-plugin/plugin.json");
    let plugin_raw = fs::read_to_string(&plugin_path).expect("read .cursor-plugin/plugin.json");
    let plugin: Value = serde_json::from_str(&plugin_raw).expect("valid plugin.json");

    let name = plugin["name"].as_str().expect("plugin name");
    assert_eq!(name, "orca-connector");
    assert!(
        name.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
    );

    let logo = plugin["logo"].as_str().expect("logo relative path");
    assert!(!logo.starts_with('/'));
    assert!(!logo.contains(".."));
    assert!(
        manifest_dir.join(logo).is_file(),
        "logo file {logo} must exist"
    );

    let var_props = plugin["variables"]["properties"]
        .as_object()
        .expect("variables.properties object");
    let declared_vars: HashSet<&str> = var_props.keys().map(String::as_str).collect();
    assert!(declared_vars.contains("ORCA_MCP_URL"));
    assert!(declared_vars.contains("ORCA_MCP_TOKEN"));

    // Validate mcp.json placeholders match declared plugin variables
    let mcp_path = manifest_dir.join("mcp.json");
    let mcp_raw = fs::read_to_string(&mcp_path).expect("read mcp.json");
    let mcp: Value = serde_json::from_str(&mcp_raw).expect("valid mcp.json");
    let server_cfg = &mcp["mcpServers"]["orca"];
    assert_eq!(server_cfg["url"], "${ORCA_MCP_URL}");
    assert_eq!(
        server_cfg["headers"]["Authorization"],
        "Bearer ${ORCA_MCP_TOKEN}"
    );

    // Extract every `${VAR}` in mcp.json and verify it is declared in plugin.json
    let mut rest = mcp_raw.as_str();
    let mut found_vars = HashSet::new();
    while let Some(start) = rest.find("${") {
        let after = &rest[start + 2..];
        let end = after.find('}').expect("closing brace for placeholder");
        found_vars.insert(&after[..end]);
        rest = &after[end + 1..];
    }
    assert!(!found_vars.is_empty());
    for var in found_vars {
        assert!(
            declared_vars.contains(var),
            "placeholder ${{{var}}} in mcp.json is missing from plugin.json variables"
        );
    }

    // Validate skills/orca/SKILL.md frontmatter
    let skill_raw =
        fs::read_to_string(manifest_dir.join("skills/orca/SKILL.md")).expect("read SKILL.md");
    assert!(skill_raw.starts_with("---\n"));
    let frontmatter = skill_raw
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .expect("valid YAML frontmatter delimiters")
        .0;
    assert!(frontmatter.contains("name: orca"));
    assert!(frontmatter.contains("description:"));
}
