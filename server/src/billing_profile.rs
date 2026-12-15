//! The LXC billing address, validated and saved in one place (src/lib/server/billing-profile.ts).
//! Every real change is also written to yts_billing_profile_history for the History page.

use serde_json::{Map, Value, json};

use crate::db::{Database, Db, P};
use crate::error::Result;
use crate::params;
use crate::zod::{self, Check};

pub const FIELDS: [&str; 6] = ["fullName", "addressLine1", "addressLine2", "city", "postalCode", "country"];

/// `z.string().trim().min(min).max(max)`.
fn trimmed(obj: &Map<String, Value>, key: &str, min: usize, max: usize) -> Check<String> {
    let s = zod::string(obj.get(key))?.trim().to_string();
    if min > 0 {
        zod::min_len(&s, min)?;
    }
    zod::max_len(&s, max)?;
    Ok(s)
}

/// `billingProfileSchema.safeParse(value)`: the trimmed profile or the first zod message.
pub fn parse_billing_profile(value: &Value) -> Check<Value> {
    let obj = zod::object(value)?;
    let full_name = trimmed(obj, "fullName", 2, 120)?;
    let line1 = trimmed(obj, "addressLine1", 3, 200)?;
    let line2 = match obj.get("addressLine2") {
        None => String::new(),
        Some(_) => trimmed(obj, "addressLine2", 0, 200)?,
    };
    let city = trimmed(obj, "city", 2, 100)?;
    let postal = trimmed(obj, "postalCode", 1, 30)?;
    let country = trimmed(obj, "country", 2, 80)?;
    Ok(json!({
        "fullName": full_name, "addressLine1": line1, "addressLine2": line2,
        "city": city, "postalCode": postal, "country": country,
    }))
}

/// `normalizeBillingProfile`: every field as a trimmed string (`String(value ?? "").trim()`).
pub fn normalize_billing_profile(input: &Value) -> Value {
    let mut out = Map::new();
    for field in FIELDS {
        let s = match input.get(field) {
            None | Some(Value::Null) => String::new(),
            v => crate::util::js_string(v),
        };
        out.insert(field.into(), Value::String(s.trim().to_string()));
    }
    Value::Object(out)
}

/// Saves the billing address and records the change. Returns whether anything changed.
pub async fn save_billing_profile(client: &Db, user_id: &str, input: &Value, source: &str) -> Result<bool> {
    let current = client
        .query(
            r#"select full_name as "fullName",address_line1 as "addressLine1",address_line2 as "addressLine2",city,
              postal_code as "postalCode",country
       from public.yts_billing_profiles where user_id=$1 for update"#,
            params![user_id],
        )
        .await?;
    let previous = current.first().map(normalize_billing_profile);
    let next = normalize_billing_profile(input);
    if previous.as_ref() == Some(&next) {
        return Ok(false);
    }
    let field = |k: &str| crate::util::str_of(&next, k).to_string();
    let line2 = Some(field("addressLine2")).filter(|s| !s.is_empty());
    client
        .query(
            "insert into public.yts_billing_profiles
        (user_id,full_name,address_line1,address_line2,city,postal_code,country)
       values ($1,$2,$3,$4,$5,$6,$7)
       on conflict (user_id) do update set full_name=excluded.full_name,address_line1=excluded.address_line1,
         address_line2=excluded.address_line2,city=excluded.city,postal_code=excluded.postal_code,
         country=excluded.country,updated_at=now()",
            params![user_id, field("fullName"), field("addressLine1"), line2, field("city"), field("postalCode"), field("country")],
        )
        .await?;
    client
        .query(
            "insert into public.yts_billing_profile_history (user_id,previous,current,source) values ($1,$2,$3,$4)",
            params![user_id, previous.as_ref().map(P::json), P::json(&next), source],
        )
        .await?;
    Ok(true)
}

/// Same, in its own transaction.
pub async fn save_billing_profile_tx(db: &Database, user_id: &str, input: &Value, source: &str) -> Result<bool> {
    let client = db.connect_client().await?;
    client.begin().await?;
    match save_billing_profile(&client, user_id, input, source).await {
        Ok(changed) => {
            client.commit().await?;
            Ok(changed)
        }
        Err(e) => {
            client.rollback().await;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_messages() {
        let ok = json!({ "fullName": " Ada ", "addressLine1": "1 Road", "city": "Douala", "postalCode": "1", "country": "CM" });
        let parsed = parse_billing_profile(&ok).unwrap();
        assert_eq!(parsed["fullName"], "Ada");
        assert_eq!(parsed["addressLine2"], "");
        assert_eq!(parse_billing_profile(&json!({ "fullName": " a " })).unwrap_err(), "Too small: expected string to have >=2 characters");
        assert_eq!(parse_billing_profile(&Value::Null).unwrap_err(), "Invalid input: expected object, received null");
        assert_eq!(parse_billing_profile(&json!({ "fullName": "Ada" })).unwrap_err(), "Invalid input: expected string, received undefined");
        assert_eq!(normalize_billing_profile(&json!({ "city": 5 }))["city"], "5");
    }
}
