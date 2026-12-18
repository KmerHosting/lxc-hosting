//! Free VPS share link: the country we already know for a user and the website locale that fits it.
//! Order: billing profile, account, earlier Free VPS requests (chosen country, then request IP country), current request IP country.

use serde_json::Value;

use crate::db::Database;
use crate::error::Result;
use crate::params;

pub const SITE: &str = "https://kmerhosting.com";
pub const SHARE_PATH: &str = "/services/lxc-vps-hosting";
/// Website locales other than English, which has no prefix.
pub const LOCALES: [&str; 24] =
    ["ar", "bn", "de", "es", "fa", "fr", "gu", "hi", "id", "it", "ja", "ko", "mr", "nl", "pa", "pl", "pt", "ru", "ta", "te", "tr", "ur", "vi", "zh-Hans"];

/// The share link for a locale ("en" or unknown: no prefix).
pub fn share_url(locale: &str) -> String {
    if LOCALES.contains(&locale) { format!("{SITE}/{locale}{SHARE_PATH}") } else { format!("{SITE}{SHARE_PATH}") }
}

/// Any localized version of the share link, English included.
pub fn is_share_url(url: &str) -> bool {
    url == share_url("en") || LOCALES.iter().any(|l| url == share_url(l))
}

/// Best website locale for an ISO 3166 alpha-2 country.
pub fn locale_for_country(country: &str) -> &'static str {
    match country.to_ascii_uppercase().as_str() {
        "CN" | "TW" | "HK" | "MO" | "SG" => "zh-Hans",
        "BR" | "PT" | "AO" | "MZ" | "CV" | "GW" | "ST" | "TL" => "pt",
        "FR" | "CM" | "SN" | "CI" | "BE" | "LU" | "MC" | "BJ" | "BF" | "ML" | "NE" | "TG" | "GA" | "CG" | "CD" | "CF" | "TD" | "GN" | "MG" | "DJ" | "KM"
        | "HT" | "RE" | "GP" | "MQ" | "GF" | "YT" | "PF" | "NC" | "BI" | "RW" | "SC" => "fr",
        "IR" | "AF" | "TJ" => "fa",
        "BD" => "bn",
        "PK" => "ur",
        "IN" | "NP" => "hi",
        "ID" => "id",
        "TR" => "tr",
        "RU" | "KZ" | "BY" | "KG" | "UZ" => "ru",
        "DE" | "AT" | "CH" | "LI" => "de",
        "ES" | "MX" | "AR" | "CO" | "PE" | "VE" | "CL" | "EC" | "GT" | "CU" | "BO" | "DO" | "HN" | "PY" | "SV" | "NI" | "CR" | "PA" | "UY" | "PR" | "GQ" => {
            "es"
        }
        "IT" | "SM" | "VA" => "it",
        "NL" | "SR" | "AW" | "CW" | "SX" => "nl",
        "PL" => "pl",
        "JP" => "ja",
        "KR" => "ko",
        "VN" => "vi",
        "SA" | "AE" | "EG" | "DZ" | "MA" | "TN" | "LY" | "IQ" | "SY" | "JO" | "LB" | "PS" | "KW" | "QA" | "BH" | "OM" | "YE" | "SD" | "MR" | "SO" => "ar",
        _ => "en",
    }
}

/// A stored country value as an alpha-2 code: accepts codes and the dial codes and names found in old rows.
pub fn normalize_country(raw: &str) -> Option<String> {
    let v = raw.trim().trim_start_matches('+');
    if v.len() == 2 && v.bytes().all(|b| b.is_ascii_alphabetic()) {
        let up = v.to_ascii_uppercase();
        return (up != "XX" && up != "T1").then_some(up);
    }
    let code = match v.to_ascii_lowercase().as_str() {
        "237" | "cameroon" | "cameroun" => "CM",
        "86" | "china" => "CN",
        "880" | "bangladesh" => "BD",
        "234" | "nigeria" => "NG",
        "852" => "HK",
        "98" | "iran" => "IR",
        "62" | "indonesia" => "ID",
        "91" | "india" => "IN",
        "92" | "pakistan" => "PK",
        "90" | "turkey" | "türkiye" => "TR",
        "33" | "france" => "FR",
        "49" | "germany" => "DE",
        "31" | "netherlands" => "NL",
        "7" | "russia" => "RU",
        "55" | "brazil" => "BR",
        "1" | "usa" | "united states" => "US",
        "44" | "united kingdom" => "GB",
        _ => return None,
    };
    Some(code.into())
}

/// The first country we know for the user, and where it came from.
pub async fn known_country(db: &Database, user_id: &str, ip_country: Option<&str>) -> Result<Option<(String, &'static str)>> {
    let rows = db
        .query(
            "select (select bp.country from public.yts_billing_profiles bp where bp.user_id=u.id limit 1) as billing,
                    u.country as account,
                    (select array_to_string(array_agg(r.user_country order by r.created_at desc), ',') from public.lxc_free_vps_requests r where r.user_id=u.id) as chosen,
                    (select array_to_string(array_agg(r.request_country order by r.created_at desc), ',') from public.lxc_free_vps_requests r where r.user_id=u.id) as seen
               from public.yts_users u where u.id=$1",
            params![user_id],
        )
        .await?;
    let row = rows.first().cloned().unwrap_or(Value::Null);
    let field = |k: &str| row.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    for (key, source) in [("billing", "billing_profile"), ("account", "account"), ("chosen", "earlier_request"), ("seen", "earlier_request_ip")] {
        if let Some(c) = field(key).split(',').find_map(normalize_country) {
            return Ok(Some((c, source)));
        }
    }
    Ok(ip_country.and_then(normalize_country).map(|c| (c, "request_ip")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_map_to_locales() {
        for (c, l) in [
            ("CN", "zh-Hans"),
            ("TW", "zh-Hans"),
            ("BR", "pt"),
            ("CM", "fr"),
            ("IR", "fa"),
            ("BD", "bn"),
            ("PK", "ur"),
            ("IN", "hi"),
            ("ID", "id"),
            ("TR", "tr"),
            ("KZ", "ru"),
            ("NG", "en"),
            ("US", "en"),
            ("gb", "en"),
        ] {
            assert_eq!(locale_for_country(c), l, "{c}");
        }
    }

    #[test]
    fn share_urls_are_localized_and_accepted() {
        assert_eq!(share_url("en"), "https://kmerhosting.com/services/lxc-vps-hosting");
        assert_eq!(share_url("zh-Hans"), "https://kmerhosting.com/zh-Hans/services/lxc-vps-hosting");
        assert_eq!(share_url("xx"), share_url("en"));
        assert!(is_share_url(&share_url("fr")) && is_share_url(&share_url("en")));
        assert!(!is_share_url("https://evil.example/services/lxc-vps-hosting"));
    }

    #[test]
    fn stored_values_normalize() {
        assert_eq!(normalize_country("cm").as_deref(), Some("CM"));
        assert_eq!(normalize_country("237").as_deref(), Some("CM"));
        assert_eq!(normalize_country("Cameroun").as_deref(), Some("CM"));
        assert_eq!(normalize_country("XX"), None);
        assert_eq!(normalize_country("8801817220921"), None);
        assert_eq!(normalize_country(""), None);
    }
}
