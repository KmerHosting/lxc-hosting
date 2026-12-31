//! Transactional emails (src/lib/server/mail.ts): lifecycle notifications sent through Mailtrap,
//! with the local Mailu container as fallback. MAILTRAP_API_URL is our relay, which has its own
//! routes: it is asked twice, then Mailtrap directly when the relay does not answer.

use base64::Engine;
use serde_json::{Map, Value, json};

use crate::config::env;
use crate::error::{Error, Result};
use crate::mail_texts::Lang;

struct TransactionalEmail<'a> {
    to: &'a str,
    subject: String,
    html: String,
    /// The same email without HTML.
    text: String,
    category: String,
}

fn clean_header(value: &str) -> String {
    let mut out = String::new();
    let mut in_break = false;
    for c in value.chars() {
        if c == '\r' || c == '\n' {
            if !in_break {
                out.push(' ');
            }
            in_break = true;
        } else {
            in_break = false;
            out.push(c);
        }
    }
    out.trim().to_string()
}

fn mime_header(value: &str) -> String {
    format!("=?UTF-8?B?{}?=", base64::engine::general_purpose::STANDARD.encode(clean_header(value)))
}

fn sender() -> (String, String) {
    (env("MAILTRAP_SENDER_EMAIL").unwrap_or_else(|| "support@kmerhosting.com".into()), env("MAILTRAP_SENDER_NAME").unwrap_or_else(|| "KmerHosting".into()))
}

/// The text version, then the HTML one: a mail reader shows the last it can.
fn alternative_body(boundary: &str, text: &str, html: &str) -> String {
    let mut out = String::new();
    for (kind, content) in [("plain", text), ("html", html)] {
        let encoded = base64::engine::general_purpose::STANDARD.encode(content.as_bytes());
        let body = encoded.as_bytes().chunks(76).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("\r\n");
        out.push_str(&format!("--{boundary}\r\nContent-Type: text/{kind}; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{body}\r\n"));
    }
    out + &format!("--{boundary}--\r\n")
}

async fn send_via_local_mailu(input: &TransactionalEmail<'_>) -> Result<Value> {
    use tokio::io::AsyncWriteExt;
    let (sender_email, sender_name) = sender();
    let container = env("MAILU_SMTP_CONTAINER").unwrap_or_else(|| "mailu-smtp-1".into());
    let message_id = format!("yts-{}@kmerhosting.com", uuid::Uuid::new_v4());
    let boundary = format!("kh-{}", uuid::Uuid::new_v4().simple());
    let headers = [
        format!("From: {} <{}>", mime_header(&sender_name), clean_header(&sender_email)),
        format!("To: <{}>", clean_header(input.to)),
        format!("Subject: {}", mime_header(&input.subject)),
        format!("Message-ID: <{message_id}>"),
        format!("X-YourTinyServer-Category: {}", clean_header(&input.category)),
        "MIME-Version: 1.0".into(),
        format!("Content-Type: multipart/alternative; boundary=\"{boundary}\""),
    ]
    .join("\r\n");
    let raw = format!("{headers}\r\n\r\n{}", alternative_body(&boundary, &input.text, &input.html));
    let mut child = tokio::process::Command::new("docker")
        .args(["exec", "-i", &container, "/usr/sbin/sendmail", "-f", &sender_email, "-t", "-oi"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| Error::msg(e.to_string()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(raw.as_bytes()).await.map_err(|e| Error::msg(e.to_string()))?;
    }
    let out = child.wait_with_output().await.map_err(|e| Error::msg(e.to_string()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let code = out.status.code().map(|c| c.to_string()).unwrap_or_else(|| "null".into());
        return Err(Error::msg(format!("Mailu sendmail exited with {code}: {}", crate::util::js_slice(&stderr, 500))));
    }
    Ok(json!({ "message_ids": [message_id], "transport": "mailu" }))
}

const MAILTRAP_URL: &str = "https://send.api.mailtrap.io/api/send";

/// The addresses to try, in order: the relay twice, then Mailtrap itself.
fn mail_routes(configured: Option<String>) -> Vec<String> {
    match configured.filter(|url| url != MAILTRAP_URL) {
        Some(relay) => vec![relay.clone(), relay, MAILTRAP_URL.into()],
        None => vec![MAILTRAP_URL.into(), MAILTRAP_URL.into()],
    }
}

/// Nobody answered: no connection, or the error page of the web server in front of the relay.
/// A JSON refusal is an answer: the relay already tried every route, or the email is not valid.
fn unanswered(status: Option<u16>, body: &Value) -> bool {
    status.is_none_or(|s| s >= 500 && body.is_null())
}

async fn send_via_mailtrap(http: &reqwest::Client, input: &TransactionalEmail<'_>) -> Result<Value> {
    // One key for every attempt: the relay sends the email once even when its first answer is lost.
    let key = uuid::Uuid::new_v4().to_string();
    let mut last = Err(Error::msg("No mail route"));
    for (index, url) in mail_routes(env("MAILTRAP_API_URL")).iter().enumerate() {
        if index == 1 {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        let (retry, result) = post_mail(http, url, &key, input).await?;
        last = result;
        if !retry {
            break;
        }
    }
    last
}

/// One attempt: whether another route is worth trying, and the result.
async fn post_mail(http: &reqwest::Client, url: &str, key: &str, input: &TransactionalEmail<'_>) -> Result<(bool, Result<Value>)> {
    let token = env("MAILTRAP_TOKEN").ok_or_else(|| Error::msg("MAILTRAP_TOKEN is not configured"))?;
    let (email, name) = sender();
    let sent = http
        .post(url)
        .timeout(std::time::Duration::from_secs(60))
        .bearer_auth(token)
        .header("X-Message-Key", key)
        .json(&json!({
            "from": { "email": email, "name": name },
            "to": [{ "email": input.to }],
            "subject": input.subject,
            "text": input.text,
            "html": input.html,
            "category": input.category,
        }))
        .send()
        .await;
    let response = match sent {
        Ok(response) => response,
        Err(e) => return Ok((true, Err(Error::msg(e.to_string())))),
    };
    let status = response.status();
    let body: Value = response.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let retry = unanswered(Some(status.as_u16()), &body);
        let errors = body.get("errors").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "));
        let message = errors.filter(|e| !e.is_empty()).unwrap_or_else(|| format!("Request failed with status code {}", status.as_u16()));
        return Ok((retry, Err(Error::msg(message))));
    }
    Ok((false, Ok(body)))
}

async fn send_transactional(http: &reqwest::Client, input: TransactionalEmail<'_>) -> Result<Value> {
    if env("YTS_TEST_MODE").as_deref() == Some("true") || crate::config::test_mode() {
        tracing::info!(to = input.to, subject = input.subject, category = input.category, "[YTS_TEST_MODE] email captured");
        return Ok(json!({ "message_ids": [format!("test-{}", uuid::Uuid::new_v4())], "transport": "test" }));
    }
    match send_via_mailtrap(http, &input).await {
        Ok(v) => Ok(v),
        Err(mailtrap_error) => {
            if env("MAILU_LOCAL_FALLBACK").as_deref() == Some("false") {
                return Err(mailtrap_error);
            }
            send_via_local_mailu(&input)
                .await
                .map_err(|mailu_error| Error::msg(format!("Mailtrap: {}; Mailu: {}", mailtrap_error.message, mailu_error.message)))
        }
    }
}

fn escape_html(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn js_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => crate::util::js_string(Some(other)),
    }
}

/// `Intl.DateTimeFormat("en", { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" })` + " UTC",
/// or the date pattern of the email's language.
pub fn format_date(value: Option<&Value>, lang: Lang) -> Option<String> {
    let v = value?;
    if !crate::util::truthy(v) {
        return None;
    }
    let text = js_string(v);
    let parsed = chrono::DateTime::parse_from_rfc3339(&text)
        .map(|d| d.with_timezone(&chrono::Utc))
        .ok()
        .or_else(|| v.as_f64().and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64)));
    Some(match parsed {
        Some(d) => format!("{} UTC", d.format(lang.words().date)),
        None => text,
    })
}

fn template_content(template: &str, payload: &Map<String, Value>) -> (&'static str, String, &'static str) {
    let hostname = hostname(payload, Lang::En);
    match template {
        "renewal-reminder" => (
            "Upcoming server renewal",
            format!("{hostname} will renew automatically from your account credit. Keep enough credit available to avoid interruption."),
            "#0e8420",
        ),
        "renewal-success" => ("Server renewed", format!("{hostname} was renewed successfully and remains active."), "#0e8420"),
        "renewal-failed" => (
            "Renewal payment failed",
            format!("There is not enough credit to renew {hostname}. Add credit before the grace period ends to keep it online."),
            "#d67700",
        ),
        "suspended" => (
            "Server suspended",
            format!("{hostname} was stopped because its renewal was not paid. Add credit before the deletion date to restore it automatically."),
            "#c7162b",
        ),
        "deletion-warning" => (
            "Server deletion warning",
            format!("{hostname} is scheduled for permanent deletion. Its data and snapshots will not be recoverable afterward."),
            "#c7162b",
        ),
        "cancellation-scheduled" => (
            "Cancellation scheduled",
            format!("{hostname} will remain available until the end of its paid period and will not renew automatically."),
            "#d67700",
        ),
        "cancellation-removed" => ("Cancellation removed", format!("Automatic renewal has been restored for {hostname}."), "#0e8420"),
        "free-unused" => (
            "Your Free VPS will be stopped",
            format!(
                "{hostname} is free indefinitely while you use it, but it has not been used for at least 5 days. To keep it running, open its page in your dashboard or sign in to it over SSH. Otherwise, it is stopped on the date below. Its data is kept, and you can start it again at any time, free of charge."
            ),
            "#d67700",
        ),
        "free-inactive" => (
            "Your Free VPS is stopped",
            format!(
                "{hostname} was not used for at least 7 days, so it is stopped. Its data is kept, and you can start it again at any time, free of charge, with one click from its page in your dashboard. If it stays unused for 30 more days, it is deleted with its data. You can then request a new Free VPS."
            ),
            "#c7162b",
        ),
        "cancelled" => ("Server cancelled", format!("{hostname} reached the end of its paid period and has been stopped."), "#c7162b"),
        "upgrade-completed" => {
            ("Server upgrade completed", format!("{hostname} was upgraded successfully. The new monthly price applies at the next renewal."), "#0e8420")
        }
        "upgrade-refunded" => (
            "Server upgrade refunded",
            format!("The upgrade for {hostname} could not be applied. The prorated charge was returned to your account credit."),
            "#c7162b",
        ),
        "free-vps-received" => (
            "Free VPS request received",
            "We received your Free VPS request. We are preparing your server, usually in 1 to 24 hours, and you get an email when its creation starts.".into(),
            "#1a73e8",
        ),
        "free-vps-approved" => (
            "Your Free VPS is approved",
            format!("Your request was approved. {hostname} is being created now and appears in your dashboard within a few minutes."),
            "#0e8420",
        ),
        "free-vps-rejected" => (
            "Free VPS request not approved",
            "Your Free VPS request was not approved. The reason is below. You can send a new request from your dashboard.".into(),
            "#c7162b",
        ),
        _ => ("Email delivery test", "Mailtrap delivery for VPS Hosting (LXC) lifecycle notifications is configured correctly.".into(), "#0e8420"),
    }
}

fn money(v: Option<&Value>) -> Option<String> {
    let v = v.filter(|v| !v.is_null())?;
    let n = v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(f64::NAN);
    Some(if n.is_nan() { "$NaN USD".into() } else { format!("${n:.2} USD") })
}

fn hostname(payload: &Map<String, Value>, lang: Lang) -> String {
    payload.get("hostname").filter(|v| crate::util::truthy(v)).map(js_string).unwrap_or_else(|| lang.words().your_server.into())
}

/// The language an email can really be written in: English when it has no text for this template.
fn email_lang(template: &str, lang: Lang) -> Lang {
    if lang.template(template).is_some() { lang } else { Lang::En }
}

/// The stored subject is the English one; a translated email has its own.
pub fn email_subject(template: &str, subject: &str, payload: &Map<String, Value>, lang: Lang) -> String {
    match lang.template(template) {
        Some(text) => text.subject.replace("{hostname}", &hostname(payload, lang)),
        None => subject.to_string(),
    }
}

/// The facts of the email with their labels, in the reader's language.
fn build_details(payload: &Map<String, Value>, lang: Lang) -> Vec<(&'static str, String)> {
    let plain = |k: &str| payload.get(k).filter(|v| !v.is_null()).map(js_string);
    let rows: Vec<(&'static str, Option<String>)> = vec![
        ("Server", plain("hostname")),
        ("Plan", plain("planName")),
        ("Amount", money(payload.get("amount"))),
        ("Account credit", money(payload.get("balance"))),
        ("Renewal date", format_date(payload.get("renewsAt"), lang)),
        ("Stopped on", format_date(payload.get("inactiveAt"), lang)),
        ("Next attempt", format_date(payload.get("nextAttempt"), lang)),
        ("Grace period ends", format_date(payload.get("graceEndsAt"), lang)),
        ("Cancellation date", format_date(payload.get("cancelAt"), lang)),
        ("Deletion date", format_date(payload.get("deleteAt"), lang)),
        ("Previous plan", plain("fromPlan")),
        ("New plan", plain("toPlan")),
        ("Reason", plain("reason").map(|reason| lang.reason(&reason))),
    ];
    rows.into_iter().filter_map(|(label, value)| value.filter(|v| !v.is_empty()).map(|v| (lang.label(label), v))).collect()
}

/// What an email says, before its layout.
struct Content {
    title: String,
    hello: String,
    message: String,
    details: Vec<(&'static str, String)>,
    url: String,
    words: &'static crate::mail_texts::Words,
}

fn content(template: &str, payload: &Map<String, Value>, lang: Lang) -> Content {
    let lang = email_lang(template, lang);
    let words = lang.words();
    let (title, message) = match lang.template(template) {
        Some(text) => (text.title, text.message.replace("{hostname}", &hostname(payload, lang))),
        None => {
            let (title, message, _tone) = template_content(template, payload);
            (title, message)
        }
    };
    let raw_name = payload.get("customerName").filter(|v| crate::util::truthy(v)).map(js_string).unwrap_or_else(|| words.customer.into());
    let name = if raw_name.trim().is_empty() { words.customer.to_string() } else { raw_name.trim().to_string() };
    let app_url = env("APP_URL").unwrap_or_else(|| "https://lxc.kmerhosting.com".into());
    Content {
        title: title.into(),
        hello: words.hello.replace("{name}", &name),
        message,
        details: build_details(payload, lang),
        url: format!("{app_url}/dashboard/instances"),
        words,
    }
}

const FONT: &str = "font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";

/// The layout of every KmerHosting email: square card, plain blue band, no gradient. It repeats
/// `emailShell` of kmerhosting-supabase (supabase/functions/_shared/email-layout.ts): change both.
pub fn render_email(template: &str, payload: &Map<String, Value>, lang: Lang) -> String {
    let c = content(template, payload, lang);
    let words = c.words;
    let paragraph = |text: &str| format!("<p style=\"margin:0 0 16px;{FONT};font-size:15px;line-height:24px;color:#1F2937\">{}</p>", escape_html(text));
    let rows: String = c
        .details
        .iter()
        .map(|(label, value)| {
            format!(
                "<tr><td style=\"padding:8px 0;{FONT};font-size:13px;line-height:20px;color:#6B7280;width:40%;vertical-align:top\">{}</td><td style=\"padding:8px 0;{FONT};font-size:14px;line-height:20px;color:#1F2937;font-weight:600;vertical-align:top;word-break:break-word\">{}</td></tr>",
                escape_html(label),
                escape_html(value)
            )
        })
        .collect();
    let table = if rows.is_empty() {
        String::new()
    } else {
        format!(
            "<table role=\"presentation\" width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" border=\"0\" style=\"margin:20px 0;border-top:1px solid #E5E7EB;border-bottom:1px solid #E5E7EB\">{rows}</table>"
        )
    };
    format!(
        r##"<!doctype html>
<html lang="{html_lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light">
<meta name="supported-color-schemes" content="light">
<title>{title}</title>
</head>
<body style="margin:0;padding:0;background:#F3F4F6">
<div style="display:none;max-height:0;overflow:hidden;opacity:0;color:#F3F4F6">{preheader}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="background:#F3F4F6">
<tr><td align="center" style="padding:32px 12px">
<table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:600px;background:#ffffff;border:1px solid #E5E7EB;border-radius:0;overflow:hidden">
<tr><td align="center" style="background:#1A73E8;padding:14px 32px 18px;text-align:center">
<a href="https://kmerhosting.com" target="_blank" style="text-decoration:none;color:#ffffff">
<img src="https://dash.kmerhosting.com/brand/logo_transparent_white.png" width="64" height="64" alt="" style="display:block;margin:0 auto;border:0;width:64px;height:64px">
<span style="display:block;margin-top:-4px;{FONT};font-size:15px;font-weight:300;letter-spacing:0.6px;line-height:20px;color:#ffffff">KmerHosting</span>
</a>
</td></tr>
<tr><td style="padding:36px 32px 12px">
<h1 style="margin:0 0 20px;{FONT};font-size:22px;line-height:30px;font-weight:700;color:#1F2937">{title}</h1>
{hello}{message}{table}<table role="presentation" cellpadding="0" cellspacing="0" border="0" style="margin:28px 0 8px"><tr><td style="border-radius:6px;background:#1A73E8"><a href="{url}" target="_blank" style="display:inline-block;padding:13px 26px;{FONT};font-size:15px;font-weight:600;line-height:20px;color:#ffffff;text-decoration:none;border-radius:6px">{open_portal}</a></td></tr></table>
<p style="margin:24px 0 0;{FONT};font-size:15px;line-height:24px;color:#1F2937">{team}</p>
</td></tr>
<tr><td style="padding:24px 32px 28px">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="border-top:1px solid #E5E7EB"><tr><td style="padding-top:20px;{FONT};font-size:13px;line-height:20px;color:#6B7280">
{help_before}<a href="mailto:support@kmerhosting.com" style="color:#1A73E8;text-decoration:none">support@kmerhosting.com</a>{help_after}
</td></tr></table>
</td></tr>
</table>
<table role="presentation" width="600" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:600px">
<tr><td align="center" style="padding:20px 24px 8px;{FONT};font-size:12px;line-height:18px;color:#6B7280">
<a href="https://dash.kmerhosting.com" target="_blank" style="color:#6B7280;text-decoration:underline">{dashboard}</a> &nbsp;&nbsp;&nbsp;&nbsp;
<a href="https://kmerhosting.com/support" target="_blank" style="color:#6B7280;text-decoration:underline">{help_center}</a> &nbsp;&nbsp;&nbsp;&nbsp;
<a href="https://status.kmerhosting.com" target="_blank" style="color:#6B7280;text-decoration:underline">{status}</a>
</td></tr>
<tr><td align="center" style="padding:4px 24px 32px;{FONT};font-size:12px;line-height:18px;color:#6B7280">
{footer}<br>
© {year} KmerHosting<br>
P.O. Box 19901, Bastos, Yaoundé, Cameroon
</td></tr>
</table>
</td></tr>
</table>
</body>
</html>"##,
        title = escape_html(&c.title),
        preheader = escape_html(&c.message.chars().take(140).collect::<String>()),
        html_lang = words.html_lang,
        hello = paragraph(&c.hello),
        message = paragraph(&c.message),
        url = escape_html(&c.url),
        open_portal = words.open_portal,
        team = words.team,
        help_before = words.help_before,
        help_after = words.help_after,
        dashboard = words.dashboard,
        help_center = words.help_center,
        status = words.status,
        footer = words.footer,
        year = chrono::Utc::now().format("%Y"),
    )
}

/// The same email without HTML.
pub fn render_text(template: &str, payload: &Map<String, Value>, lang: Lang) -> String {
    let c = content(template, payload, lang);
    let colon = if c.words.html_lang == "en" { ": " } else { "：" };
    let fact = |label: &str, value: &str| format!("{label}{colon}{value}");
    let mut parts = vec![c.hello, c.message];
    if !c.details.is_empty() {
        parts.push(c.details.iter().map(|(label, value)| fact(label, value)).collect::<Vec<_>>().join("\n"));
    }
    parts.push(fact(c.words.open_portal, &c.url));
    parts.push(format!("{}\nsupport@kmerhosting.com", c.words.team));
    parts.join("\n\n")
}

pub async fn send_lifecycle_email(http: &reqwest::Client, to: &str, subject: &str, template: &str, payload: &Map<String, Value>, lang: Lang) -> Result<Value> {
    let prefix = env("EMAIL_SUBJECT_PREFIX").unwrap_or_else(|| "[KmerHosting]".into());
    send_transactional(
        http,
        TransactionalEmail {
            to,
            subject: format!("{prefix} {}", email_subject(template, subject, payload, lang)),
            html: render_email(template, payload, lang),
            text: render_text(template, payload, lang),
            category: format!("yourtinyserver-{template}"),
        },
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_is_asked_twice_then_mailtrap() {
        assert_eq!(mail_routes(Some("https://relay.test/send".into())), ["https://relay.test/send", "https://relay.test/send", MAILTRAP_URL]);
        assert_eq!(mail_routes(None), [MAILTRAP_URL, MAILTRAP_URL]);
        assert!(unanswered(None, &Value::Null));
        assert!(unanswered(Some(502), &Value::Null));
        assert!(!unanswered(Some(502), &json!({ "success": false })));
        assert!(!unanswered(Some(401), &Value::Null));
    }

    #[test]
    fn free_vps_emails_render_with_the_reason() {
        let payload = json!({ "hostname": "my-free", "reason": "Not available for <this use>" });
        let html = render_email("free-vps-rejected", payload.as_object().unwrap(), Lang::En);
        assert!(html.contains("Free VPS request not approved"));
        assert!(html.contains("Reason"));
        assert!(html.contains("&lt;this use&gt;"));
        let approved = render_email("free-vps-approved", payload.as_object().unwrap(), Lang::En);
        assert!(approved.contains("my-free is being created"));
        assert!(render_email("free-vps-received", &Map::new(), Lang::En).contains("Free VPS request received"));
        let dates = json!({ "hostname": "my-free", "inactiveAt": "2027-01-22T00:00:00.000Z", "deleteAt": "2027-02-21T00:00:00.000Z" });
        let unused = render_email("free-unused", dates.as_object().unwrap(), Lang::En);
        assert!(unused.contains("free indefinitely") && unused.contains("Stopped on") && unused.contains("at least 5 days") && unused.contains("Jan 22, 2027"));
        let stopped = render_email("free-inactive", dates.as_object().unwrap(), Lang::En);
        assert!(stopped.contains("one click") && stopped.contains("30 more days") && stopped.contains("Feb 21, 2027"));
    }

    #[test]
    fn dates_and_details() {
        assert_eq!(format_date(Some(&json!("2026-12-05T00:04:00.000Z")), Lang::En).unwrap(), "Dec 5, 2026, 12:04 AM UTC");
        assert_eq!(format_date(Some(&json!("2026-01-15T13:30:00Z")), Lang::En).unwrap(), "Jan 15, 2026, 1:30 PM UTC");
        assert_eq!(format_date(Some(&json!("soon")), Lang::En).unwrap(), "soon");
        assert_eq!(format_date(Some(&json!("")), Lang::En), None);
        let payload = json!({ "hostname": "web<1>", "amount": 4.5, "customerName": "  " });
        let html = render_email("renewal-success", payload.as_object().unwrap(), Lang::En);
        assert!(html.contains("Hello customer,"));
        assert!(html.contains("web&lt;1&gt; was renewed successfully"));
        assert!(html.contains(">$4.50 USD</td>"));
        assert_eq!(clean_header(" a\r\nb\n\nc "), "a b c");
    }

    #[test]
    fn one_look_and_a_text_version() {
        let payload = json!({ "hostname": "web<1>", "amount": 4.5, "customerName": "Ada" });
        let payload = payload.as_object().unwrap();
        for lang in [Lang::En, Lang::ZhHans, Lang::ZhHant] {
            let html = render_email("renewal-success", payload, lang);
            assert!(html.contains("<td align=\"center\" style=\"background:#1A73E8;padding:14px 32px 18px;text-align:center\">"));
            assert!(html.contains("logo_transparent_white.png") && html.contains("border-radius:0;overflow:hidden"));
            assert!(!html.contains("gradient") && !html.contains("border-radius:10px"));
            let text = render_text("renewal-success", payload, lang);
            assert!(text.contains("web<1>") && text.contains("$4.50 USD") && text.contains("/dashboard/instances") && text.contains(lang.words().team));
            assert!(!text.contains("</") && !text.contains('{'));
        }
        assert!(render_text("renewal-success", payload, Lang::En).starts_with("Hello Ada,\n\nweb<1> was renewed"));
    }

    #[test]
    fn the_fallback_email_has_both_versions() {
        let body = alternative_body("b", "Hello", "<p>Hello</p>");
        let text = body.find("text/plain").unwrap();
        assert!(text < body.find("text/html").unwrap());
        assert!(body.contains("\r\n\r\nSGVsbG8=\r\n") && body.ends_with("--b--\r\n"));
    }

    /// Writes every email to a folder, to look at them: `EMAIL_PREVIEW_DIR=/tmp/x cargo test -- --ignored write_previews`.
    #[test]
    #[ignore]
    fn write_previews() {
        let dir = std::env::var("EMAIL_PREVIEW_DIR").expect("EMAIL_PREVIEW_DIR");
        for (name, payload) in [
            ("renewal-reminder", json!({ "planName": "VPS 4", "amount": 6, "balance": 12.5, "renewsAt": "2027-01-22T13:05:00Z" })),
            ("renewal-success", json!({ "planName": "VPS 4", "amount": 6, "balance": 6.5, "renewsAt": "2027-02-22T13:05:00Z" })),
            ("renewal-failed", json!({ "amount": 6, "balance": 1.2, "nextAttempt": "2027-01-23T13:05:00Z", "graceEndsAt": "2027-01-29T13:05:00Z" })),
            ("suspended", json!({ "amount": 6, "balance": 1.2, "deleteAt": "2027-02-05T13:05:00Z" })),
            ("deletion-warning", json!({ "deleteAt": "2027-02-05T13:05:00Z" })),
            ("cancellation-scheduled", json!({ "cancelAt": "2027-01-22T13:05:00Z" })),
            ("cancellation-removed", json!({ "renewsAt": "2027-01-22T13:05:00Z" })),
            ("free-unused", json!({ "inactiveAt": "2027-01-22T00:00:00Z", "deleteAt": "2027-02-21T00:00:00Z" })),
            ("free-inactive", json!({ "deleteAt": "2027-02-21T00:00:00Z" })),
            ("cancelled", json!({})),
            ("upgrade-completed", json!({ "fromPlan": "VPS 2", "toPlan": "VPS 4", "amount": 3 })),
            ("upgrade-refunded", json!({ "fromPlan": "VPS 2", "toPlan": "VPS 4", "amount": 3 })),
            ("free-vps-received", json!({})),
            ("free-vps-approved", json!({})),
            ("free-vps-rejected", json!({ "reason": "You already have a Free VPS. One per account at a time." })),
            ("test", json!({})),
        ] {
            let mut payload = payload.as_object().unwrap().clone();
            payload.insert("customerName".into(), "Marie Ngono".into());
            if !matches!(name, "free-vps-received" | "free-vps-rejected" | "test") {
                payload.insert("hostname".into(), "my-server".into());
            }
            for lang in [Lang::En, Lang::ZhHans, Lang::ZhHant] {
                std::fs::write(format!("{dir}/vps-{name}.{}.html", lang.words().html_lang), render_email(name, &payload, lang)).unwrap();
            }
        }
    }
}
