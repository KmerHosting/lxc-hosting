//! Request and response helpers shared by the routes: JSON answers (`Response.json`), the request
//! parts a handler needs, and the error type that turns an unexpected failure into the same HTML
//! error page the TypeScript server rendered (src/lib/error-page.ts).

use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::db::DbError;

/// `Response.json(body, { status })`.
pub fn json(status: u16, body: Value) -> Response {
    let mut r = Response::new(Body::from(serde_json::to_vec(&body).unwrap_or_default()));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    r
}

pub fn ok(body: Value) -> Response {
    json(200, body)
}

/// `Response.json({ error }, { status })`.
pub fn error(status: u16, message: &str) -> Response {
    json(status, json!({ "error": message }))
}

/// Adds a `Set-Cookie` header.
pub fn with_cookie(mut r: Response, cookie: &str) -> Response {
    if let Ok(v) = HeaderValue::from_str(cookie) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
    r
}

pub fn with_header(mut r: Response, name: &'static str, value: &str) -> Response {
    if let Ok(v) = HeaderValue::from_str(value) {
        r.headers_mut().insert(name, v);
    }
    r
}

/// The status and body of a JSON response (tests).
pub async fn read_json(r: Response) -> (u16, Value) {
    let status = r.status().as_u16();
    let bytes = axum::body::to_bytes(r.into_body(), 64 * 1024 * 1024).await.unwrap_or_default();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

/// The parts of a request the route handlers read.
pub struct Req {
    pub method: Method,
    pub uri: Uri,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl<S: Send + Sync> FromRequest<S> for Req {
    type Rejection = Response;
    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let (parts, body) = req.into_parts();
        let body = Bytes::from_request(Request::from_parts(parts.clone(), body), state).await.map_err(IntoResponse::into_response)?;
        Ok(Req { method: parts.method, uri: parts.uri, headers: parts.headers, body })
    }
}

impl Req {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
    pub fn path(&self) -> &str {
        self.uri.path()
    }
    /// The query string parameters (`new URL(request.url).searchParams`).
    pub fn query(&self) -> Vec<(String, String)> {
        url::form_urlencoded::parse(self.uri.query().unwrap_or("").as_bytes()).into_owned().collect()
    }
    pub fn param(&self, key: &str) -> Option<String> {
        self.query().into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// `await request.json().catch(() => ({}))`: any parse failure reads as an empty object.
    pub fn json_or_empty(&self) -> Value {
        serde_json::from_slice::<Value>(&self.body).unwrap_or_else(|_| json!({}))
    }
    /// `await request.json().catch(() => null)`.
    pub fn json_or_null(&self) -> Value {
        serde_json::from_slice::<Value>(&self.body).unwrap_or(Value::Null)
    }
    /// `request.json()` that may fail.
    pub fn json_strict(&self) -> Option<Value> {
        serde_json::from_slice::<Value>(&self.body).ok()
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// The request origin as the app sees it (`new URL(request.url).origin`), from Host (set by
    /// nginx to the site's own name) and the proxy's X-Forwarded-Proto.
    pub fn origin(&self) -> String {
        let host = self.header("host").unwrap_or("localhost");
        let proto = self.header("x-forwarded-proto").unwrap_or("http");
        format!("{proto}://{host}")
    }
}

/// What a handler returns: a response, or a failure that becomes a response.
pub type ApiResult = Result<Response, AppError>;

#[derive(Debug)]
pub enum AppError {
    /// An answer decided early (`return Response.json(...)`).
    Respond(Response),
    /// An unexpected failure: logged, answered with the HTML error page (status 500).
    Internal(String),
}

impl AppError {
    pub fn internal(e: impl std::fmt::Display) -> AppError {
        AppError::Internal(e.to_string())
    }
}

impl From<DbError> for AppError {
    fn from(e: DbError) -> Self {
        AppError::Internal(format!("database: {e}"))
    }
}

impl From<crate::error::Error> for AppError {
    fn from(e: crate::error::Error) -> Self {
        AppError::Internal(e.message)
    }
}

impl From<Response> for AppError {
    fn from(r: Response) -> Self {
        AppError::Respond(r)
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        match self {
            AppError::Respond(r) => r,
            AppError::Internal(message) => {
                tracing::error!("{message}");
                error_page(500)
            }
        }
    }
}

pub fn error_page(status: u16) -> Response {
    let mut r = Response::new(Body::from(crate::pages::render_error_page(status)));
    *r.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    r
}

/// Early return helper: `bail!(status, "message")` returns `Response.json({ error }, { status })`.
#[macro_export]
macro_rules! bail {
    ($status:expr, $msg:expr) => {
        return Ok($crate::http::error($status, &$msg))
    };
}
