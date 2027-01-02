//! `/api/instant/*` (SPEC "API"). Authentication: `Authorization: Bearer <Supabase access token>`
//! (checked with Supabase Auth, cached for a minute), or the portal's own session cookie.
//! Cross-origin calls from the dash are allowed for the origins of INSTANT_CORS_ORIGINS.
//! Every error answers `{error:{code, message, hint}}`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::db::P;
use crate::http::json as respond;
use crate::params;
use crate::state::AppState;
use crate::util::{num_of, opt_str, str_of};

use super::{InstantError, archive, codes, crypto, domains, engine, git, internal, limits, placement, quota, slug};

type Res = Result<Response, InstantError>;

fn ok(status: u16, body: Value) -> Res {
    Ok(respond(status, body))
}

fn unauthorized() -> InstantError {
    InstantError::new(401, "UNAUTHORIZED", "Sign in again to continue.", "Your session has expired.")
}

fn not_found() -> InstantError {
    InstantError::new(404, "NOT_FOUND", "This project does not exist.", "It may have been deleted.")
}

// ---- authentication ----

static TOKENS: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn supabase() -> Option<(String, String)> {
    let url = crate::config::env("YTS_SUPABASE_URL").unwrap_or_else(|| crate::config::DEFAULT_CENTRAL_BASE.trim_end_matches("/functions/v1").to_string());
    let key = crate::config::env("YTS_SUPABASE_ANON_KEY").or_else(|| crate::config::env("YTS_SUPABASE_SERVICE_KEY"))?;
    Some((url.trim_end_matches('/').to_string(), key))
}

async fn user_from_token(state: &AppState, token: &str) -> Result<String, InstantError> {
    let digest = hex::encode(Sha256::digest(token.as_bytes()));
    if let Some((id, at)) = TOKENS.lock().unwrap_or_else(|p| p.into_inner()).get(&digest).cloned()
        && at.elapsed() < Duration::from_secs(60)
    {
        return Ok(id);
    }
    let (url, key) = supabase().ok_or_else(|| internal("Supabase credentials are not configured"))?;
    let response = state
        .http
        .get(format!("{url}/auth/v1/user"))
        .bearer_auth(token)
        .header("apikey", key)
        .timeout(Duration::from_secs(10))
        .send()
        .await
        .map_err(internal)?;
    if !response.status().is_success() {
        return Err(unauthorized());
    }
    let user: Value = response.json().await.map_err(internal)?;
    let id = str_of(&user, "id").to_string();
    if uuid::Uuid::parse_str(&id).is_err() {
        return Err(unauthorized());
    }
    let active = state.db.query("select public.dashboard_account_is_active($1::uuid) as active", params![&id]).await.map_err(internal)?;
    if active.first().and_then(|r| r.get("active")).and_then(Value::as_bool) == Some(false) {
        return Err(InstantError::new(403, "ACCOUNT_SUSPENDED", "This account is suspended.", "Contact support."));
    }
    let mut cache = TOKENS.lock().unwrap_or_else(|p| p.into_inner());
    if cache.len() > 10_000 {
        cache.clear();
    }
    cache.insert(digest, (id.clone(), Instant::now()));
    Ok(id)
}

async fn authenticate(state: &AppState, headers: &HeaderMap, method: &Method, uri: &axum::http::Uri) -> Result<String, InstantError> {
    if let Some(token) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")) {
        return user_from_token(state, token.trim()).await;
    }
    let req = crate::http::Req { method: method.clone(), uri: uri.clone(), headers: headers.clone(), body: Default::default() };
    match crate::session::require_session(state, &req).await {
        Ok(user) => {
            if !matches!(*method, Method::GET | Method::HEAD)
                && let Some(r) = crate::instance_access::assert_same_origin(state, &req)
            {
                let _ = r;
                return Err(InstantError::new(403, "FORBIDDEN", "Cross-site request refused.", "Use the dashboard."));
            }
            Ok(user.id)
        }
        Err(_) => Err(unauthorized()),
    }
}

// ---- CORS ----

fn allowed_origin(origin: &str) -> bool {
    let list = crate::config::env("INSTANT_CORS_ORIGINS").unwrap_or_else(|| "https://dash.kmerhosting.com,https://dash-test.kmerhosting.com".into());
    list.split(',').map(str::trim).any(|o| !o.is_empty() && o == origin)
}

/// Adds the CORS headers for an allowed origin; answers preflight requests.
pub async fn cors(request: Request, next: axum::middleware::Next) -> Response {
    let origin = request.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_string);
    let allowed = origin.as_deref().filter(|o| allowed_origin(o)).map(str::to_string);
    let mut response = if request.method() == Method::OPTIONS { StatusCode::NO_CONTENT.into_response() } else { next.run(request).await };
    if let Some(o) = allowed
        && let Ok(v) = HeaderValue::from_str(&o)
    {
        let h = response.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, v);
        h.insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, PATCH, DELETE, OPTIONS"));
        h.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("authorization, content-type"));
        h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
        h.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}

// ---- JSON views ----

fn project_json(p: &Value, with_env: bool) -> Value {
    let domain = opt_str(p, "domain");
    let mut out = json!({
        "id": p.get("id"), "name": p.get("name"), "slug": p.get("slug"), "domain": domain,
        "url": domain.as_ref().map(|d| format!("https://{d}")), "freeAddress": domain.as_deref().is_some_and(crate::domain_proxy::is_protected_zone_domain),
        "domainSetup": p.get("domainSetup"), "hostId": p.get("hostId"), "sourceType": p.get("sourceType"),
        "gitUrl": p.get("gitUrl"), "gitBranch": p.get("gitBranch"), "hasGitToken": p.get("gitTokenEnc").is_some_and(|v| !v.is_null()),
        "hasToken": p.get("gitTokenEnc").is_some_and(|v| !v.is_null()),
        "rootDir": p.get("rootDir"), "framework": p.get("framework"), "runtime": p.get("runtime"), "buildCmd": p.get("buildCmd"),
        "startCmd": p.get("startCmd"), "outputDir": p.get("outputDir"), "port": p.get("port"), "status": p.get("status"),
        "statusReason": p.get("statusReason"), "errorCode": p.get("errorCode"), "diskBytes": num_of(p, "diskBytes") as u64,
        "suspendedByAdmin": p.get("suspendedByAdmin"), "createdAt": p.get("createdAt"), "updatedAt": p.get("updatedAt"),
    });
    if with_env {
        let env: serde_json::Map<String, Value> = p
            .get("env")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), json!(v.as_str().and_then(crypto::decrypt).unwrap_or_default()))).collect())
            .unwrap_or_default();
        out["env"] = json!(env);
    }
    out
}

const VIEW_COLUMNS: &str = r#"id,user_id as "userId",name,slug,host_id as "hostId",domain,source_type as "sourceType",git_url as "gitUrl",git_branch as "gitBranch",
  git_token_enc as "gitTokenEnc",root_dir as "rootDir",framework,runtime,build_cmd as "buildCmd",start_cmd as "startCmd",output_dir as "outputDir",port,env,
  status,status_reason as "statusReason",error_code as "errorCode",disk_bytes::text as "diskBytes",suspended_by_admin as "suspendedByAdmin",
  created_at as "createdAt",updated_at as "updatedAt",
  (select jsonb_build_object('domain',d.domain,'status',d.status,'reason',d.reason,'found',d.found,'ipv4',host(h.public_ipv4),
      'checkedAt',d.checked_at,'expiresAt',d.expires_at)
     from public.instant_domains d join public.yts_hosts h on h.id=d.host_id
    where d.project_id=instant_projects.id and (d.status<>'released' or d.reason='record_removed') order by d.created_at desc limit 1) as "domainSetup""#;

const DEPLOYMENT_COLUMNS: &str = r#"id,project_id as "projectId",trigger,status,error_code as "errorCode",error_message as "errorMessage",fix_hint as "fixHint",
  detected,created_at as "createdAt",started_at as "startedAt",finished_at as "finishedAt""#;

const DATABASE_COLUMNS: &str =
    r#"id,engine,status,status_reason as "statusReason",size_bytes::text as "sizeBytes",env_keys as "envKeys",created_at as "createdAt""#;

async fn owned(state: &AppState, user: &str, id: &str) -> Result<Value, InstantError> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(not_found());
    }
    state
        .db
        .query(&format!("select {VIEW_COLUMNS} from public.instant_projects where id=$1 and user_id=$2 and deleted_at is null"), params![id, user])
        .await
        .map_err(internal)?
        .into_first()
        .ok_or_else(not_found)
}

fn db_json(d: &Value) -> Value {
    json!({ "id": d.get("id"), "engine": d.get("engine"), "status": d.get("status"), "statusReason": d.get("statusReason"),
        "sizeBytes": num_of(d, "sizeBytes") as u64, "envKeys": d.get("envKeys"), "createdAt": d.get("createdAt") })
}

// ---- handlers ----

fn respond_result(r: Res) -> Response {
    r.unwrap_or_else(|e| e.response())
}

pub async fn quota_get(State(state): State<AppState>, request: Request) -> Response {
    respond_result(
        async move {
            let user = { let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone()); authenticate(&state, &h, &m, &u).await? };
            let q = quota::usage(&state.db, &user).await.map_err(internal)?;
            let projects = quota::projects(&state.db, &user).await.map_err(internal)?;
            ok(200, json!({ "usedBytes": q.used, "limitBytes": q.limit, "projects": projects, "projectLimit": limits::PROJECTS_PER_USER, "plan": "free", "pro": { "available": false, "limitBytes": limits::PRO_QUOTA_BYTES, "priceUsd": 5 } }))
        }
        .await,
    )
}

pub async fn list(State(state): State<AppState>, request: Request) -> Response {
    respond_result(
        async move {
            let user = {
                let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
                authenticate(&state, &h, &m, &u).await?
            };
            let rows = state
                .db
                .query(
                    &format!("select {VIEW_COLUMNS} from public.instant_projects where user_id=$1 and deleted_at is null order by created_at desc"),
                    params![&user],
                )
                .await
                .map_err(internal)?;
            ok(200, json!({ "projects": rows.rows.iter().map(|p| project_json(p, false)).collect::<Vec<_>>() }))
        }
        .await,
    )
}

pub async fn detail(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    respond_result(
        async move {
            let user = { let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone()); authenticate(&state, &h, &m, &u).await? };
            let p = owned(&state, &user, &id).await?;
            let deployments =
                state.db.query(&format!("select {DEPLOYMENT_COLUMNS} from public.instant_deployments where project_id=$1 order by created_at desc limit 20"), params![&id]).await.map_err(internal)?;
            let dbs = state.db.query(&format!("select {DATABASE_COLUMNS} from public.instant_databases where project_id=$1 order by created_at"), params![&id]).await.map_err(internal)?;
            let attached: Vec<String> = dbs.rows.iter().map(|d| str_of(d, "engine").to_string()).collect();
            let suggested: Vec<Value> = deployments
                .rows
                .iter()
                .find_map(|d| d.get("detected").and_then(|x| x.get("databases")).and_then(Value::as_array).cloned())
                .unwrap_or_default()
                .into_iter()
                .filter(|e| e.as_str().is_some_and(|e| !attached.iter().any(|a| a == e)))
                .collect();
            ok(200, json!({ "project": project_json(&p, true), "deployments": deployments.rows, "databases": dbs.rows.iter().map(db_json).collect::<Vec<_>>(), "suggestedDatabases": suggested }))
        }
        .await,
    )
}

/// Rate limits and quota before any new deployment. `old_bytes`: the size of the project it replaces.
async fn admit(state: &AppState, user: &str, old_bytes: u64) -> Result<quota::Quota, InstantError> {
    let r = state
        .db
        .query(
            "select count(*) filter (where created_at > now() - interval '1 hour')::text as hour,
                    count(*) filter (where status in ('queued','building'))::text as active
               from public.instant_deployments where user_id=$1 and created_at > now() - interval '1 day'",
            params![user],
        )
        .await
        .map_err(internal)?
        .into_first()
        .unwrap_or_default();
    if num_of(&r, "hour") as i64 >= limits::DEPLOYS_PER_HOUR {
        return Err(InstantError::new(429, "RATE_LIMITED", "You reached 10 deploys in the last hour.", "Wait a little, then deploy again."));
    }
    if num_of(&r, "active") as i64 >= limits::CONCURRENT_BUILDS_PER_USER {
        return Err(InstantError::new(429, "TOO_MANY_BUILDS", "You already have 3 builds running.", "Wait for one of them to finish."));
    }
    let q = quota::usage(&state.db, user).await.map_err(internal)?;
    if q.room_for(old_bytes) == 0 {
        return Err(codes::quota(q.used, q.limit));
    }
    Ok(q)
}

struct Upload {
    path: String,
    kind: archive::Kind,
    fields: HashMap<String, String>,
}

/// Streams the multipart `file` field to the upload folder (500 MB cap), checks its kind by
/// content and, for zip and tar archives, its index. Other fields are returned as text. For a new
/// project the `domain` field comes first: without it nothing is received.
async fn receive_upload(request: Request, remaining_quota: u64, new_project: bool) -> Result<Upload, InstantError> {
    let mut multipart = axum::extract::Multipart::from_request(request, &()).await.map_err(|_| {
        InstantError::new(400, "INVALID_UPLOAD", "The upload could not be read.", "Send the archive as multipart/form-data in a field named file.")
    })?;
    let dir = engine::upload_dir();
    tokio::fs::create_dir_all(&dir).await.map_err(internal)?;
    let tmp = format!("{dir}/{}.part", uuid::Uuid::new_v4());
    let mut fields = HashMap::new();
    let mut got_file = false;
    let cap = limits::UPLOAD_MAX_BYTES.min(remaining_quota.max(1));
    let result: Result<(), InstantError> = async {
        while let Some(mut field) =
            multipart.next_field().await.map_err(|_| InstantError::new(400, "INVALID_UPLOAD", "The upload was interrupted.", "Try again."))?
        {
            let name = field.name().unwrap_or("").to_string();
            if name == "file" && !got_file {
                if new_project {
                    domains::parse(fields.get("domain").map(String::as_str))?;
                }
                got_file = true;
                let mut f = tokio::fs::OpenOptions::new().create_new(true).write(true).open(&tmp).await.map_err(internal)?;
                let mut written: u64 = 0;
                while let Some(chunk) =
                    field.chunk().await.map_err(|_| InstantError::new(400, "INVALID_UPLOAD", "The upload was interrupted.", "Try again."))?
                {
                    written += chunk.len() as u64;
                    if written > limits::UPLOAD_MAX_BYTES {
                        return Err(codes::too_large("The archive", "500 MB"));
                    }
                    if written > cap {
                        return Err(codes::quota(0, cap));
                    }
                    f.write_all(&chunk).await.map_err(internal)?;
                }
                f.flush().await.map_err(internal)?;
            } else if fields.len() < 10 {
                let text = field.text().await.unwrap_or_default();
                fields.insert(name, text.chars().take(2000).collect());
            }
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(e);
    }
    if !got_file {
        return Err(InstantError::new(400, "ARCHIVE_REQUIRED", "No archive was uploaded.", "Drop a .zip, .tar.gz, .7z or .rar file of your project."));
    }
    let checked = {
        let tmp = tmp.clone();
        tokio::task::spawn_blocking(move || -> Result<archive::Kind, InstantError> {
            use std::io::Read;
            let mut head = [0u8; 512];
            let n = std::fs::File::open(&tmp).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
            let kind = archive::sniff(&head[..n]).ok_or_else(codes::unsupported_archive)?;
            if !kind.listed_in_sandbox() {
                let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(1);
                archive::check_entries(&archive::list_local(std::path::Path::new(&tmp), kind)?, size)?;
            }
            Ok(kind)
        })
        .await
        .map_err(internal)?
    };
    let kind = match checked {
        Ok(k) => k,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
    };
    let path = format!("{}.{}", tmp.trim_end_matches(".part"), kind.extension());
    tokio::fs::rename(&tmp, &path).await.map_err(internal)?;
    Ok(Upload { path, kind, fields })
}

fn clean_name(raw: Option<&str>, fallback: &str) -> String {
    let n: String = raw.unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(64).collect();
    if n.is_empty() { fallback.chars().take(64).collect() } else { n }
}

fn clean_root_dir(raw: Option<&str>) -> Result<String, InstantError> {
    let r = raw.unwrap_or("").trim().trim_matches('/');
    let parts = archive::components(r)
        .map_err(|_| InstantError::new(400, "INVALID_ROOT_DIR", "The root directory is not valid.", "Use a folder path inside the project, like apps/web."))?;
    if parts.iter().any(|p| p.starts_with('.') || p.len() > 100) || parts.len() > 8 {
        return Err(InstantError::new(400, "INVALID_ROOT_DIR", "The root directory is not valid.", "Use a folder path inside the project, like apps/web."));
    }
    Ok(parts.join("/"))
}

pub async fn create(State(state): State<AppState>, request: Request) -> Response {
    respond_result(create_inner(state, request).await)
}

async fn create_inner(state: AppState, request: Request) -> Res {
    let user = {
        let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
        authenticate(&state, &h, &m, &u).await?
    };
    if quota::projects(&state.db, &user).await.map_err(internal)? >= limits::PROJECTS_PER_USER {
        return Err(codes::project_limit());
    }
    let q = admit(&state, &user, 0).await?;
    let is_multipart = request.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("multipart/form-data"));
    let (source_type, upload, git_url, branch, token, root_dir, name, domain, shown) = if is_multipart {
        let upload = receive_upload(request, q.remaining(), true).await?;
        let root = clean_root_dir(upload.fields.get("rootDir").map(String::as_str));
        let root = match root {
            Ok(r) => r,
            Err(e) => {
                let _ = tokio::fs::remove_file(&upload.path).await;
                return Err(e);
            }
        };
        let name = clean_name(upload.fields.get("name").map(String::as_str), "my-project");
        let (domain, shown) = (upload.fields.get("domain").cloned(), upload.fields.get("hostId").cloned());
        ("zip", Some(upload), None, None, None, root, name, domain, shown)
    } else {
        let bytes =
            axum::body::to_bytes(request.into_body(), 64 * 1024).await.map_err(|_| InstantError::new(400, "INVALID_BODY", "The request is too large.", ""))?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| InstantError::new(400, "INVALID_BODY", "Send JSON or a multipart upload.", ""))?;
        domains::parse(opt_str(&body, "domain").as_deref())?;
        let url = git::validate_url(str_of(&body, "gitUrl"))?;
        let branch = opt_str(&body, "branch").map(|b| b.trim().to_string()).filter(|b| !b.is_empty());
        if branch.as_deref().is_some_and(|b| !git::valid_branch(b)) {
            return Err(InstantError::new(400, "INVALID_BRANCH", "This branch name is not valid.", "Use the exact branch name, like main."));
        }
        let token = opt_str(&body, "token").map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        if token.as_deref().is_some_and(|t| !git::valid_token(t)) {
            return Err(InstantError::new(400, "INVALID_TOKEN", "This access token is not valid.", "Paste the personal access token without spaces."));
        }
        let repo = url.rsplit('/').next().unwrap_or("project").trim_end_matches(".git").to_string();
        let root = clean_root_dir(opt_str(&body, "rootDir").as_deref())?;
        let name = clean_name(opt_str(&body, "name").as_deref(), &repo);
        ("git", None, Some(url), branch, token, root, name, opt_str(&body, "domain"), opt_str(&body, "hostId"))
    };
    let created = create_rows(&state, &user, source_type, upload.as_ref(), git_url, branch, token, root_dir, name, domain, shown).await;
    match created {
        Ok(v) => ok(202, v),
        Err(e) => {
            if let Some(u) = upload {
                let _ = tokio::fs::remove_file(&u.path).await;
            }
            Err(e)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn create_rows(
    state: &AppState,
    user: &str,
    source_type: &str,
    upload: Option<&Upload>,
    git_url: Option<String>,
    branch: Option<String>,
    token: Option<String>,
    root_dir: String,
    name: String,
    domain: Option<String>,
    shown_host: Option<String>,
) -> Result<Value, InstantError> {
    let token_enc = match token {
        Some(t) => Some(crypto::encrypt(&t).ok_or_else(|| internal("INSTANT_SECRET_KEY is not configured"))?),
        None => None,
    };
    let host = pick_host(state, shown_host.as_deref()).await?;
    let request = domains::examine(state, user, domain.as_deref(), &host, None).await?;
    let zone = host.free_zone();
    let names = slug::nginx_server_names(&host).await;
    let client = state.db.connect_client().await.map_err(internal)?;
    client.begin().await.map_err(internal)?;
    let work = async {
        // One creation at a time for an account: two requests together cannot pass the limit.
        client.query("select pg_advisory_xact_lock(hashtextextended('instant_projects:' || $1, 0))", params![user]).await?;
        let held = client.query(quota::PROJECTS_SQL, params![user]).await?.into_first().unwrap_or_default();
        if num_of(&held, "projects") as i64 >= limits::PROJECTS_PER_USER {
            return Ok(None);
        }
        let s = slug::reserve(&client, &zone, &names).await?;
        let p = client
            .query(
                "insert into public.instant_projects (user_id,name,slug,host_id,source_type,git_url,git_branch,git_token_enc,root_dir,status)
                 values ($1,$2,$3,$4,$5,$6,$7,$8,$9,'queued') returning id",
                params![user, &name, &s, &host.id, source_type, git_url, branch, token_enc, &root_dir],
            )
            .await?
            .into_first()
            .ok_or_else(|| crate::error::Error::msg("insert failed"))?;
        domains::insert(&client, str_of(&p, "id"), user, &host.id, &request).await?;
        let d = client
            .query(
                "insert into public.instant_deployments (project_id,user_id,trigger,source_object) values ($1,$2,$3,$4) returning id",
                params![str_of(&p, "id"), user, if source_type == "git" { "git" } else { "upload" }, upload.map(|u| u.path.clone())],
            )
            .await?
            .into_first()
            .ok_or_else(|| crate::error::Error::msg("insert failed"))?;
        Ok::<Option<(String, String)>, crate::error::Error>(Some((str_of(&p, "id").to_string(), str_of(&d, "id").to_string())))
    }
    .await;
    let (project_id, deployment_id) = match work {
        Ok(None) => {
            client.rollback().await;
            return Err(codes::project_limit());
        }
        Ok(Some(v)) => {
            client.commit().await.map_err(internal)?;
            super::worker::wake();
            domains::wake();
            v
        }
        Err(e) => {
            client.rollback().await;
            if e.message.contains(crate::routes::orders::ACCOUNT_UNDER_REVIEW) {
                return Err(InstantError::new(403, "ACCOUNT_UNDER_REVIEW", crate::routes::orders::ACCOUNT_UNDER_REVIEW_TEXT, ""));
            }
            return Err(internal(e));
        }
    };
    let _ = upload.map(|u| u.kind);
    let p = owned(state, user, &project_id).await?;
    let d =
        state.db.query(&format!("select {DEPLOYMENT_COLUMNS} from public.instant_deployments where id=$1"), params![&deployment_id]).await.map_err(internal)?;
    Ok(json!({ "project": project_json(&p, true), "deployment": d.into_first() }))
}

async fn pick_host(state: &AppState, shown: Option<&str>) -> Result<crate::hosts::HostRef, InstantError> {
    placement::pick_host(state, shown)
        .await
        .map_err(|_| InstantError::new(503, "NO_CAPACITY", "No server has room for a new project right now.", "Try again later."))
}

/// Where the A record of a new project's domain must point.
pub async fn domain_target(State(state): State<AppState>, request: Request) -> Response {
    let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
    respond_result(
        async move {
            authenticate(&state, &h, &m, &u).await?;
            let host = pick_host(&state, None).await?;
            ok(200, json!({ "hostId": host.id, "ipv4": domains::host_ipv4(&host)? }))
        }
        .await,
    )
}

async fn small_json(request: Request) -> Result<Value, InstantError> {
    let bytes =
        axum::body::to_bytes(request.into_body(), 4 * 1024).await.map_err(|_| InstantError::new(413, "INVALID_BODY", "The request is too large.", ""))?;
    Ok(serde_json::from_slice(&bytes).unwrap_or_default())
}

/// What the page checks before it sends an archive: the same rules as the creation. Changes nothing.
pub async fn domain_check(State(state): State<AppState>, request: Request) -> Response {
    let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
    respond_result(
        async move {
            let user = authenticate(&state, &h, &m, &u).await?;
            domains::assert_not_too_fast(&user)?;
            let body = small_json(request).await?;
            let host = pick_host(&state, opt_str(&body, "hostId").as_deref()).await?;
            let found = domains::examine(&state, &user, opt_str(&body, "domain").as_deref(), &host, None).await?;
            ok(200, json!({ "domain": found.domain, "status": found.status, "hostId": host.id, "ipv4": domains::host_ipv4(&host)? }))
        }
        .await,
    )
}

/// `{domain}`: asks for a domain (the first one, another one, or the same one again once a request
/// is over). `{}`: looks at the current request now.
pub async fn domain_set(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
    respond_result(
        async move {
            let user = authenticate(&state, &h, &m, &u).await?;
            let p = owned(&state, &user, &id).await?;
            if matches!(str_of(&p, "status"), "deleting" | "suspended") {
                return Err(InstantError::new(409, "NOT_AVAILABLE", "The domain of this project cannot be changed now.", ""));
            }
            domains::assert_not_too_fast(&user)?;
            let body = small_json(request).await?;
            match opt_str(&body, "domain") {
                None => {
                    if !domains::check_now(&state, &id).await.map_err(internal)? {
                        return Err(domains::refusals::required());
                    }
                }
                Some(raw) => {
                    let host = crate::hosts::get(&state.db, str_of(&p, "hostId")).await.map_err(internal)?;
                    let asked = domains::examine(&state, &user, Some(&raw), &host, Some(&id)).await?;
                    domains::replace(&state, &p, &user, &asked).await.map_err(internal)?;
                }
            }
            ok(202, json!({ "project": project_json(&owned(&state, &user, &id).await?, true) }))
        }
        .await,
    )
}

pub async fn update(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    respond_result(
        async move {
            let user = {
                let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
                authenticate(&state, &h, &m, &u).await?
            };
            let p = owned(&state, &user, &id).await?;
            if str_of(&p, "status") == "deleting" {
                return Err(not_found());
            }
            let bytes = axum::body::to_bytes(request.into_body(), 256 * 1024)
                .await
                .map_err(|_| InstantError::new(413, "INVALID_BODY", "The request is too large.", ""))?;
            let body: Value = serde_json::from_slice(&bytes).map_err(|_| InstantError::new(400, "INVALID_BODY", "Send a JSON object.", ""))?;
            let text = |k: &str, max: usize| -> Result<Option<Option<String>>, InstantError> {
                match body.get(k) {
                    None => Ok(None),
                    Some(Value::Null) => Ok(Some(None)),
                    Some(Value::String(s)) if s.chars().count() <= max => Ok(Some(Some(s.trim().to_string()).filter(|s| !s.is_empty()))),
                    _ => Err(InstantError::new(400, "INVALID_FIELD", format!("{k} is not valid."), format!("Use text of at most {max} characters."))),
                }
            };
            let mut sets: Vec<String> = Vec::new();
            let mut values: Vec<P> = vec![P::from(&id)];
            let mut push = |col: &str, v: P| {
                values.push(v);
                sets.push(format!("{col}=${}", values.len()));
            };
            if let Some(Some(n)) = text("name", 64)? {
                push("name", P::from(clean_name(Some(&n), "my-project")));
            }
            for (key, col) in [("buildCmd", "build_cmd"), ("startCmd", "start_cmd"), ("outputDir", "output_dir")] {
                if let Some(v) = text(key, 1000)? {
                    push(col, P::from(v));
                }
            }
            if let Some(v) = text("rootDir", 300)? {
                push("root_dir", P::from(clean_root_dir(v.as_deref())?));
            }
            if let Some(v) = text("branch", 200)? {
                if v.as_deref().is_some_and(|b| !git::valid_branch(b)) {
                    return Err(InstantError::new(400, "INVALID_BRANCH", "This branch name is not valid.", "Use the exact branch name, like main."));
                }
                push("git_branch", P::from(v));
            }
            if let Some(v) = text("token", 512)? {
                let enc = match v {
                    Some(t) if git::valid_token(&t) => Some(crypto::encrypt(&t).ok_or_else(|| internal("INSTANT_SECRET_KEY is not configured"))?),
                    Some(_) => return Err(InstantError::new(400, "INVALID_TOKEN", "This access token is not valid.", "Paste the token without spaces.")),
                    None => None,
                };
                push("git_token_enc", P::from(enc));
            }
            if let Some(env) = body.get("env") {
                let Some(changes) = env.as_object() else {
                    return Err(InstantError::new(400, "INVALID_ENV", "env must be an object of KEY: value (null removes a key).", ""));
                };
                // The object is the new full set (the dash sends every variable); null removes a key.
                let old = p.get("env").and_then(Value::as_object).cloned().unwrap_or_default();
                let mut current = serde_json::Map::new();
                for (k, v) in changes {
                    if !engine::valid_env_key(k) || k == "PORT" {
                        return Err(InstantError::new(
                            400,
                            "INVALID_ENV",
                            format!("{k} is not a valid variable name."),
                            "Use letters, digits and _, not starting with a digit. PORT is set by the platform.",
                        ));
                    }
                    match v {
                        Value::Null => {
                            current.remove(k);
                        }
                        Value::String(s)
                            if s.len() <= 32 * 1024 && old.get(k).and_then(Value::as_str).and_then(crypto::decrypt).as_deref() == Some(s.as_str()) =>
                        {
                            current.insert(k.clone(), old[k].clone());
                        }
                        Value::String(s) if s.len() <= 32 * 1024 => {
                            current.insert(k.clone(), json!(crypto::encrypt(s).ok_or_else(|| internal("INSTANT_SECRET_KEY is not configured"))?));
                        }
                        _ => return Err(InstantError::new(400, "INVALID_ENV", format!("The value of {k} is not valid."), "Values are text of at most 32 KB.")),
                    }
                }
                if current.len() > 100 {
                    return Err(InstantError::new(400, "INVALID_ENV", "A project has at most 100 variables.", ""));
                }
                push("env", P::json(&Value::Object(current)));
            }
            if sets.is_empty() {
                let mut v = project_json(&p, true);
                v["redeployRequired"] = json!(false);
                v["project"] = project_json(&p, true);
                return ok(200, v);
            }
            let sql = format!("update public.instant_projects set {}, updated_at=now() where id=$1", sets.join(", "));
            state.db.query(&sql, values).await.map_err(internal)?;
            let p = owned(&state, &user, &id).await?;
            let redeploy = ["env", "buildCmd", "startCmd", "outputDir", "rootDir", "branch", "token"].iter().any(|k| body.get(*k).is_some());
            // The project itself at the top level (what the dash reads), plus `project` for clients of the spec.
            let mut v = project_json(&p, true);
            v["redeployRequired"] = json!(redeploy);
            v["project"] = project_json(&p, true);
            ok(200, v)
        }
        .await,
    )
}

pub async fn redeploy(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    respond_result(
        async move {
            let user = { let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone()); authenticate(&state, &h, &m, &u).await? };
            let p = owned(&state, &user, &id).await?;
            if matches!(str_of(&p, "status"), "deleting" | "suspended") {
                return Err(InstantError::new(409, "NOT_DEPLOYABLE", "This project cannot be deployed right now.", "A suspended project can be redeployed once support lifts the suspension."));
            }
            let old = num_of(&p, "diskBytes") as u64;
            let q = admit(&state, &user, old).await?;
            let source = if str_of(&p, "sourceType") == "git" {
                None
            } else {
                let is_multipart = request.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("multipart/form-data"));
                if !is_multipart {
                    return Err(InstantError::new(400, "ARCHIVE_REQUIRED", "Upload the new version of your project.", "Drop a new archive to redeploy an uploaded project."));
                }
                Some(receive_upload(request, q.room_for(old), false).await?.path)
            };
            let d = state
                .db
                .query(
                    &format!("insert into public.instant_deployments (project_id,user_id,trigger,source_object) values ($1,$2,'redeploy',$3) returning {DEPLOYMENT_COLUMNS}"),
                    params![&id, &user, source.clone()],
                )
                .await;
            match d {
                Ok(d) => {
                    super::worker::wake();
                    ok(202, json!({ "deployment": d.into_first() }))
                }
                Err(e) => {
                    if let Some(s) = source {
                        let _ = tokio::fs::remove_file(s).await;
                    }
                    Err(internal(e))
                }
            }
        }
        .await,
    )
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    respond_result(
        async move {
            let user = {
                let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
                authenticate(&state, &h, &m, &u).await?
            };
            owned(&state, &user, &id).await?;
            state.db.query("update public.instant_projects set status='deleting', updated_at=now() where id=$1", params![&id]).await.map_err(internal)?;
            state
                .db
                .query("update public.instant_deployments set status='canceled', finished_at=now() where project_id=$1 and status='queued'", params![&id])
                .await
                .map_err(internal)?;
            super::worker::wake();
            ok(202, json!({ "ok": true }))
        }
        .await,
    )
}

pub async fn logs(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    let r = async move {
        let user = {
            let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
            authenticate(&state, &h, &m, &u).await?
        };
        if uuid::Uuid::parse_str(&id).is_err() {
            return Err(not_found());
        }
        let row = state
            .db
            .query("select log_text as log, status from public.instant_deployments where id=$1 and user_id=$2", params![&id, &user])
            .await
            .map_err(internal)?
            .into_first()
            .ok_or_else(not_found)?;
        let mut response = Response::new(Body::from(str_of(&row, "log").to_string()));
        let h = response.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        if let Ok(v) = HeaderValue::from_str(str_of(&row, "status")) {
            h.insert("x-deployment-status", v);
        }
        Ok(response)
    }
    .await;
    respond_result(r)
}

pub async fn database_create(State(state): State<AppState>, Path(id): Path<String>, request: Request) -> Response {
    respond_result(
        async move {
            let user = { let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone()); authenticate(&state, &h, &m, &u).await? };
            let p = owned(&state, &user, &id).await?;
            if matches!(str_of(&p, "status"), "deleting" | "suspended") {
                return Err(InstantError::new(409, "NOT_AVAILABLE", "Databases cannot be added to this project now.", ""));
            }
            let bytes = axum::body::to_bytes(request.into_body(), 16 * 1024).await.map_err(|_| InstantError::new(400, "INVALID_BODY", "", ""))?;
            let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let engine_name = str_of(&body, "engine").to_lowercase();
            let engine_name = match engine_name.as_str() {
                "postgresql" => "postgres".to_string(),
                "mariadb" => "mysql".to_string(),
                "mongo" => "mongodb".to_string(),
                other => other.to_string(),
            };
            if !super::databases::ENGINES.contains(&engine_name.as_str()) {
                return Err(InstantError::new(400, "INVALID_ENGINE", "Choose PostgreSQL, MySQL, MongoDB or Redis.", "engine: postgres | mysql | mongodb | redis"));
            }
            let q = quota::usage(&state.db, &user).await.map_err(internal)?;
            q.check(150 * super::MB)?;
            let row = state
                .db
                .query(
                    &format!("insert into public.instant_databases (project_id,engine,container) values ($1,$2,$3) on conflict (project_id,engine) do nothing returning {DATABASE_COLUMNS}"),
                    params![&id, &engine_name, super::databases::container_name(str_of(&p, "slug"), &engine_name)],
                )
                .await
                .map_err(internal)?
                .into_first()
                .ok_or_else(|| InstantError::new(409, "ALREADY_EXISTS", "This project already has this database.", ""))?;
            super::worker::wake();
            let mut v = db_json(&row);
            v["redeployRequired"] = json!(true);
            v["database"] = db_json(&row);
            ok(202, v)
        }
        .await,
    )
}

pub async fn database_delete(State(state): State<AppState>, Path((id, db_id)): Path<(String, String)>, request: Request) -> Response {
    respond_result(
        async move {
            let user = {
                let (h, m, u) = (request.headers().clone(), request.method().clone(), request.uri().clone());
                authenticate(&state, &h, &m, &u).await?
            };
            owned(&state, &user, &id).await?;
            if uuid::Uuid::parse_str(&db_id).is_err() {
                return Err(not_found());
            }
            let updated = state
                .db
                .query(
                    "update public.instant_databases set status='deleting', updated_at=now() where id=$1 and project_id=$2 returning id",
                    params![&db_id, &id],
                )
                .await
                .map_err(internal)?;
            if updated.rows.is_empty() {
                return Err(InstantError::new(404, "NOT_FOUND", "This database does not exist.", ""));
            }
            super::worker::wake();
            ok(202, json!({ "ok": true, "redeployRequired": true }))
        }
        .await,
    )
}

/// Answers 413 with the spec's error shape (the body limit layer answers plain text).
pub fn upload_limit() -> usize {
    (limits::UPLOAD_MAX_BYTES + 2 * super::MB) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_dirs_stay_inside_the_project() {
        assert_eq!(clean_root_dir(Some("/apps/web/")).unwrap(), "apps/web");
        assert_eq!(clean_root_dir(None).unwrap(), "");
        for bad in ["../x", "a/../../b", ".git", "a/.env"] {
            assert!(clean_root_dir(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn cors_only_for_the_dash() {
        if std::env::var("INSTANT_CORS_ORIGINS").is_ok() {
            return;
        }
        assert!(allowed_origin("https://dash.kmerhosting.com"));
        assert!(!allowed_origin("https://evil.example"));
        assert!(!allowed_origin("null"));
    }

    #[test]
    fn project_views_never_show_secrets() {
        let p = json!({ "id": "x", "domain": "shop.example.com", "gitTokenEnc": "v1:abc", "env": { "A": "v1:zzz" }, "diskBytes": "12" });
        let v = project_json(&p, false);
        assert_eq!(v["hasGitToken"], json!(true));
        assert!(!v.to_string().contains("v1:abc"));
        assert!(v.get("env").is_none());
        assert_eq!(v["url"], json!("https://shop.example.com"));
        assert_eq!(v["freeAddress"], json!(false));
        assert_eq!(v["diskBytes"], json!(12));
        // Not verified yet: no address to show.
        let v = project_json(&json!({ "id": "x", "domain": null, "domainSetup": { "status": "waiting" } }), false);
        assert_eq!((&v["domain"], &v["url"]), (&Value::Null, &Value::Null));
        assert_eq!(v["domainSetup"]["status"], json!("waiting"));
    }
}
