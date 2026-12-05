use crate::auth::McpAuth;
use axum::http::StatusCode;
use episodic_services::dispatch;
use lambda_http::Body;
use rmcp::{
    handler::server::router::tool::ToolRouter, handler::server::wrapper::Parameters,
    model::CallToolResult, tool, tool_handler, tool_router, ErrorData as McpError, ServerHandler,
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use url::form_urlencoded;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchSeriesArgs {
    /// Search query for series titles.
    pub q: String,
    /// One-based result page.
    pub page: Option<i32>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SeriesIdArgs {
    /// TMDB series ID or internal ID such as ser_1399.
    pub series_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SeasonArgs {
    /// TMDB series ID or internal ID such as ser_1399.
    pub series_id: String,
    /// Season number.
    pub season_number: i32,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LibraryArgs {
    /// Optional status filter; use all for no filter.
    pub status: Option<String>,
    /// Return only favorite series.
    pub favorite: Option<bool>,
    /// Maximum number of library items.
    pub limit: Option<i32>,
    /// Opaque cursor returned by the previous page.
    pub cursor: Option<String>,
    /// Include the progress counts summary.
    pub counts: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AddSeriesArgs {
    /// TMDB series ID or internal ID such as ser_1399.
    pub series_id: String,
    /// Optional title snapshot for immediate display.
    pub name: Option<String>,
    /// Optional poster path snapshot.
    pub poster_path: Option<String>,
    /// Optional first air date snapshot (YYYY-MM-DD).
    pub first_air_date: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct EpisodeIdArgs {
    /// Episode ID, for example epi_12345.
    pub episode_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetEpisodeProgressArgs {
    /// Episode ID, for example epi_12345.
    pub episode_id: String,
    /// Whether the episode is watched.
    pub watched: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SetSeasonProgressArgs {
    /// TMDB series ID or internal ID such as ser_1399.
    pub series_id: String,
    /// Season number.
    pub season_number: i32,
    /// Whether aired episodes in the season are watched.
    pub watched: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DateWindowArgs {
    /// Inclusive window start, YYYY-MM-DD.
    pub from: Option<String>,
    /// Exclusive window end, YYYY-MM-DD.
    pub to: Option<String>,
    /// Convenience month window, YYYY-MM.
    pub month: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct HistoryArgs {
    /// Opaque cursor returned by the previous page.
    pub cursor: Option<String>,
    /// Page size, up to 100.
    pub limit: Option<i32>,
}

#[derive(Clone)]
pub struct EpisodicMcp {
    auth: Option<McpAuth>,
    tool_router: ToolRouter<Self>,
}

fn invalid_arguments(message: impl Into<String>) -> McpError {
    McpError::invalid_params(message.into(), None)
}

fn safe_path_segment(value: &str) -> Result<&str, McpError> {
    if value.is_empty()
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(invalid_arguments(
            "ID must be a single alphanumeric path segment",
        ));
    }
    Ok(value)
}

fn query_uri(path: &str, pairs: impl IntoIterator<Item = (String, String)>) -> String {
    let encoded = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish();
    if encoded.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{encoded}")
    }
}

impl EpisodicMcp {
    pub fn new(auth: Option<McpAuth>) -> Self {
        Self {
            auth,
            tool_router: Self::tool_router(),
        }
    }

    async fn call_api(
        &self,
        required_scope: &str,
        method: &str,
        uri: &str,
        body: Value,
    ) -> Result<CallToolResult, McpError> {
        let Some(auth) = self.auth.as_ref() else {
            return Ok(CallToolResult::structured_error(json!({
                "error": {
                    "code": "AUTH_REQUIRED",
                    "message": "Authorize Episodic through your MCP client's OAuth sign-in flow."
                }
            })));
        };
        if !auth.scopes.iter().any(|scope| scope == required_scope) {
            return Ok(CallToolResult::structured_error(json!({
                "error": {
                    "code": "INSUFFICIENT_SCOPE",
                    "message": format!("This tool requires the {required_scope} scope")
                }
            })));
        }

        let response = dispatch(method, uri, &body.to_string(), &auth.user_id)
            .await
            .map_err(|error| {
                McpError::internal_error(
                    "The Episodic service failed",
                    Some(json!({"detail": error.to_string()})),
                )
            })?;
        let status = response.status();
        let raw = match response.body() {
            Body::Text(value) => value.clone(),
            Body::Binary(value) => String::from_utf8_lossy(value).to_string(),
            _ => String::new(),
        };

        // HTTP 204 has no payload. Give MCP clients a small structured result
        // that preserves the original status and makes the completed action clear.
        if status == StatusCode::NO_CONTENT {
            return Ok(CallToolResult::structured(json!({
                "status": 204,
                "removed": true
            })));
        }

        let payload: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({"raw": raw}));
        if status.is_success() {
            Ok(CallToolResult::structured(payload))
        } else {
            Ok(CallToolResult::structured_error(payload))
        }
    }
}

#[tool_router]
impl EpisodicMcp {
    #[tool(
        description = "Search TV series. Read-only; results include whether each series is in the caller's library."
    )]
    async fn search_series(
        &self,
        Parameters(args): Parameters<SearchSeriesArgs>,
    ) -> Result<CallToolResult, McpError> {
        if args.q.trim().is_empty() {
            return Err(invalid_arguments("q must not be empty"));
        }
        let pairs = vec![
            ("q".to_owned(), args.q),
            ("page".to_owned(), args.page.unwrap_or(1).max(1).to_string()),
        ];
        self.call_api(
            "episodic:read",
            "GET",
            &query_uri("/api/v1/series/search", pairs),
            Value::Null,
        )
        .await
    }

    #[tool(
        description = "Get series details, seasons, providers, and the caller's library status. Read-only."
    )]
    async fn get_series(
        &self,
        Parameters(args): Parameters<SeriesIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        self.call_api(
            "episodic:read",
            "GET",
            &format!("/api/v1/series/{id}"),
            Value::Null,
        )
        .await
    }

    #[tool(description = "List seasons for a series. Read-only.")]
    async fn list_seasons(
        &self,
        Parameters(args): Parameters<SeriesIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        self.call_api(
            "episodic:read",
            "GET",
            &format!("/api/v1/series/{id}/seasons"),
            Value::Null,
        )
        .await
    }

    #[tool(
        description = "Get season details and the caller's watched status for each episode. Read-only."
    )]
    async fn get_season(
        &self,
        Parameters(args): Parameters<SeasonArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        if args.season_number < 0 {
            return Err(invalid_arguments("season_number must be zero or greater"));
        }
        self.call_api(
            "episodic:read",
            "GET",
            &format!("/api/v1/series/{id}/seasons/{}", args.season_number),
            Value::Null,
        )
        .await
    }

    #[tool(description = "List the caller's library and per-series progress. Read-only.")]
    async fn get_library(
        &self,
        Parameters(args): Parameters<LibraryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut pairs = Vec::new();
        if let Some(status) = args.status {
            pairs.push(("status".into(), status));
        }
        if let Some(favorite) = args.favorite {
            pairs.push(("favorite".into(), favorite.to_string()));
        }
        if let Some(limit) = args.limit {
            pairs.push(("limit".into(), limit.clamp(1, 100).to_string()));
        }
        if let Some(cursor) = args.cursor {
            pairs.push(("cursor".into(), cursor));
        }
        if let Some(counts) = args.counts {
            pairs.push(("counts".into(), counts.to_string()));
        }
        self.call_api(
            "episodic:read",
            "GET",
            &query_uri("/api/v1/library", pairs),
            Value::Null,
        )
        .await
    }

    #[tool(
        description = "Add a series to the caller's library. This changes the library and starts background metadata hydration."
    )]
    async fn add_series(
        &self,
        Parameters(args): Parameters<AddSeriesArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        self.call_api(
            "episodic:write",
            "PUT",
            &format!("/api/v1/library/{id}"),
            json!({
                "name": args.name,
                "posterPath": args.poster_path,
                "firstAirDate": args.first_air_date,
            }),
        )
        .await
    }

    #[tool(description = "Remove a series from the caller's library. This changes the library.")]
    async fn remove_series(
        &self,
        Parameters(args): Parameters<SeriesIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        self.call_api(
            "episodic:write",
            "DELETE",
            &format!("/api/v1/library/{id}"),
            Value::Null,
        )
        .await
    }

    #[tool(description = "Get the caller's progress for an episode. Read-only.")]
    async fn get_episode_progress(
        &self,
        Parameters(args): Parameters<EpisodeIdArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.episode_id)?;
        self.call_api(
            "episodic:read",
            "GET",
            &format!("/api/v1/episodes/{id}/progress"),
            Value::Null,
        )
        .await
    }

    #[tool(
        description = "Mark or unmark one episode as watched. This changes watch progress and history."
    )]
    async fn set_episode_progress(
        &self,
        Parameters(args): Parameters<SetEpisodeProgressArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.episode_id)?;
        self.call_api(
            "episodic:write",
            "PUT",
            &format!("/api/v1/episodes/{id}/progress"),
            json!({"watched": args.watched}),
        )
        .await
    }

    #[tool(
        description = "Mark or unmark all aired episodes in a season. This changes watch progress."
    )]
    async fn set_season_progress(
        &self,
        Parameters(args): Parameters<SetSeasonProgressArgs>,
    ) -> Result<CallToolResult, McpError> {
        let id = safe_path_segment(&args.series_id)?;
        if args.season_number < 0 {
            return Err(invalid_arguments("season_number must be zero or greater"));
        }
        self.call_api(
            "episodic:write",
            "PUT",
            &format!(
                "/api/v1/episodes/season/{id}/{}/progress",
                args.season_number
            ),
            json!({"watched": args.watched}),
        )
        .await
    }

    #[tool(
        description = "List airing episodes from the caller's library in a date window or month. Read-only."
    )]
    async fn get_releases(
        &self,
        Parameters(args): Parameters<DateWindowArgs>,
    ) -> Result<CallToolResult, McpError> {
        let pairs = date_window_pairs(args);
        self.call_api(
            "episodic:read",
            "GET",
            &query_uri("/api/v1/releases", pairs),
            Value::Null,
        )
        .await
    }

    #[tool(description = "Get a page of the caller's watch history. Read-only.")]
    async fn get_history(
        &self,
        Parameters(args): Parameters<HistoryArgs>,
    ) -> Result<CallToolResult, McpError> {
        let mut pairs = Vec::new();
        if let Some(cursor) = args.cursor {
            pairs.push(("cursor".into(), cursor));
        }
        if let Some(limit) = args.limit {
            pairs.push(("limit".into(), limit.clamp(1, 100).to_string()));
        }
        self.call_api(
            "episodic:read",
            "GET",
            &query_uri("/api/v1/history", pairs),
            Value::Null,
        )
        .await
    }

    #[tool(description = "Get the caller's episode calendar in a date window or month. Read-only.")]
    async fn get_calendar(
        &self,
        Parameters(args): Parameters<DateWindowArgs>,
    ) -> Result<CallToolResult, McpError> {
        let pairs = date_window_pairs(args);
        self.call_api(
            "episodic:read",
            "GET",
            &query_uri("/api/v1/calendar", pairs),
            Value::Null,
        )
        .await
    }
}

fn date_window_pairs(args: DateWindowArgs) -> Vec<(String, String)> {
    if let Some(month) = args.month {
        vec![("month".into(), month)]
    } else {
        let mut pairs = Vec::new();
        if let Some(from) = args.from {
            pairs.push(("from".into(), from));
        }
        if let Some(to) = args.to {
            pairs.push(("to".into(), to));
        }
        pairs
    }
}

#[tool_handler]
impl ServerHandler for EpisodicMcp {}
