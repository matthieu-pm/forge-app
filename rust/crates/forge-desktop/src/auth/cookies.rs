//! Session cookies held by the host, ported from `@better-auth/electron`
//! (`getSetCookie`, `getCookie`, `hasBetterAuthCookies`) and from
//! `apps/forge/electron/main/auth-cookies.ts` for adoption into the renderer.
//!
//! The stored form is Electron's: a JSON object from cookie name to
//! `{ value, expires }`, where `expires` is an ISO timestamp or `null`.

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use serde_json::{Map, Value, json};

const COOKIE_PREFIX: &str = "better-auth";
const AUTH_COOKIE_PREFIX: &str = "better-auth.";
const SECURE_AUTH_COOKIE_PREFIX: &str = "__Secure-better-auth.";

/// `encodeURIComponent`.
pub fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for character in value.chars() {
        if character.is_ascii_alphanumeric() || "-_.!~*'()".contains(character) {
            encoded.push(character);
        } else {
            let mut bytes = [0u8; 4];
            for byte in character.encode_utf8(&mut bytes).bytes() {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    encoded
}

/// `tryDecode`: percent-decodes only when the value contains `%` and decodes.
fn try_decode(value: &str) -> String {
    if !value.contains('%') {
        return value.to_string();
    }
    crate::contract::decode_uri_component(value).unwrap_or_else(|| value.to_string())
}

/// `cookieNameRegex` (RFC 7230 token characters).
fn is_cookie_name(name: &str) -> bool {
    !name.is_empty()
        && name.bytes().all(|byte| {
            matches!(byte,
                0x21 | 0x23..=0x27 | 0x2A | 0x2B | 0x2D | 0x2E | 0x30..=0x39
                | 0x41..=0x5A | 0x5E..=0x7A | 0x7C | 0x7E)
        })
}

/// `splitSetCookieHeader`: splits on commas that start a new `name=` pair.
fn split_set_cookie_header(header: &str) -> Vec<String> {
    let characters: Vec<char> = header.chars().collect();
    let mut parts = Vec::new();
    let (mut start, mut index) = (0, 0);
    while index < characters.len() {
        if characters[index] == ',' {
            let mut next = index + 1;
            while next < characters.len() && characters[next] == ' ' {
                next += 1;
            }
            while next < characters.len() && !matches!(characters[next], '=' | ';' | ',') {
                next += 1;
            }
            if next < characters.len() && characters[next] == '=' {
                let part: String = characters[start..index].iter().collect();
                if !part.trim().is_empty() {
                    parts.push(part.trim().to_string());
                }
                start = index + 1;
                while start < characters.len() && characters[start] == ' ' {
                    start += 1;
                }
                index = start;
                continue;
            }
        }
        index += 1;
    }
    let last: String = characters[start.min(characters.len())..].iter().collect();
    if !last.trim().is_empty() {
        parts.push(last.trim().to_string());
    }
    parts
}

/// `parseInt(value, 10)`: a leading integer, otherwise NaN (`None`).
fn parse_int(value: &str) -> Option<i64> {
    let value = value.trim_start();
    let (sign, digits) = match value.as_bytes().first() {
        Some(b'-') => (-1, &value[1..]),
        Some(b'+') => (1, &value[1..]),
        _ => (1, value),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end]
        .parse::<i64>()
        .ok()
        .map(|number| sign * number)
}

struct SetCookie {
    name: String,
    value: String,
    max_age: Option<i64>,
    expires: Option<String>,
}

/// `parseSetCookieHeader`, keeping only the attributes the jar uses. Later
/// duplicates replace earlier ones in place, like `Map.set`.
fn parse_set_cookie(headers: &[String]) -> Vec<SetCookie> {
    let mut cookies: Vec<SetCookie> = Vec::new();
    for cookie in headers
        .iter()
        .flat_map(|header| split_set_cookie_header(header))
    {
        let mut parts = cookie.split(';').map(str::trim);
        let pair = parts.next().unwrap_or_default();
        let (name, raw) = pair.split_once('=').unwrap_or((pair, ""));
        if name.is_empty() {
            continue;
        }
        let raw = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
            &raw[1..raw.len() - 1]
        } else {
            raw
        };
        let mut parsed = SetCookie {
            name: name.to_string(),
            value: try_decode(raw),
            max_age: None,
            expires: None,
        };
        for attribute in parts {
            let (key, value) = attribute.split_once('=').unwrap_or((attribute, ""));
            match key.trim().to_ascii_lowercase().as_str() {
                "max-age" => parsed.max_age = parse_int(value.trim()),
                "expires" if !value.is_empty() => parsed.expires = Some(value.trim().into()),
                _ => {}
            }
        }
        match cookies.iter_mut().find(|known| known.name == parsed.name) {
            Some(known) => *known = parsed,
            None => cookies.push(parsed),
        }
    }
    cookies
}

/// `hasBetterAuthCookies` with the default `better-auth` prefix.
pub fn has_better_auth_cookies(headers: &[String]) -> bool {
    parse_set_cookie(headers).iter().any(|cookie| {
        cookie
            .name
            .strip_prefix("__Secure-")
            .unwrap_or(&cookie.name)
            .starts_with(COOKIE_PREFIX)
    })
}

fn iso(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidExpiry;

/// `getSetCookie`: merges response cookies over the stored jar. A zero or
/// unparsable `Max-Age` falls back to `Expires`, as in the JavaScript.
pub fn merge_set_cookie(
    headers: &[String],
    previous: Option<&str>,
    now: DateTime<Utc>,
) -> Result<String, InvalidExpiry> {
    let mut next = Map::new();
    for cookie in parse_set_cookie(headers) {
        let expires = match (cookie.max_age.filter(|age| *age != 0), cookie.expires) {
            (Some(age), _) => Some(
                now.timestamp_millis()
                    .checked_add(age.saturating_mul(1000))
                    .and_then(|millis| Utc.timestamp_millis_opt(millis).single())
                    .ok_or(InvalidExpiry)?,
            ),
            (None, Some(expires)) => Some(
                DateTime::parse_from_rfc2822(&expires)
                    .map(|date| date.with_timezone(&Utc))
                    .map_err(|_| InvalidExpiry)?,
            ),
            (None, None) => None,
        };
        next.insert(
            cookie.name,
            json!({ "value": cookie.value, "expires": expires.map(iso) }),
        );
    }
    let mut merged = previous
        .and_then(|previous| serde_json::from_str::<Map<String, Value>>(previous).ok())
        .unwrap_or_default();
    for (name, value) in next {
        merged.insert(name, value);
    }
    Ok(Value::Object(merged).to_string())
}

/// `getCookie`: the stored jar as a `Cookie` header, without expired cookies.
pub fn cookie_header(stored: &str, now: DateTime<Utc>) -> String {
    let Ok(jar) = serde_json::from_str::<Map<String, Value>>(stored) else {
        return String::new();
    };
    jar.iter()
        .filter(|(_, cookie)| {
            let expired = cookie
                .get("expires")
                .and_then(Value::as_str)
                .and_then(|expires| DateTime::parse_from_rfc3339(expires).ok())
                .is_some_and(|expires| expires < now);
            !expired
        })
        .filter(|(name, _)| is_cookie_name(name))
        .map(|(name, cookie)| {
            let value = match cookie.get("value") {
                Some(Value::String(value)) => value.clone(),
                Some(Value::Null) | None => "undefined".into(),
                Some(other) => other.to_string(),
            };
            format!("{name}={}", encode_uri_component(&value))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn is_renderer_auth_cookie(name: &str) -> bool {
    name.starts_with(AUTH_COOKIE_PREFIX) || name.starts_with(SECURE_AUTH_COOKIE_PREFIX)
}

/// `parseAuthCookieHeader`: only Better Auth cookies, values kept verbatim.
pub fn renderer_auth_cookies(header: &str) -> Vec<(String, String)> {
    header
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            let separator = part.find('=').filter(|index| *index > 0)?;
            let name = &part[..separator];
            is_renderer_auth_cookie(name)
                .then(|| (name.to_string(), part[separator + 1..].to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(iso: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(
            encode_uri_component("a.b-c_d!~*'() =/+%é"),
            "a.b-c_d!~*'()%20%3D%2F%2B%25%C3%A9"
        );
    }

    #[test]
    fn keeps_only_better_auth_cookies_for_the_renderer() {
        assert_eq!(
            renderer_auth_cookies(
                "theme=dark; better-auth.session_token=abc=123; __Secure-better-auth.session_data=xyz"
            ),
            [
                ("better-auth.session_token".into(), "abc=123".into()),
                ("__Secure-better-auth.session_data".into(), "xyz".into())
            ]
        );
        assert!(renderer_auth_cookies("=x; better-auth").is_empty());
    }

    #[test]
    fn stores_response_cookies_and_replays_them_until_they_expire() {
        let now = at("2026-12-11T00:00:00Z");
        let headers = vec![
            "better-auth.session_token=tok.sig%3D; Path=/; HttpOnly; SameSite=Lax; Max-Age=604800"
                .to_string(),
        ];
        assert!(has_better_auth_cookies(&headers));
        assert!(!has_better_auth_cookies(&["theme=dark".to_string()]));
        let stored = merge_set_cookie(
            &headers,
            Some(r#"{"other":{"value":"v","expires":null}}"#),
            now,
        )
        .unwrap();
        assert_eq!(
            stored,
            r#"{"other":{"value":"v","expires":null},"better-auth.session_token":{"value":"tok.sig=","expires":"2026-12-18T00:00:00.000Z"}}"#
        );
        assert_eq!(
            cookie_header(&stored, now),
            "other=v; better-auth.session_token=tok.sig%3D"
        );
        assert_eq!(
            cookie_header(&stored, at("2026-12-19T00:00:00Z")),
            "other=v"
        );
        assert_eq!(cookie_header("not json", now), "");
    }

    #[test]
    fn treats_a_zero_max_age_like_better_auth() {
        let now = at("2026-12-11T00:00:00Z");
        let stored = merge_set_cookie(
            &["better-auth.session_token=; Path=/; Max-Age=0".to_string()],
            None,
            now,
        )
        .unwrap();
        assert_eq!(
            stored,
            r#"{"better-auth.session_token":{"value":"","expires":null}}"#
        );
        let expiring = merge_set_cookie(
            &["a=1; Expires=Wed, 21 Oct 2015 07:28:00 GMT, b=2; Max-Age=-1".to_string()],
            None,
            now,
        )
        .unwrap();
        assert_eq!(
            expiring,
            r#"{"a":{"value":"1","expires":"2015-10-21T07:28:00.000Z"},"b":{"value":"2","expires":"2026-12-10T23:59:59.000Z"}}"#
        );
        assert_eq!(cookie_header(&expiring, now), "");
        assert_eq!(
            merge_set_cookie(&["a=1; Expires=soon".to_string()], None, now),
            Err(InvalidExpiry)
        );
    }
}
