//! Bearer token and local Origin authentication middleware.

use std::sync::Arc;

use poem::http::{Method, StatusCode};
use poem::{Endpoint, IntoResponse, Middleware, Request, Response};
use rand::RngCore;
use tracing::warn;

/// Generates a 256-bit cryptographically random hex token.
#[must_use]
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Validates that the `Origin` header (when present) belongs to Tauri WebView or localhost dev.
#[must_use]
pub fn is_allowed_origin(origin: &str) -> bool {
    let lower = origin.to_ascii_lowercase();
    lower == "http://tauri.localhost"
        || lower == "https://tauri.localhost"
        || lower == "tauri://localhost"
        || lower.starts_with("http://127.0.0.1:")
        || lower.starts_with("http://localhost:")
        || lower == "http://127.0.0.1"
        || lower == "http://localhost"
}

/// Middleware enforcing Bearer token (or `?token=` for SSE/WS) and local Origin checks.
#[derive(Clone)]
pub struct AuthMiddleware {
    pub expected_token: Arc<String>,
}

impl<E: Endpoint> Middleware<E> for AuthMiddleware {
    type Output = AuthMiddlewareEndpoint<E>;

    fn transform(&self, ep: E) -> Self::Output {
        AuthMiddlewareEndpoint {
            ep,
            expected_token: Arc::clone(&self.expected_token),
        }
    }
}

pub struct AuthMiddlewareEndpoint<E> {
    ep: E,
    expected_token: Arc<String>,
}

impl<E: Endpoint> Endpoint for AuthMiddlewareEndpoint<E> {
    type Output = Response;

    async fn call(&self, req: Request) -> poem::Result<Self::Output> {
        if req.method() == Method::OPTIONS {
            return self.ep.call(req).await.map(IntoResponse::into_response);
        }

        if let Some(origin) = req
            .headers()
            .get(poem::http::header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            && !is_allowed_origin(origin)
        {
            warn!(origin = %origin, "blocked request from disallowed origin");
            return Ok(Response::builder()
                .status(StatusCode::FORBIDDEN)
                .body("disallowed origin"));
        }

        let header_token = req
            .headers()
            .get(poem::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));

        let query_token = req.uri().query().and_then(|q| {
            url::form_urlencoded::parse(q.as_bytes())
                .find(|(k, _)| k == "token")
                .map(|(_, v)| v.into_owned())
        });

        let provided = header_token
            .map(str::to_owned)
            .or(query_token)
            .unwrap_or_default();

        if provided != *self.expected_token {
            return Ok(Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .body("unauthorized"));
        }

        self.ep.call(req).await.map(IntoResponse::into_response)
    }
}
