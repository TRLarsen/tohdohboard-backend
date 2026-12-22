//! Board versions, used to detect conflicting saves.
//!
//! A version is an HTTP `ETag` derived from the board's content, so there is
//! no counter to store and edits made directly to `data.json` count as changes.

use std::hash::Hasher;

use axum::http::{HeaderMap, header};
use serde_json::Value;

/// Returns the `ETag` (including its quotes) of a board document.
///
/// The hash may differ between builds of the server. The worst case is that a
/// client has to reload the board after an upgrade.
pub fn etag(board: &Value) -> String {
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write(board.to_string().as_bytes());
    format!("\"{:016x}\"", hasher.finish())
}

/// Whether the request's `If-Match` headers accept the version `current`.
///
/// Understands lists and `*`. Weak tags (`W/"..."`) are accepted, although
/// strict HTTP says they never match, because proxies that compress responses
/// weaken the tag and every save through them would fail otherwise.
pub fn if_match(headers: &HeaderMap, current: &str) -> bool {
    headers
        .get_all(header::IF_MATCH)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|tag| tag == "*" || tag.strip_prefix("W/").unwrap_or(tag) == current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn etag_follows_content() {
        let a = json!({ "tasks": [{ "id": "a" }] });
        assert_eq!(etag(&a), etag(&a.clone()));
        assert_ne!(etag(&a), etag(&json!({ "tasks": [] })));
    }

    #[test]
    fn if_match_forms() {
        let matches = |value: &str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::IF_MATCH, value.parse().unwrap());
            if_match(&headers, "\"abc\"")
        };
        assert!(matches("\"abc\""));
        assert!(matches("W/\"abc\""));
        assert!(matches("\"x\", \"abc\""));
        assert!(matches("*"));
        assert!(!matches("\"x\""));
        assert!(!matches("abc"));
        assert!(!matches(""));
    }
}
