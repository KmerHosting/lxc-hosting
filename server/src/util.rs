//! Small helpers shared by the modules: JavaScript-compatible number formatting and JSON access.

use serde_json::Value;

/// `String(n)` for a JavaScript number.
pub fn js_number_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if v.fract() == 0.0 && v.abs() < 1e21 {
        return format!("{}", v as i128);
    }
    format!("{v}")
}

/// A JSON number the way `JSON.stringify` writes it: integral values without ".0".
pub fn num(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v.fract() == 0.0 && v.abs() <= 9_007_199_254_740_991.0 {
        return Value::from(v as i64);
    }
    serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

/// `Number(value)` for a JSON value (strings are parsed, null is 0, anything else NaN).
pub fn to_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        _ => f64::NAN,
    }
}

/// `Number(x) || 0`.
pub fn number_or_zero(v: &Value) -> f64 {
    let n = to_number(v);
    if n.is_nan() { 0.0 } else { n }
}

/// A field of a JSON object as a string ("" when absent or not a string).
pub fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

/// A field as an owned optional string (None when null/absent).
pub fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

/// A field as a number (`Number(row.x)`).
pub fn num_of(v: &Value, key: &str) -> f64 {
    v.get(key).map(to_number).unwrap_or(0.0)
}

/// JavaScript truthiness of a JSON value.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `String(value)` for a JSON value (null and absent read as "").
pub fn js_string(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.as_f64().map(js_number_string).unwrap_or_default(),
        Some(Value::Bool(b)) => b.to_string(),
        // `String([a, b])` joins the items; `String({})` is "[object Object]".
        Some(Value::Array(items)) => items.iter().map(|i| js_string(Some(i))).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// Merges the fields of `extra` into the object `base` (`{ ...base, ...extra }`).
pub fn merge(mut base: Value, extra: Value) -> Value {
    if let (Some(b), Value::Object(e)) = (base.as_object_mut(), extra) {
        for (k, v) in e {
            b.insert(k, v);
        }
    }
    base
}

/// The message of an error the way the TypeScript code read it (`error.message`).
pub fn message<E: std::fmt::Display>(e: &E) -> String {
    e.to_string()
}

/// Shell single-quoting: `'it'\''s'` (the shellQuote helper of the TypeScript code).
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// `string.slice(0, n)`: the first `n` UTF-16 code units (never splitting a character).
pub fn js_slice(s: &str, n: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > n {
            break;
        }
        out.push(c);
    }
    out
}

/// `Date.now()`.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_like_javascript() {
        assert_eq!(js_number_string(2.0), "2");
        assert_eq!(js_number_string(1.99), "1.99");
        assert_eq!(num(3.0), Value::from(3));
        assert_eq!(num(0.5).to_string(), "0.5");
        assert_eq!(to_number(&Value::String("12.50".into())), 12.5);
        assert!(to_number(&Value::String("x".into())).is_nan());
    }

    #[test]
    fn shell_quote_escapes_single_quotes() {
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote("$(rm -rf /)"), "'$(rm -rf /)'");
    }
}
