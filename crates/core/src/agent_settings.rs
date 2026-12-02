//! The agent home's `settings.json` (Pi's own file): the default model a new
//! session starts on, read before its backend answers `get_state`.

use serde_json::Value;

/// The model `settings.json` names for new sessions (`defaultProvider`,
/// `defaultModel`) and its thinking level (`defaultThinkingLevel`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefaultModel {
    pub provider: Option<String>,
    pub model: String,
    pub thinking: Option<String>,
}

/// The default model in the agent home's `settings.json` text: `None` when
/// the file is not JSON or names no `defaultModel` (a provider alone picks no
/// model). Read like Configuration's Models page reads it.
pub fn default_model(settings: &str) -> Option<DefaultModel> {
    let settings: Value = serde_json::from_str(settings).ok()?;
    let text = |key: &str| settings[key].as_str().map(str::to_string);
    Some(DefaultModel {
        provider: text("defaultProvider"),
        model: text("defaultModel")?,
        thinking: text("defaultThinkingLevel"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_model_and_thinking() {
        let text = r#"{"defaultProvider":"anthropic","defaultModel":"claude-opus-4-5","defaultThinkingLevel":"high","theme":"dark"}"#;
        assert_eq!(
            default_model(text),
            Some(DefaultModel {
                provider: Some("anthropic".into()),
                model: "claude-opus-4-5".into(),
                thinking: Some("high".into()),
            })
        );
    }

    #[test]
    fn thinking_level_is_optional() {
        let text = r#"{"defaultProvider":"openai","defaultModel":"gpt-5"}"#;
        assert_eq!(
            default_model(text),
            Some(DefaultModel {
                provider: Some("openai".into()),
                model: "gpt-5".into(),
                thinking: None,
            })
        );
    }

    #[test]
    fn a_model_without_provider_is_kept() {
        assert_eq!(
            default_model(r#"{"defaultModel":"gpt-5"}"#),
            Some(DefaultModel {
                provider: None,
                model: "gpt-5".into(),
                thinking: None,
            })
        );
    }

    #[test]
    fn no_default_model_is_none() {
        assert_eq!(default_model("{}"), None);
        assert_eq!(default_model(r#"{"defaultProvider":"anthropic"}"#), None);
        assert_eq!(
            default_model(r#"{"defaultProvider":"anthropic","defaultModel":null}"#),
            None
        );
        assert_eq!(default_model(r#"{"defaultModel":42}"#), None);
    }

    #[test]
    fn malformed_text_is_none() {
        assert_eq!(default_model(""), None);
        assert_eq!(default_model("{\"defaultModel\":"), None);
        assert_eq!(default_model("[\"defaultModel\"]"), None);
        assert_eq!(default_model("not json"), None);
    }
}
