use std::fmt;
use std::sync::Arc;

use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;
use subtle::ConstantTimeEq;
use thiserror::Error;

/// Environment variable holding the required Bearer token for Streamable HTTP mode.
pub const TOKEN_ENV_VAR: &str = "ORCA_MCP_TOKEN";

#[derive(Debug, Error)]
pub enum AuthConfigError {
    #[error(
        "{TOKEN_ENV_VAR} must be set to a non-empty secret token when running in HTTP mode. Generate one with: openssl rand -hex 32"
    )]
    MissingToken,
}

/// Secret Bearer token with redacted `Debug` formatting and constant-time comparison.
#[derive(Clone)]
pub struct BearerToken {
    secret: String,
}

impl fmt::Debug for BearerToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BearerToken([REDACTED])")
    }
}

impl BearerToken {
    /// Creates a `BearerToken` after rejecting empty or whitespace-only values.
    pub fn parse(raw: &str) -> Result<Self, AuthConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(AuthConfigError::MissingToken);
        }
        Ok(Self {
            secret: trimmed.to_string(),
        })
    }

    /// Loads the required token from `ORCA_MCP_TOKEN` (fail closed if missing or blank).
    pub fn from_env() -> Result<Self, AuthConfigError> {
        let raw = std::env::var(TOKEN_ENV_VAR).map_err(|_| AuthConfigError::MissingToken)?;
        Self::parse(&raw)
    }

    /// Validates an HTTP `Authorization` header value in constant time using `subtle::ConstantTimeEq`.
    pub fn verify_authorization_header(&self, header_value: Option<&str>) -> bool {
        let Some(raw) = header_value else {
            return false;
        };
        let Some((scheme, token)) = raw.split_once(' ') else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
            return false;
        }
        bool::from(token.as_bytes().ct_eq(self.secret.as_bytes()))
    }
}

/// Axum middleware enforcing `Authorization: Bearer <ORCA_MCP_TOKEN>` on protected routes.
pub async fn require_bearer_auth(
    State(expected): State<Arc<BearerToken>>,
    req: Request,
    next: Next,
) -> Response {
    let header_value = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    if expected.verify_authorization_header(header_value) {
        return next.run(req).await;
    }

    tracing::warn!(
        method = %req.method(),
        path = %req.uri().path(),
        "rejected unauthorized request to protected MCP endpoint"
    );

    (
        StatusCode::UNAUTHORIZED,
        [(header::WWW_AUTHENTICATE, "Bearer realm=\"orca-mcp\"")],
        Json(json!({
            "error": "unauthorized",
            "message": "Missing or invalid Bearer token",
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_or_whitespace_token() {
        assert!(BearerToken::parse("").is_err());
        assert!(BearerToken::parse("   \n\t ").is_err());
        assert!(BearerToken::parse("secret-123").is_ok());
    }

    #[test]
    fn redacts_token_in_debug_output() {
        let token = BearerToken::parse("super-secret-value").unwrap();
        let formatted = format!("{token:?}");
        assert!(!formatted.contains("super-secret-value"));
        assert!(formatted.contains("REDACTED"));
    }

    #[test]
    fn verifies_bearer_header_in_constant_time() {
        let expected = BearerToken::parse("abc123def456").unwrap();

        assert!(expected.verify_authorization_header(Some("Bearer abc123def456")));
        assert!(expected.verify_authorization_header(Some("bearer abc123def456")));

        assert!(!expected.verify_authorization_header(None));
        assert!(!expected.verify_authorization_header(Some("")));
        assert!(!expected.verify_authorization_header(Some("Bearer ")));
        assert!(!expected.verify_authorization_header(Some("Basic abc123def456")));
        assert!(!expected.verify_authorization_header(Some("abc123def456")));
        assert!(!expected.verify_authorization_header(Some("Bearer abc123def457")));
        assert!(!expected.verify_authorization_header(Some("Bearer abc123def456 ")));
        assert!(!expected.verify_authorization_header(Some("Bearer short")));
    }
}
