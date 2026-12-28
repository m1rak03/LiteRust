//! Host-side wire boundaries for the page-evidence isolated world.
use crate::page_evidence::{MAX_SELECTION_BYTES, MAX_VISIBLE_BYTES};
use serde_json::{Map, Value};
pub struct Frame {
    pub id: String,
    pub loader: String,
}
fn identifier(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    (!s.is_empty() && s.len() <= 1024 && !s.chars().any(char::is_control)).then(|| s.into())
}
pub fn frame(value: &Value, expected: &str) -> Option<Frame> {
    let f = value.get("frameTree")?.get("frame")?;
    if f.get("parentId").is_some() {
        return None;
    }
    let url = f.get("url")?.as_str()?;
    let fragment = f.get("urlFragment").and_then(Value::as_str).unwrap_or("");
    if url.len().saturating_add(fragment.len()) > crate::storage::MAX_URL_LEN
        || format!("{url}{fragment}") != expected
    {
        return None;
    }
    Some(Frame {
        id: identifier(f.get("id")?)?,
        loader: identifier(f.get("loaderId")?)?,
    })
}
fn evaluated(v: &Value) -> Option<&Map<String, Value>> {
    if v.get("exceptionDetails").is_some() || v.get("error").is_some() {
        return None;
    }
    let result = v.get("result")?;
    (result.get("type")?.as_str()? == "object").then_some(())?;
    result.get("value")?.as_object()
}
fn failure(v: &Map<String, Value>) -> &'static str {
    if v.len() != 1 {
        return "invalid";
    }
    match v.get("status").and_then(Value::as_str) {
        Some("ineligible") => "ineligible",
        Some("incomplete") => "incomplete",
        Some("limit") => "limit",
        Some("stale") => "stale",
        Some("missing") => "missing",
        Some("ambiguous") => "ambiguous",
        _ => "invalid",
    }
}
pub fn capture(v: &Value, url: &str, selection: bool) -> Result<String, &'static str> {
    let v = evaluated(v).ok_or("invalid")?;
    if v.get("status").and_then(Value::as_str) != Some("ok") {
        return Err(failure(v));
    }
    if v.len() != 3 || v.get("url").and_then(Value::as_str) != Some(url) {
        return Err("invalid");
    }
    let text = v.get("text").and_then(Value::as_str).ok_or("invalid")?;
    let max = if selection {
        MAX_SELECTION_BYTES
    } else {
        MAX_VISIBLE_BYTES
    };
    if text.len() > max {
        return Err("limit");
    }
    if (selection && text.trim().is_empty())
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("invalid");
    }
    Ok(text.into())
}
pub fn locate_reply(v: &Value) -> Result<(), &'static str> {
    let v = evaluated(v).ok_or("invalid")?;
    if v.len() == 1 && v.get("status").and_then(Value::as_str) == Some("ok") {
        Ok(())
    } else {
        Err(failure(v))
    }
}

pub fn same_root(original: &Frame, value: &Value, expected: &str) -> bool {
    frame(value, expected)
        .is_some_and(|current| current.id == original.id && current.loader == original.loader)
}

/// Only per-record ternary marks may cross the passive read boundary.
pub fn revisit_marks(v: &Value, count: usize) -> Option<Vec<Option<bool>>> {
    let r = evaluated(v)?;
    if !(1..=4).contains(&count) || r.len() != 2 || r.get("status")?.as_str()? != "checked" {
        return None;
    }
    let marks = r.get("marks")?.as_array()?;
    if marks.len() != count {
        return None;
    }
    marks
        .iter()
        .map(|v| {
            if v.is_null() {
                Some(None)
            } else {
                v.as_bool().map(Some)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const URL: &str = "https://example.invalid/a#section";
    #[test]
    fn root_frame_metadata_requires_exact_top_url_and_bounded_ids() {
        let result = json!({"frameTree":{"frame":{"id":"Frame-1","loaderId":"Loader-1","url":"https://example.invalid/a","urlFragment":"#section"}}});
        assert_eq!(frame(&result, URL).unwrap().id, "Frame-1");
        assert!(frame(&result, "https://example.invalid/a").is_none());
        let mut child = result.clone();
        child["frameTree"]["frame"]["parentId"] = json!("foreign");
        assert!(frame(&child, URL).is_none());
        let mut huge = result;
        huge["frameTree"]["frame"]["id"] = json!("x".repeat(1025));
        assert!(frame(&huge, URL).is_none());
    }
    #[test]
    fn same_url_reload_requires_the_same_browser_frame_and_loader() {
        let before = json!({"frameTree":{"frame":{"id":"Frame-1","loaderId":"Loader-1","url":"https://example.invalid/a","urlFragment":"#section"}}});
        let f = frame(&before, URL).unwrap();
        assert!(same_root(&f, &before, URL));
        let mut reload = before.clone();
        reload["frameTree"]["frame"]["loaderId"] = json!("Loader-2");
        assert!(!same_root(&f, &reload, URL));
        let mut replaced = before;
        replaced["frameTree"]["frame"]["id"] = json!("Frame-2");
        assert!(!same_root(&f, &replaced, URL));
    }
    #[test]
    fn evaluate_returns_strict_small_value_and_never_accepts_exception_or_arbitrary_shape() {
        let v =
            json!({"result":{"type":"object","value":{"status":"ok","url":URL,"text":"Книга 🧾"}}});
        assert_eq!(capture(&v, URL, false), Ok("Книга 🧾".into()));
        let mut bad = v.clone();
        bad["exceptionDetails"] = json!({});
        assert!(capture(&bad, URL, false).is_err());
        let mut bad = v.clone();
        bad["result"]["value"]["url"] = json!("https://wrong.invalid/");
        assert!(capture(&bad, URL, false).is_err());
        let mut bad = v.clone();
        bad["result"]["value"]["extra"] = json!(true);
        assert!(capture(&bad, URL, false).is_err());
        let mut bad = v;
        bad["result"]["value"]["text"] = json!("я".repeat(4097));
        assert!(capture(&bad, URL, true).is_err());
        let err =
            json!({"result":{"type":"object","value":{"status":"incomplete","text":"secret"}}});
        assert_eq!(capture(&err, URL, false), Err("invalid"));
    }
    #[test]
    fn locate_reply_cannot_smuggle_text_and_requires_success_shape() {
        assert_eq!(
            locate_reply(&json!({"result":{"type":"object","value":{"status":"ok"}}})),
            Ok(())
        );
        assert_eq!(
            locate_reply(&json!({"result":{"type":"object","value":{"status":"ambiguous"}}})),
            Err("ambiguous")
        );
        assert_eq!(
            locate_reply(&json!({"result":{"type":"object","value":{"status":"ok","text":"x"}}})),
            Err("invalid")
        );
    }
}
