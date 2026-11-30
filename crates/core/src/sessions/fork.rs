//! Stable RPC entry ids for the native fork selector.

use std::collections::HashSet;

use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForkMessage {
    pub entry_id: String,
    pub text: String,
}

pub fn candidates(data: &Value) -> Option<Vec<ForkMessage>> {
    let mut seen = HashSet::new();
    let mut messages = Vec::new();
    for entry in data.get("messages")?.as_array()? {
        let id = entry["entryId"].as_str()?;
        let text = entry["text"].as_str()?;
        if id.is_empty() || !seen.insert(id) {
            return None;
        }
        messages.push(ForkMessage {
            entry_id: id.to_owned(),
            text: text.to_owned(),
        });
    }
    Some(messages)
}

impl ForkMessage {
    pub fn matches(&self, query: &str) -> bool {
        self.text.to_lowercase().contains(&query.to_lowercase())
    }

    pub fn preview(&self) -> String {
        let text = self.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() {
            return "(Message without text)".into();
        }
        let mut chars = text.chars();
        let mut preview: String = chars.by_ref().take(180).collect();
        if chars.next().is_some() {
            preview.push('…');
        }
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn identical_prompts_keep_distinct_ids() {
        let rows = candidates(&json!({"messages": [
            {"entryId": "a", "text": "Same prompt"},
            {"entryId": "b", "text": "Same prompt"}
        ]}))
        .unwrap();
        assert_ne!(rows[0].entry_id, rows[1].entry_id);
        assert!(rows[0].matches("SAME"));
        assert_eq!(rows[0].preview(), "Same prompt");
    }

    #[test]
    fn invalid_response_is_not_an_empty_list() {
        assert!(candidates(&json!({})).is_none());
        assert!(candidates(&json!({"messages":[{"text":"x"}]})).is_none());
        assert_eq!(candidates(&json!({"messages":[]})), Some(vec![]));
        assert!(
            candidates(&json!({"messages":[
                {"entryId":"a","text":"x"},{"entryId":"a","text":"y"}
            ]}))
            .is_none()
        );
    }
}
