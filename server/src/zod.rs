//! The checks of the zod schemas the routes used, with zod 4's default messages (the routes
//! answer `issues[0].message`). Lengths count UTF-16 code units, like JavaScript.

use serde_json::Value;

pub type Check<T> = Result<T, String>;

/// zod's name for the type of a received value.
pub fn received(v: Option<&Value>) -> &'static str {
    match v {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn invalid(expected: &str, v: Option<&Value>) -> String {
    format!("Invalid input: expected {expected}, received {}", received(v))
}

pub fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

pub fn object(v: &Value) -> Check<&serde_json::Map<String, Value>> {
    v.as_object().ok_or_else(|| invalid("object", Some(v)))
}

pub fn string(v: Option<&Value>) -> Check<&str> {
    v.and_then(Value::as_str).ok_or_else(|| invalid("string", v))
}

/// Optional: missing (undefined) is fine, anything else must be a string.
pub fn opt_string(v: Option<&Value>) -> Check<Option<&str>> {
    match v {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        other => Err(invalid("string", other)),
    }
}

pub fn min_len(s: &str, n: usize) -> Check<()> {
    if len16(s) < n { Err(format!("Too small: expected string to have >={n} characters")) } else { Ok(()) }
}

pub fn max_len(s: &str, n: usize) -> Check<()> {
    if len16(s) > n { Err(format!("Too big: expected string to have <={n} characters")) } else { Ok(()) }
}

pub fn number(v: Option<&Value>) -> Check<f64> {
    v.and_then(Value::as_f64).ok_or_else(|| invalid("number", v))
}

pub fn int(v: Option<&Value>) -> Check<i64> {
    let n = number(v)?;
    if n.fract() != 0.0 || n.abs() > 9_007_199_254_740_991.0 {
        return Err("Invalid input: expected int, received number".into());
    }
    Ok(n as i64)
}

pub fn min_num(n: f64, min: f64) -> Check<()> {
    if n < min { Err(format!("Too small: expected number to be >={}", crate::util::js_number_string(min))) } else { Ok(()) }
}

pub fn max_num(n: f64, max: f64) -> Check<()> {
    if n > max { Err(format!("Too big: expected number to be <={}", crate::util::js_number_string(max))) } else { Ok(()) }
}

pub fn boolean(v: Option<&Value>) -> Check<bool> {
    v.and_then(Value::as_bool).ok_or_else(|| invalid("boolean", v))
}

pub fn one_of<'a>(v: Option<&'a Value>, options: &[&str]) -> Check<&'a str> {
    match v.and_then(Value::as_str) {
        Some(s) if options.contains(&s) => Ok(s),
        _ => Err(format!("Invalid option: expected one of {}", options.iter().map(|o| format!("\"{o}\"")).collect::<Vec<_>>().join("|"))),
    }
}

/// zod 4 `z.string().uuid()` (RFC 9562 versions 1-8, nil and max).
pub fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (i, c) in b.iter().enumerate() {
        let dash = matches!(i, 8 | 13 | 18 | 23);
        if dash != (*c == b'-') || (!dash && !c.is_ascii_hexdigit()) {
            return false;
        }
    }
    let lower = s.to_ascii_lowercase();
    if lower == "00000000-0000-0000-0000-000000000000" || lower == "ffffffff-ffff-ffff-ffff-ffffffffffff" {
        return true;
    }
    matches!(b[14], b'1'..=b'8') && matches!(b[19].to_ascii_lowercase(), b'8' | b'9' | b'a' | b'b')
}

pub fn uuid(s: &str) -> Check<()> {
    if is_uuid(s) { Ok(()) } else { Err("Invalid UUID".into()) }
}

/// `z.string().regex(re)` with the pattern as JavaScript prints it (`/^...$/`).
pub fn pattern(ok: bool, display: &str) -> Check<()> {
    if ok { Ok(()) } else { Err(format!("Invalid string: must match pattern {display}")) }
}

/// JavaScript's `Number(value)`, as `z.coerce.number()` applies it.
pub fn js_number(v: &Value) -> f64 {
    match v {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_string_number(s),
        Value::Array(a) if a.is_empty() => 0.0,
        Value::Array(a) if a.len() == 1 => match &a[0] {
            Value::Array(_) | Value::Object(_) => f64::NAN,
            Value::Null => 0.0,
            Value::String(s) => js_string_number(s),
            other => js_number(other),
        },
        _ => f64::NAN,
    }
}

fn js_string_number(s: &str) -> f64 {
    let t = s.trim();
    if t.is_empty() {
        return 0.0;
    }
    let lower = t.to_ascii_lowercase();
    for (prefix, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            return u64::from_str_radix(rest, radix).map(|n| n as f64).unwrap_or(f64::NAN);
        }
    }
    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if t.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) => t.parse().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// `z.coerce.number().int().min(min).max(max)` with an optional `.default(..)` for undefined.
pub fn coerce_int_range(v: Option<&Value>, default: Option<i64>, min: i64, max: i64) -> Option<i64> {
    let n = match (v, default) {
        (None, Some(d)) => return Some(d),
        (None, None) => f64::NAN,
        (Some(v), _) => js_number(v),
    };
    (n.is_finite() && n.fract() == 0.0 && n >= min as f64 && n <= max as f64).then_some(n as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Messages checked against zod 4.6.7.
    #[test]
    fn messages_match_zod_4() {
        assert_eq!(object(&Value::Null).unwrap_err(), "Invalid input: expected object, received null");
        assert_eq!(string(None).unwrap_err(), "Invalid input: expected string, received undefined");
        assert_eq!(string(Some(&json!(5))).unwrap_err(), "Invalid input: expected string, received number");
        assert_eq!(min_len("short", 10).unwrap_err(), "Too small: expected string to have >=10 characters");
        assert_eq!(max_len(&"x".repeat(200), 128).unwrap_err(), "Too big: expected string to have <=128 characters");
        assert_eq!(min_num(0.0, 1.0).unwrap_err(), "Too small: expected number to be >=1");
        assert_eq!(max_num(11.0, 10.0).unwrap_err(), "Too big: expected number to be <=10");
        assert_eq!(int(Some(&json!(1.5))).unwrap_err(), "Invalid input: expected int, received number");
        assert_eq!(number(Some(&json!("3"))).unwrap_err(), "Invalid input: expected number, received string");
        assert_eq!(one_of(Some(&json!("c")), &["a", "b"]).unwrap_err(), "Invalid option: expected one of \"a\"|\"b\"");
        assert_eq!(uuid("x").unwrap_err(), "Invalid UUID");
        assert!(is_uuid("123e4567-e89b-12d3-a456-426614174000"));
        assert_eq!(pattern(false, "/^[a-z]+$/").unwrap_err(), "Invalid string: must match pattern /^[a-z]+$/");
        assert_eq!(boolean(Some(&json!("x"))).unwrap_err(), "Invalid input: expected boolean, received string");
    }
}
