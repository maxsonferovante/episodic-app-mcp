use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct McpAuth {
    pub user_id: String,
    pub email: String,
    pub scopes: Vec<String>,
}

impl McpAuth {
    pub fn from_token(token: &str, issuer: &str, resource: &str) -> Result<Self, String> {
        let secret = std::env::var("JWT_SECRET")
            .map_err(|_| "MCP authentication is not configured".to_owned())?;
        let claims =
            shared::auth::verify_mcp_access_token(token, issuer, resource, secret.as_bytes())
                .map_err(|_| "The bearer token is invalid for this MCP resource".to_owned())?;

        let scopes = claims
            .scope
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect();
        Ok(Self {
            user_id: claims.sub,
            email: claims.email,
            scopes,
        })
    }
}
