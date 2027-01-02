//! The web server (port 3050): every `/api/*` route of src/routes/api.*.ts, the sitemap, and the
//! built SolidJS interface (web/dist) with an index.html fallback for the client-side routes.
//! The background workers src/server.ts started are started by `start_workers`.

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};

use crate::http::error_page;
use crate::routes::{account, admin, auth, backups, databases, free_vps, hosts, instances, internal, manage, ops_report, orders};
use crate::state::AppState;

include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

/// Request bodies are small JSON documents; anything larger is refused with 413.
pub const BODY_LIMIT: usize = 4 * 1024 * 1024;

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        // Sign-in through the central KmerHosting account; the old local account routes answer 410.
        .route("/api/auth/kmerhosting", post(auth::kmerhosting))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/login", post(auth::login_retired))
        .route("/api/auth/login/2fa", post(auth::login_2fa_retired))
        .route("/api/auth/register", post(auth::register_retired))
        .route("/api/auth/register/otp", post(auth::register_otp_retired))
        .route("/api/auth/forgot-password", post(auth::forgot_password_retired).put(auth::forgot_password_retired).patch(auth::forgot_password_retired))
        .route("/api/profile", get(account::profile).patch(account::profile_retired))
        .route("/api/profile/password", post(auth::password_retired).patch(auth::password_retired))
        .route("/api/profile/2fa", get(auth::two_factor_retired).post(auth::two_factor_retired).delete(auth::two_factor_retired))
        .route("/api/profile/delete-account", post(auth::delete_account_retired).put(auth::delete_account_retired).delete(auth::delete_account_retired))
        .route("/api/profile/billing", axum::routing::put(account::profile_billing))
        .route("/api/profile/language", axum::routing::patch(account::language))
        // Billing, history, promo codes and custom offers.
        .route("/api/billing", get(account::billing))
        .route("/api/billing/documents/{id}/download", get(account::document_download))
        .route("/api/history", get(account::history))
        .route("/api/promo", get(account::promo_grants).post(account::promo_quote))
        .route("/api/custom-offers/{id}", get(account::custom_offer))
        // Orders and servers.
        .route("/api/orders", post(orders::create))
        .route("/api/hosts", get(hosts::list))
        .route("/api/ops-report", post(ops_report::create))
        // Free VPS requests: a page opened before the screenshots ended may still send five of them.
        .route("/api/free-vps/requests", post(free_vps::create).layer(DefaultBodyLimit::max(crate::free_vps::BODY_LIMIT)))
        .route("/api/free-vps/requests/me", get(free_vps::me))
        .route("/api/free-vps/status", get(free_vps::status))
        .route("/api/free-vps/waitlist", get(free_vps::waitlist).post(free_vps::join_waitlist).delete(free_vps::leave_waitlist))
        .route("/api/free-vps/requests/{id}", axum::routing::delete(free_vps::cancel))
        .route("/api/domains/check", get(manage::public_domain_ipv4).post(manage::public_domain_check))
        .route("/api/instances", get(instances::list))
        .route("/api/instances/{id}", get(instances::detail))
        .route("/api/instances/{id}/actions", post(instances::action))
        .route("/api/instances/{id}/rescue", post(instances::rescue_start).delete(instances::rescue_leave))
        .route("/api/instances/{id}/terminal-ticket", post(instances::terminal_ticket))
        .route("/api/instances/{id}/events", get(instances::events))
        .route("/api/instances/{id}/metrics", get(instances::metrics))
        .route("/api/instances/{id}/reinstall", post(instances::reinstall))
        .route("/api/instances/{id}/retry-provisioning", post(instances::retry_provisioning))
        .route("/api/instances/{id}/root-password", axum::routing::patch(instances::root_password))
        .route(
            "/api/instances/{id}/snapshots",
            get(instances::snapshots_list).post(instances::snapshots_create).put(instances::snapshots_restore).delete(instances::snapshots_delete),
        )
        .route("/api/instances/{id}/linux-users", get(instances::linux_users_list).post(instances::linux_users_create))
        .route("/api/instances/{id}/ssh-keys", get(instances::ssh_keys_list).post(instances::ssh_keys_add).delete(instances::ssh_keys_remove))
        .route("/api/instances/{id}/subscription", axum::routing::patch(manage::subscription))
        .route("/api/instances/{id}/upgrade", get(manage::upgrade_quote).post(manage::upgrade_purchase))
        .route("/api/instances/{id}/storage-addon", get(manage::storage_quote).post(manage::storage_purchase))
        .route("/api/instances/{id}/backups", get(backups::overview).post(backups::run).put(backups::restore))
        .route("/api/instances/{id}/backups/option", get(backups::quote).post(backups::turn_on).delete(backups::turn_off))
        .route("/api/instances/{id}/apps", get(manage::apps_list).post(manage::apps_install).patch(manage::apps_patch).delete(manage::apps_uninstall))
        .route(
            "/api/instances/{id}/domains",
            get(manage::domains_list).post(manage::domains_create).patch(manage::domains_update).delete(manage::domains_delete),
        )
        .route("/api/instances/{id}/domains/check", post(manage::instance_domain_check))
        // Database Hosting.
        .route("/api/databases", get(databases::list).post(databases::create))
        .route("/api/databases/{id}", get(databases::detail).post(databases::action))
        .route("/api/databases/{id}/backups/{backup_id}", get(databases::download_backup))
        // The dash's signed API gateway (one path; the target is in the signed headers).
        .route("/api/admin", post(admin::post))
        .route("/api/internal", get(internal::pool_only).delete(internal::pool_only).post(internal::post))
        .route("/sitemap.xml", get(account::sitemap))
        .route("/healthz", get(healthz))
        .route("/healthz/db", get(healthz_db));
    // Instant Deploy (the dash calls it cross-origin with a Supabase access token).
    let api = api.merge(instant_router());
    api.fallback(fallback)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        // A member of the account gets only what their role allows (members.rs).
        .layer(axum::middleware::from_fn_with_state(state.clone(), crate::members::guard))
        .layer(axum::middleware::from_fn_with_state(state.clone(), test_mode_guard))
        .with_state(state)
}

/// The `/api/instant/*` routes.
fn instant_router() -> Router<AppState> {
    use crate::instant::routes as instant;
    Router::new()
        .route("/api/instant/quota", get(instant::quota_get))
        .route("/api/instant/domain-target", get(instant::domain_target))
        .route("/api/instant/domains/check", post(instant::domain_check))
        .route("/api/instant/projects/{id}/domain", post(instant::domain_set))
        .route("/api/instant/projects", get(instant::list).post(instant::create).layer(DefaultBodyLimit::max(instant::upload_limit())))
        .route("/api/instant/projects/{id}", get(instant::detail).patch(instant::update).delete(instant::delete))
        .route("/api/instant/projects/{id}/redeploy", post(instant::redeploy).layer(DefaultBodyLimit::max(instant::upload_limit())))
        .route("/api/instant/projects/{id}/databases", post(instant::database_create))
        .route("/api/instant/projects/{id}/databases/{db_id}", axum::routing::delete(instant::database_delete))
        .route("/api/instant/deployments/{id}/logs", get(instant::logs))
        .layer(axum::middleware::from_fn(instant::cors))
}

/// `lxc-hosting instant-worker`: only the Instant Deploy API and worker (dry runs on a build host,
/// with LXC_LOCAL_HOST_ID naming the host it runs on). No other worker starts.
pub async fn serve_instant_only(state: AppState) -> std::io::Result<()> {
    let address = format!("{}:{}", state.config.host, state.config.port);
    let listener = tokio::net::TcpListener::bind(&address).await?;
    tracing::info!("Instant Deploy only, listening on http://{address}");
    crate::instant::worker::start(&state);
    let app = instant_router().layer(DefaultBodyLimit::max(BODY_LIMIT)).with_state(state);
    axum::serve(listener, app.into_make_service_with_connect_info::<std::net::SocketAddr>()).await
}

/// For deploy checks: answers without the database, and says whether test mode is on.
async fn healthz(State(state): State<AppState>) -> Response {
    axum::Json(serde_json::json!({ "ok": true, "testMode": state.config.test_mode })).into_response()
}

/// For the uptime monitor: 200 only when the database answers. The home page still opens without
/// it, while nobody can sign in. The answer is kept for 5 seconds, so visitors can't load the database.
async fn healthz_db(State(state): State<AppState>) -> Response {
    static LAST: tokio::sync::Mutex<Option<(std::time::Instant, bool)>> = tokio::sync::Mutex::const_new(None);
    let mut last = LAST.lock().await;
    let ok = match *last {
        Some((at, ok)) if at.elapsed() < std::time::Duration::from_secs(5) => ok,
        _ => {
            // A second try, on another connection: one lost connection is not a lost database.
            let mut ok = false;
            for _ in 0..2 {
                let check = state.db.query("select 1 as ok", Vec::new());
                ok = matches!(tokio::time::timeout(std::time::Duration::from_secs(5), check).await, Ok(Ok(_)));
                if ok {
                    break;
                }
            }
            *last = Some((std::time::Instant::now(), ok));
            ok
        }
    };
    let status = if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, axum::Json(serde_json::json!({ "database": if ok { "ok" } else { "unreachable" } }))).into_response()
}

/// Requests a test copy still accepts besides reads: signing in and out, and checks that change
/// nothing (domain availability, promotion quotes).
fn allowed_in_test_mode(method: &Method, path: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return true;
    }
    if *method != Method::POST {
        return false;
    }
    if matches!(path, "/api/auth/kmerhosting" | "/api/auth/logout" | "/api/domains/check" | "/api/promo") {
        return true;
    }
    let parts: Vec<&str> = path.split('/').collect();
    matches!(parts.as_slice(), ["", "api", "instances", id, "domains", "check"] if !id.is_empty())
}

/// YTS_TEST_MODE=true (DEPLOY-TEST.md): every API request that would change something answers
/// 403, so a test copy on the production database never orders, bills, provisions or deletes.
async fn test_mode_guard(State(state): State<AppState>, request: Request, next: axum::middleware::Next) -> Response {
    let path = request.uri().path();
    if state.config.test_mode && path.starts_with("/api/") && !allowed_in_test_mode(request.method(), path) {
        let body = serde_json::json!({
            "error": "This is a test copy: changes are turned off.",
            "code": "test_mode",
        });
        return (StatusCode::FORBIDDEN, axum::Json(body)).into_response();
    }
    next.run(request).await
}

/// A page opened before an update still asks for the files of the version it was loaded with.
/// Answering 404 would leave it on an error screen, so a missing script reloads the page instead,
/// which then loads the current version. It does so once per 20 seconds, to never loop.
const STALE_SCRIPT: &str = r#"const key = "kh-stale-reload";
let last = 0;
try { last = Number(sessionStorage.getItem(key)) || 0; } catch {}
if (Date.now() - last < 20000) throw new Error("This file is not part of the current version.");
let saved = false;
try { sessionStorage.setItem(key, String(Date.now())); saved = true; } catch {}
if (!saved) throw new Error("This file is not part of the current version.");
location.reload();
await new Promise(() => {});
export {};
"#;

/// Content type and body for a built script or style sheet this version does not have.
fn stale_asset(path: &str) -> Option<(&'static str, &'static str)> {
    let name = path.strip_prefix("/assets/")?;
    if name.ends_with(".js") {
        Some(("text/javascript; charset=utf-8", STALE_SCRIPT))
    } else if name.ends_with(".css") {
        Some(("text/css; charset=utf-8", ""))
    } else {
        None
    }
}

/// Anything that is not an API route: a file of the built interface, else its index.html (the
/// client-side router renders the page, its own not-found page included).
async fn fallback(State(state): State<AppState>, request: Request) -> Response {
    let path = request.uri().path().to_string();
    if path == "/api" || path.starts_with("/api/") {
        return error_page(404);
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return error_page(405);
    }
    if let Some(response) = static_file(&state, &path).await {
        return response;
    }
    if let Some((mime, body)) = stale_asset(&path) {
        return ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-store")], body).into_response();
    }
    match static_file(&state, "/index.html").await {
        Some(mut response) => {
            response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            // The page of an unknown address still loads (it shows the not-found screen), with the
            // 404 status the server-rendered TypeScript app answered.
            if !is_client_route(&path) {
                *response.status_mut() = StatusCode::NOT_FOUND;
            }
            response
        }
        None => error_page(404),
    }
}

/// The routes of web/src/main.tsx (src/routes/*.tsx of the TypeScript app).
pub fn is_client_route(path: &str) -> bool {
    let path = if path.len() > 1 { path.trim_end_matches('/') } else { path };
    const PAGES: &[&str] = &[
        "/",
        "/about",
        "/contact",
        "/pricing",
        "/lxc",
        "/lxc-vs-kvm",
        "/distributions",
        "/deploy",
        "/checkout",
        "/login",
        "/register",
        "/forgot-password",
        "/reset-password",
        "/legal/terms",
        "/legal/privacy",
        "/legal/abuse",
        "/dashboard",
        "/dashboard/instances",
        "/dashboard/databases",
        "/dashboard/databases/new",
        "/dashboard/billing",
        "/dashboard/history",
        "/dashboard/profile",
        "/dashboard/free-vps",
    ];
    if PAGES.contains(&path) {
        return true;
    }
    let segments: Vec<&str> = path.split('/').skip(1).collect();
    let id = |s: &str| !s.is_empty();
    matches!(
        segments.as_slice(),
        ["dashboard", "instances", a] | ["dashboard", "databases", a] | ["dashboard", "custom", a] if id(a)
    ) || matches!(segments.as_slice(), ["dashboard", "instances", a, "terminal"] if id(a))
}

/// A file of the interface: from `LXC_WEB_DIR` when set, else the copy embedded at build time.
async fn static_file(state: &AppState, path: &str) -> Option<Response> {
    if path.contains("..") || path.contains('\0') || path.contains('\\') {
        return None;
    }
    let path = if path == "/" { "/index.html" } else { path };
    let bytes: Vec<u8> = match &state.config.web_dir {
        Some(dir) => {
            let file = std::path::Path::new(dir).join(path.trim_start_matches('/'));
            let meta = tokio::fs::metadata(&file).await.ok()?;
            if !meta.is_file() {
                return None;
            }
            tokio::fs::read(&file).await.ok()?
        }
        None => WEB_ASSETS.iter().find(|(route, _)| *route == path).map(|(_, data)| data.to_vec())?,
    };
    let mut response = Body::from(bytes).into_response();
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(path)));
    let cache = if path.starts_with("/assets/") { "public, max-age=31536000, immutable" } else { "public, max-age=3600" };
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    Some(response)
}

pub fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "txt" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// The loops src/server.ts started when the server module loaded.
pub fn start_workers(state: &AppState) {
    state.db.start_idle_sweep();
    crate::rescue::start_worker(state);
    crate::metrics::start_metrics_collector(state);
    crate::subscriptions::start_billing_collector(state);
    crate::free_usage::start_free_usage_worker(state);
    crate::email_outbox::start_email_dispatcher(state);
    crate::jobs::start_provisioning_worker(state);
    crate::domain_proxy::start_domain_proxy_collector(state);
    crate::instance_apps::start_app_install_worker(state);
    crate::reconcile::start_network_isolation_sweep(state);
    crate::reconcile::start_port_check(state);
    crate::system_images::start_image_check(state);
    crate::instance_reinstall::start_setup_repair(state);
    crate::databases::start_database_worker(state);
    crate::server_backups::start_backup_worker(state);
    crate::instant::worker::start(state);
}

pub async fn serve(state: AppState) -> std::io::Result<()> {
    let address = format!("{}:{}", state.config.host, state.config.port);
    let listener = tokio::net::TcpListener::bind(&address).await?;
    tracing::info!("Listening on http://{address}");
    if state.config.test_mode {
        crate::config::enable_test_mode();
        tracing::warn!("Test mode: test copy, no background workers, API changes and server commands refused");
    } else {
        start_workers(&state);
    }
    axum::serve(listener, router(state).into_make_service_with_connect_info::<std::net::SocketAddr>()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_build_files_reload_the_page() {
        let (mime, body) = stale_asset("/assets/old-abc123.js").unwrap();
        assert!(mime.starts_with("text/javascript"));
        assert!(body.contains("location.reload()"));
        assert_eq!(stale_asset("/assets/old-abc123.css").unwrap().1, "");
        assert!(stale_asset("/assets/logo.png").is_none());
        assert!(stale_asset("/old.js").is_none());
    }
    use crate::config::Config;
    use crate::http::read_json;
    use axum::http::Request as HttpRequest;
    use tower::ServiceExt;

    fn app() -> Router {
        router(AppState::new(Config::for_tests()))
    }

    async fn call(method: &str, uri: &str) -> Response {
        app().oneshot(HttpRequest::builder().method(method).uri(uri).body(Body::empty()).unwrap()).await.unwrap()
    }

    #[test]
    fn client_routes_match_the_router_of_the_interface() {
        for path in [
            "/",
            "/deploy",
            "/checkout",
            "/legal/terms/",
            "/dashboard",
            "/dashboard/instances/7f3",
            "/dashboard/instances/7f3/terminal",
            "/dashboard/custom/abc",
        ] {
            assert!(is_client_route(path), "{path}");
        }
        for path in ["/nope", "/dashboard/instances//x", "/dashboard/instances/a/b", "/legal", "/dashboard/custom"] {
            assert!(!is_client_route(path), "{path}");
        }
    }

    #[tokio::test]
    async fn the_database_check_fails_without_a_database() {
        let mut config = Config::for_tests();
        config.pg_port = 1;
        let request = HttpRequest::builder().uri("/healthz/db").body(Body::empty()).unwrap();
        let (status, body) = read_json(router(AppState::new(config)).oneshot(request).await.unwrap()).await;
        assert_eq!(status, 503);
        assert_eq!(body["database"], "unreachable");
    }

    #[tokio::test]
    async fn test_mode_refuses_every_change_but_sign_in() {
        let mut config = Config::for_tests();
        config.test_mode = true;
        let app = router(AppState::new(config));
        for (method, uri) in [
            ("POST", "/api/orders"),
            ("POST", "/api/instances/abc/actions"),
            ("POST", "/api/instances/abc/reinstall"),
            ("PATCH", "/api/instances/abc/root-password"),
            ("POST", "/api/instances/abc/terminal-ticket"),
            ("POST", "/api/instances/abc/upgrade"),
            ("DELETE", "/api/instances/abc/ssh-keys"),
            ("POST", "/api/databases"),
            ("PUT", "/api/profile/billing"),
            ("POST", "/api/internal"),
            ("DELETE", "/api/internal"),
        ] {
            let request = HttpRequest::builder().method(method).uri(uri).body(Body::empty()).unwrap();
            let (status, body) = read_json(app.clone().oneshot(request).await.unwrap()).await;
            assert_eq!(status, 403, "{method} {uri}");
            assert_eq!(body["code"], "test_mode", "{method} {uri}");
        }
        for (method, path) in [
            (Method::POST, "/api/auth/kmerhosting"),
            (Method::POST, "/api/auth/logout"),
            (Method::POST, "/api/domains/check"),
            (Method::POST, "/api/promo"),
            (Method::POST, "/api/instances/abc/domains/check"),
            (Method::GET, "/api/instances"),
        ] {
            assert!(allowed_in_test_mode(&method, path), "{method} {path}");
        }
        assert!(!allowed_in_test_mode(&Method::POST, "/api/instances//domains/check"));
        let request = HttpRequest::builder().uri("/healthz").body(Body::empty()).unwrap();
        let (status, body) = read_json(app.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, 200);
        assert_eq!(body["testMode"], true);
    }

    #[test]
    fn test_mode_lets_only_reading_lxc_commands_through() {
        use crate::lxd::lxc_reads_only;
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for ok in [
            args(&["list", "--project", "yts", "--format", "json"]),
            args(&["info", "c1"]),
            args(&["config", "show", "c1"]),
            args(&["query", "/1.0/instances/c1/state"]),
            args(&["query", "-X", "GET", "/1.0/instances"]),
            args(&["profile", "show", "p"]),
        ] {
            assert!(lxc_reads_only(&ok), "{ok:?}");
        }
        for refused in [
            args(&["launch", "images:ubuntu/24.04", "c1"]),
            args(&["exec", "c1", "--", "sh"]),
            args(&["delete", "c1", "--force"]),
            args(&["stop", "c1"]),
            args(&["config", "set", "c1", "limits.cpu", "2"]),
            args(&["config", "device", "add", "c1", "eth0", "nic"]),
            args(&["snapshot", "c1", "s1"]),
            args(&["query", "-X", "DELETE", "/1.0/instances/c1"]),
            args(&["query", "--request=PUT", "/1.0/instances/c1"]),
            args(&["file", "push", "x", "c1/root/x"]),
        ] {
            assert!(!lxc_reads_only(&refused), "{refused:?}");
        }
    }

    #[tokio::test]
    async fn retired_account_routes_answer_410() {
        for (method, uri) in [
            ("POST", "/api/auth/login"),
            ("POST", "/api/auth/login/2fa"),
            ("POST", "/api/auth/register"),
            ("POST", "/api/auth/register/otp"),
            ("PATCH", "/api/auth/forgot-password"),
            ("PATCH", "/api/profile"),
            ("POST", "/api/profile/password"),
            ("DELETE", "/api/profile/2fa"),
            ("PUT", "/api/profile/delete-account"),
        ] {
            let (status, body) = read_json(call(method, uri).await).await;
            assert_eq!(status, 410, "{method} {uri}");
            assert_eq!(body["error"], "central_account_required", "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn protected_routes_need_a_session() {
        for (method, uri) in [
            ("GET", "/api/instances"),
            ("GET", "/api/databases"),
            ("GET", "/api/billing"),
            ("GET", "/api/databases/00000000-0000-0000-0000-000000000000/backups/00000000-0000-0000-0000-000000000000"),
        ] {
            let response = call(method, uri).await;
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{method} {uri}");
        }
    }

    #[tokio::test]
    async fn unknown_api_paths_are_not_found() {
        let response = call("GET", "/api/nothing-here").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html; charset=utf-8");
    }

    #[tokio::test]
    async fn internal_requests_must_be_signed() {
        let (status, body) = read_json(call("POST", "/api/internal").await).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "gateway_auth_invalid");
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type("/assets/app-1.js"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("/fonts/a.WOFF2"), "font/woff2");
        assert_eq!(content_type("/x"), "application/octet-stream");
    }
}
