//! Lifecycle email outbox (src/lib/server/email-outbox.ts): rows written in the same
//! transaction as the event, sent by a dispatcher every minute with retries.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::db::{Db, P};
use crate::error::Result;
use crate::mail::send_lifecycle_email;
use crate::mail_texts::Lang;
use crate::params;
use crate::state::AppState;
use crate::util::{js_slice, str_of};

pub struct LifecycleEmail<'a> {
    pub user_id: &'a str,
    pub instance_id: Option<&'a str>,
    pub event_key: &'a str,
    pub template: &'a str,
    pub subject: &'a str,
    pub payload: Value,
}

pub async fn queue_lifecycle_email(client: &Db, input: &LifecycleEmail<'_>) -> Result<()> {
    let payload = if input.payload.is_null() { Value::Object(Map::new()) } else { input.payload.clone() };
    client
        .query(
            "insert into public.yts_email_outbox
      (user_id, instance_id, event_key, template, subject, payload)
     values ($1,$2,$3,$4,$5,$6)
     on conflict (event_key) do nothing",
            params![input.user_id, input.instance_id, input.event_key, input.template, input.subject, P::json(&payload)],
        )
        .await?;
    Ok(())
}

pub async fn queue_lifecycle_email_now(state: &AppState, input: &LifecycleEmail<'_>) -> Result<()> {
    let client = state.db.connect_client().await?;
    queue_lifecycle_email(&client, input).await?;
    drop(client);
    let state = state.clone();
    tokio::spawn(async move {
        if let Err(e) = process_email_outbox(&state, 20).await {
            tracing::error!("Immediate email dispatch failed: {e}");
        }
    });
    Ok(())
}

async fn claim_emails(state: &AppState, limit: i64) -> Result<Vec<Value>> {
    let client = state.db.connect_client().await?;
    client.begin().await?;
    match client
        .query(
            r#"with candidates as (
         select o.id
         from public.yts_email_outbox o
         where (
           (o.status in ('pending','failed') and o.next_attempt_at <= now())
           or (o.status='sending' and o.updated_at < now() - interval '15 minutes')
         )
         order by o.created_at
         for update skip locked
         limit $1
       ), claimed as (
         update public.yts_email_outbox o
         set status='sending', attempts=o.attempts+1, updated_at=now()
         from candidates c
         where o.id=c.id
         returning o.*
       )
       select c.id, u.email, u.full_name as "fullName", c.template,
              c.subject, c.payload, c.attempts
       from claimed c join public.yts_users u on u.id=c.user_id"#,
            params![limit],
        )
        .await
    {
        Ok(r) => {
            client.commit().await?;
            Ok(r.rows)
        }
        Err(e) => {
            client.rollback().await;
            Err(e.into())
        }
    }
}

/// The language each claimed email is written in, by outbox id: the one saved on the customer's
/// account. The emails go out in English when it is missing or cannot be read in time.
async fn email_languages(state: &AppState, rows: &[Value]) -> HashMap<String, Lang> {
    if rows.is_empty() {
        return HashMap::new();
    }
    let ids: Vec<&str> = rows.iter().map(|row| str_of(row, "id")).collect();
    let lookup = async {
        // In a transaction, so that the time limit ends with it and a lookup dropped halfway
        // closes its connection.
        let client = state.db.connect_client().await?;
        client.begin().await?;
        client.execute("set local statement_timeout = '2s'").await?;
        let found = client
            .query(
                "select o.id, public.dashboard_account_language(o.user_id) as language
         from public.yts_email_outbox o where o.id = any($1::uuid[])",
                params![P::array(&ids)],
            )
            .await?;
        client.commit().await?;
        Ok::<_, crate::db::DbError>(found.rows)
    };
    match tokio::time::timeout(Duration::from_secs(3), lookup).await {
        Ok(Ok(found)) => found.iter().map(|row| (str_of(row, "id").to_string(), Lang::from_code(row.get("language").and_then(Value::as_str)))).collect(),
        Ok(Err(e)) => {
            tracing::warn!("Customer languages not read, emails sent in English: {e}");
            HashMap::new()
        }
        Err(_) => {
            tracing::warn!("Customer languages not read in time, emails sent in English");
            HashMap::new()
        }
    }
}

pub fn retry_delay(attempts: i64) -> i64 {
    const MINUTES: [i64; 6] = [1, 5, 30, 120, 720, 1440];
    MINUTES[((attempts - 1).max(0) as usize).min(MINUTES.len() - 1)]
}

pub async fn process_email_outbox(state: &AppState, limit: i64) -> Result<usize> {
    let rows = claim_emails(state, limit).await?;
    let languages = email_languages(state, &rows).await;
    for row in &rows {
        let id = str_of(row, "id");
        let sent: Result<Value> = async {
            let email =
                row.get("email").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| crate::error::Error::msg("Outbox recipient is missing"))?;
            let mut payload = row.get("payload").and_then(Value::as_object).cloned().unwrap_or_default();
            match row.get("fullName").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                Some(name) => payload.insert("customerName".into(), Value::String(name.into())),
                None => payload.remove("customerName"),
            };
            send_lifecycle_email(&state.http, email, str_of(row, "subject"), str_of(row, "template"), &payload, languages.get(id).copied().unwrap_or_default())
                .await
        }
        .await;
        match sent {
            Ok(delivery) => {
                let provider_id = delivery.get("message_ids").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string);
                state
                    .db
                    .query(
                        "update public.yts_email_outbox
           set status='sent', sent_at=now(), provider_message_id=$1,
               last_error=null, updated_at=now()
           where id=$2",
                        params![provider_id, id],
                    )
                    .await?;
            }
            Err(e) => {
                let attempts = row.get("attempts").and_then(Value::as_i64).unwrap_or(0);
                state
                    .db
                    .query(
                        "update public.yts_email_outbox
           set status='failed', next_attempt_at=now() + ($1::text || ' minutes')::interval,
               last_error=$2, updated_at=now()
           where id=$3",
                        params![retry_delay(attempts), js_slice(&e.message, 1000), id],
                    )
                    .await?;
                tracing::error!("Transactional email delivery failed {id}: {}", e.message);
            }
        }
    }
    Ok(rows.len())
}

pub fn start_email_dispatcher(state: &AppState) {
    if !state.start_once("email-dispatcher") {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            if let Err(e) = process_email_outbox(&state, 20).await {
                tracing::error!("Email dispatch failed: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn retry_delays() {
        assert_eq!([0, 1, 2, 3, 6, 9].map(super::retry_delay), [1, 1, 5, 30, 1440, 1440]);
    }
}
