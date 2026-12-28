//! The Instant Deploy worker (in the portal process, started with the other workers): runs queued
//! deployments (at most GLOBAL_CONCURRENT_BUILDS at once, one per project), creates and deletes
//! databases, deletes projects, applies admin suspend / unsuspend, and refreshes disk usage.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::sync::Notify;

use crate::error::Result;
use crate::params;
use crate::state::AppState;
use crate::util::str_of;

use super::{databases, engine, limits};

static RUNNING: AtomicUsize = AtomicUsize::new(0);
/// Set by the routes that leave work for the worker, so that it starts at once.
static WAKE: LazyLock<Notify> = LazyLock::new(Notify::new);
/// Between two rounds while there is work, and between two checks while there is none.
const INTERVAL: Duration = Duration::from_secs(5);
const IDLE_INTERVAL: Duration = Duration::from_secs(15);
const SIZE_REFRESH: Duration = Duration::from_secs(30 * 60);

/// A missing table (migration not applied yet) is not an error worth logging every 5 seconds.
fn missing_table(e: &crate::error::Error) -> bool {
    e.code() == "42P01"
}

/// Starts the next round now: a deployment, a database or a deletion was just requested.
pub fn wake() {
    WAKE.notify_one();
}

/// One small question instead of the six queries of a round, which is almost always empty.
async fn has_work(state: &AppState) -> Result<bool> {
    let row = state
        .db
        .query(
            "select (exists(select 1 from public.instant_deployments where status='queued')
                  or exists(select 1 from public.instant_projects where deleted_at is null and (status='deleting'
                       or (status='suspended' and runtime_state='running')
                       or (status='live' and runtime_state='stopped' and container is not null)))
                  or exists(select 1 from public.instant_databases where status in ('creating','deleting'))) as work",
            params![],
        )
        .await?
        .into_first();
    Ok(row.as_ref().and_then(|r| r.get("work")).is_some_and(crate::util::truthy))
}

async fn claim(state: &AppState) -> Result<Option<String>> {
    let row = state
        .db
        .query(
            "update public.instant_deployments set status='building', started_at=now()
              where id = (select d.id from public.instant_deployments d join public.instant_projects p on p.id=d.project_id
                           where d.status='queued' and p.deleted_at is null and p.status <> 'deleting'
                             and not exists (select 1 from public.instant_deployments b where b.project_id=d.project_id and b.status='building')
                           order by d.created_at for update of d skip locked limit 1)
              returning id",
            params![],
        )
        .await?
        .into_first();
    if let Some(r) = &row {
        state
            .db
            .query(
                "update public.instant_projects set status=case when container is null then 'building' else status end, updated_at=now()
                  where id=(select project_id from public.instant_deployments where id=$1)",
                params![str_of(r, "id")],
            )
            .await?;
    }
    Ok(row.map(|r| str_of(&r, "id").to_string()))
}

async fn start_builds(state: &AppState) -> Result<()> {
    while RUNNING.load(Ordering::SeqCst) < limits::GLOBAL_CONCURRENT_BUILDS {
        let Some(id) = claim(state).await? else { break };
        RUNNING.fetch_add(1, Ordering::SeqCst);
        let state = state.clone();
        tokio::spawn(async move {
            engine::run_deployment(&state, &id).await;
            RUNNING.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

async fn one_by_one(state: &AppState, sql: &str) -> Result<Vec<Value>> {
    Ok(state.db.query(sql, params![]).await?.rows)
}

async fn housekeeping(state: &AppState) -> Result<()> {
    let cols = engine::project_columns();
    for p in one_by_one(state, &format!("select {cols} from public.instant_projects where status='deleting' and deleted_at is null limit 3")).await? {
        if let Err(e) = engine::delete_project(state, &p).await {
            tracing::error!("instant: delete project {}: {e}", str_of(&p, "id"));
        }
    }
    for p in one_by_one(
        state,
        &format!("select {cols} from public.instant_projects where status='suspended' and runtime_state='running' and deleted_at is null limit 5"),
    )
    .await?
    {
        if let Err(e) = engine::set_running(state, &p, false).await {
            tracing::error!("instant: suspend {}: {e}", str_of(&p, "id"));
        }
    }
    for p in one_by_one(
        state,
        &format!("select {cols} from public.instant_projects where status='live' and runtime_state='stopped' and container is not null and deleted_at is null limit 5"),
    )
    .await?
    {
        if let Err(e) = engine::set_running(state, &p, true).await {
            tracing::error!("instant: unsuspend {}: {e}", str_of(&p, "id"));
        }
    }
    for db in one_by_one(state, r#"select id,project_id as "projectId",engine,container from public.instant_databases where status='deleting' limit 5"#).await?
    {
        if let Err(e) = databases::remove(state, &db).await {
            tracing::error!("instant: remove database {}: {e}", str_of(&db, "id"));
        }
    }
    // Database creation takes minutes: one at a time, in the background.
    if let Some(db) = state
        .db
        .query(
            r#"update public.instant_databases set updated_at=now() where id=(select id from public.instant_databases
                 where status='creating' and (updated_at < now() - interval '20 minutes' or updated_at = created_at) order by created_at limit 1 for update skip locked)
               returning id,project_id as "projectId",engine"#,
            params![],
        )
        .await?
        .into_first()
    {
        let state = state.clone();
        tokio::spawn(async move {
            if let Err(e) = databases::create(&state, &db).await {
                tracing::error!("instant: create database: {e}");
            }
        });
    }
    Ok(())
}

async fn refresh_sizes(state: &AppState) -> Result<()> {
    let projects =
        one_by_one(state, r#"select id,host_id as "hostId",container from public.instant_projects where container is not null and deleted_at is null"#).await?;
    for p in projects {
        let Ok(host) = crate::hosts::get(&state.db, str_of(&p, "hostId")).await else { continue };
        if let Ok(size) = engine::disk_bytes(&host, str_of(&p, "container")).await {
            state.db.query("update public.instant_projects set disk_bytes=$2 where id=$1", params![str_of(&p, "id"), size]).await?;
        }
        let dbs = state.db.query("select id,container from public.instant_databases where project_id=$1 and status='ready'", params![str_of(&p, "id")]).await?;
        for db in dbs.rows {
            if let Ok(size) = engine::disk_bytes(&host, str_of(&db, "container")).await {
                state.db.query("update public.instant_databases set size_bytes=$2 where id=$1", params![str_of(&db, "id"), size]).await?;
            }
        }
    }
    Ok(())
}

/// Builds interrupted by a restart of the portal fail cleanly (their containers are removed).
async fn recover(state: &AppState) -> Result<()> {
    let rows = state
        .db
        .query(
            r#"update public.instant_deployments d set status='failed', finished_at=now(), error_code='INTERRUPTED',
                 error_message='The build was interrupted by a platform restart.', fix_hint='Redeploy the project.'
               where status='building' returning id, (select host_id from public.instant_projects p where p.id=d.project_id) as "hostId""#,
            params![],
        )
        .await?;
    for r in rows.rows {
        if let Ok(host) = crate::hosts::get(&state.db, str_of(&r, "hostId")).await {
            engine::delete_container(&host, &engine::build_container(str_of(&r, "id"))).await;
        }
    }
    state
        .db
        .query(
            "update public.instant_projects set status='failed', status_reason='The build was interrupted.' where status='building' and container is null",
            params![],
        )
        .await?;
    Ok(())
}

pub fn start(state: &AppState) {
    if !state.start_once("instant-deploy-worker") {
        return;
    }
    super::domains::start(state);
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = recover(&state).await
            && !missing_table(&e)
        {
            tracing::error!("instant: recover: {e}");
        }
        let mut last_sizes = Instant::now();
        loop {
            let work = match has_work(&state).await {
                Ok(work) => work,
                Err(e) => {
                    if !missing_table(&e) {
                        tracing::error!("instant: check: {e}");
                    }
                    false
                }
            };
            if work {
                if let Err(e) = start_builds(&state).await
                    && !missing_table(&e)
                {
                    tracing::error!("instant: builds: {e}");
                }
                if let Err(e) = housekeeping(&state).await
                    && !missing_table(&e)
                {
                    tracing::error!("instant: housekeeping: {e}");
                }
            }
            if last_sizes.elapsed() > SIZE_REFRESH {
                last_sizes = Instant::now();
                if let Err(e) = refresh_sizes(&state).await {
                    tracing::error!("instant: sizes: {e}");
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(if work { INTERVAL } else { IDLE_INTERVAL }) => {}
                _ = WAKE.notified() => {}
            }
        }
    });
}
