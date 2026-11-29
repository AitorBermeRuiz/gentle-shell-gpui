//! Pi's get_session_stats response, scoped to a single conversation.
//! Missing fields stay unknown rather than being represented as zero.

use serde_json::Value;

pub fn rows(data: &Value) -> Vec<(&'static str, String)> {
    let mut rows = Vec::new();
    for (label, value) in [
        ("Session ID", &data["sessionId"]),
        ("Session file", &data["sessionFile"]),
    ] {
        if let Some(value) = value.as_str().filter(|value| !value.is_empty()) {
            rows.push((label, value.to_owned()));
        }
    }
    for (label, value) in [
        ("User messages", &data["userMessages"]),
        ("Assistant messages", &data["assistantMessages"]),
        ("Tool calls", &data["toolCalls"]),
        ("Tool results", &data["toolResults"]),
        ("Total messages", &data["totalMessages"]),
        ("Input tokens", &data["tokens"]["input"]),
        ("Output tokens", &data["tokens"]["output"]),
        ("Cache read", &data["tokens"]["cacheRead"]),
        ("Cache write", &data["tokens"]["cacheWrite"]),
        ("Total tokens", &data["tokens"]["total"]),
        ("Context tokens", &data["contextUsage"]["tokens"]),
        ("Context window", &data["contextUsage"]["contextWindow"]),
    ] {
        if let Some(value) = value.as_u64() {
            rows.push((label, value.to_string()));
        }
    }
    if let Some(value) = data["contextUsage"]["percent"].as_f64() {
        rows.push(("Context usage", format!("{value:.1}%")));
    }
    if let Some(value) = data["cost"].as_f64() {
        rows.push(("Reported cost (USD)", format!("${value:.4}")));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::rows;
    use serde_json::json;

    #[test]
    fn distinguishes_missing_statistics_from_zero() {
        assert_eq!(
            rows(&json!({"userMessages": 0, "tokens": {"output": 42},
                "contextUsage": {"tokens": null, "percent": null}, "cost": 0})),
            vec![
                ("User messages", "0".to_owned()),
                ("Output tokens", "42".to_owned()),
                ("Reported cost (USD)", "$0.0000".to_owned()),
            ]
        );
        assert!(rows(&json!({})).is_empty());
    }

    #[test]
    fn uses_reported_total_and_context_independently() {
        assert_eq!(
            rows(&json!({"tokens": {"total": 1000},
                "contextUsage": {"tokens": 50, "contextWindow": 200, "percent": 25}})),
            vec![
                ("Total tokens", "1000".to_owned()),
                ("Context tokens", "50".to_owned()),
                ("Context window", "200".to_owned()),
                ("Context usage", "25.0%".to_owned()),
            ]
        );
    }
}
