mod auth;
mod tools;

use axum::{body::Body as AxumBody, Router};
use http_body_util::BodyExt;
use lambda_http::{run, service_fn, Body, Request, Response};
use rmcp::transport::streamable_http_server::{
    session::local::LocalSessionManager, StreamableHttpServerConfig, StreamableHttpService,
};
use serde_json::json;
use std::{error::Error, sync::Arc};
use tower::ServiceExt;

use auth::McpAuth;
use tools::EpisodicMcp;

type BoxError = Box<dyn Error + Send + Sync>;

#[tokio::main]
async fn main() -> Result<(), BoxError> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    run(service_fn(handle_request)).await?;
    Ok(())
}

async fn handle_request(req: Request) -> Result<Response<Body>, BoxError> {
    let path = req.uri().path().to_owned();
    let host = req
        .headers()
        .get("host")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "sa-east-1".to_owned());
    if !is_allowed_gateway_host(&host, &region) {
        return Ok(json_response(
            400,
            json!({
                "error": {"code": "INVALID_HOST", "message": "Unexpected API Gateway host"}
            }),
        ));
    }

    let issuer = std::env::var("MCP_OAUTH_ISSUER")
        .unwrap_or_else(|_| "https://episodic-app-web.vercel.app".to_owned());
    let resource =
        std::env::var("MCP_RESOURCE").unwrap_or_else(|_| format!("{}/mcp", resource_url(&host)));
    if req.method() == "OPTIONS" && path == "/mcp" {
        return Ok(cors_response());
    }

    if req.method() != "POST" || path != "/mcp" {
        return Ok(json_response(
            404,
            json!({
                "error": {"code": "NOT_FOUND", "message": "Route not found"}
            }),
        ));
    }

    let auth =
        bearer_token(&req).and_then(|token| McpAuth::from_token(token, &issuer, &resource).ok());
    if auth.is_none() {
        let oauth_issuer = std::env::var("MCP_OAUTH_ISSUER")
            .unwrap_or_else(|_| "https://episodic-app-web.vercel.app".to_owned());
        let metadata = format!("{oauth_issuer}/.well-known/oauth-protected-resource");
        return Ok(Response::builder()
            .status(401)
            .header("content-type", "application/json")
            .header("cache-control", "no-store")
            .header("www-authenticate", format!("Bearer resource_metadata=\"{metadata}\""))
            .body(Body::Text(json!({
                "error": {"code": "AUTHENTICATION_REQUIRED", "message": "Authorize Episodic through your MCP client's OAuth sign-in flow."}
            }).to_string()))
            .expect("valid unauthorized response"));
    }

    let (parts, body) = req.into_parts();
    let body = match body {
        Body::Text(value) => value.into_bytes(),
        Body::Binary(value) => value,
        _ => Vec::new(),
    };
    let request = axum::http::Request::from_parts(parts, AxumBody::from(body));

    let allowed_origins = std::env::var("MCP_ALLOWED_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .map(str::to_owned)
        .chain([format!("https://{host}")])
        .collect::<Vec<_>>();
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_allowed_hosts([host])
        .with_allowed_origins(allowed_origins)
        .enforce_origin_validation();
    let auth = Arc::new(auth);
    let service = StreamableHttpService::new(
        move || Ok(EpisodicMcp::new(auth.as_ref().clone())),
        LocalSessionManager::default().into(),
        config,
    );
    let app = Router::new().route_service("/mcp", service);
    let response = app.oneshot(request).await?;
    let (parts, body) = response.into_parts();
    let bytes = body.collect().await?.to_bytes();
    Ok(Response::from_parts(parts, Body::Binary(bytes.to_vec())))
}

fn bearer_token(req: &Request) -> Option<&str> {
    req.headers()
        .get("authorization")?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|token| !token.is_empty())
}

fn resource_url(host: &str) -> String {
    let stage = std::env::var("API_STAGE").unwrap_or_else(|_| "prod".to_owned());
    format!("https://{host}/{stage}")
}

fn is_allowed_gateway_host(host: &str, region: &str) -> bool {
    let suffix = format!(".execute-api.{region}.amazonaws.com");
    let Some(api_id) = host.strip_suffix(&suffix) else {
        return false;
    };
    (8..=32).contains(&api_id.len())
        && api_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn json_response(status: u16, value: serde_json::Value) -> Response<Body> {
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .body(Body::Text(value.to_string()))
        .expect("valid JSON response")
}

fn cors_response() -> Response<Body> {
    Response::builder()
        .status(204)
        .header("access-control-allow-origin", "*")
        .header("access-control-allow-methods", "POST,OPTIONS")
        .header(
            "access-control-allow-headers",
            "Authorization,Content-Type,Accept,MCP-Protocol-Version,Mcp-Method,Mcp-Name",
        )
        .body(Body::Empty)
        .expect("valid CORS response")
}
