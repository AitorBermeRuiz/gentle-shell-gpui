//! The user's keymap file (`<data>/gentle-shell-gpui/keymap.json`): parsing
//! and validation, without touching GPUI or the disk.
//!
//! The file is forgiving: `//` and `/* */` comments and a comma before a
//! closing bracket are allowed (JSONC), a bad entry is reported with its index
//! and the rest still apply; an unreadable file means the defaults plus one
//! error.

use serde_json::Value;

/// The leader prefix when the file doesn't set a valid one.
pub const DEFAULT_LEADER: &str = "ctrl-space";

/// One `bindings` entry that passed the syntax checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Position in the file's `bindings` array, for later error messages.
    pub index: usize,
    /// A keystroke or a space-separated sequence, e.g. `ctrl-space o`.
    pub keys: String,
    /// Registered action name (`gentle::OpenPalette`); `None` unbinds `keys`.
    pub action: Option<String>,
    /// Key context predicate, e.g. `GentleWorkspace`; `None` is everywhere.
    pub context: Option<String>,
}

/// Something wrong in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// The `bindings` entry it is about; `None` for the file or the leader.
    pub index: Option<usize>,
    pub message: String,
}

impl Issue {
    /// One line for the user, e.g. `keymap.json bindings[2]: …`.
    pub fn describe(&self) -> String {
        match self.index {
            Some(i) => format!("keymap.json bindings[{i}]: {}", self.message),
            None => format!("keymap.json: {}", self.message),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    pub leader: String,
    pub bindings: Vec<Binding>,
    pub errors: Vec<Issue>,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap {
            leader: DEFAULT_LEADER.into(),
            bindings: Vec::new(),
            errors: Vec::new(),
        }
    }
}

const MODIFIERS: [&str; 7] = ["cmd", "ctrl", "alt", "shift", "fn", "function", "secondary"];

/// Parse the file's text. Never fails: problems land in `errors`.
pub fn parse(text: &str) -> Keymap {
    let mut keymap = Keymap::default();
    if text.trim().is_empty() {
        return keymap;
    }
    let sanitized = match strip_jsonc(text) {
        Ok(s) => s,
        Err(e) => {
            keymap
                .errors
                .push(file_issue(format!("not valid JSON ({e})")));
            return keymap;
        }
    };
    let root: Value = match serde_json::from_str(&sanitized) {
        Ok(v) => v,
        Err(e) => {
            keymap
                .errors
                .push(file_issue(format!("not valid JSON ({e})")));
            return keymap;
        }
    };
    let Some(root) = root.as_object() else {
        keymap.errors.push(file_issue(
            "expected an object with \"leader\" and \"bindings\"".into(),
        ));
        return keymap;
    };
    if let Some(leader) = root.get("leader") {
        match leader_ok(leader) {
            Ok(l) => keymap.leader = l,
            Err(e) => keymap
                .errors
                .push(file_issue(format!("leader: {e}; using {DEFAULT_LEADER}"))),
        }
    }
    match root.get("bindings") {
        None | Some(Value::Null) => {}
        Some(Value::Array(entries)) => {
            for (index, entry) in entries.iter().enumerate() {
                match binding(index, entry) {
                    Ok(b) => keymap.bindings.push(b),
                    Err(message) => keymap.errors.push(Issue {
                        index: Some(index),
                        message,
                    }),
                }
            }
        }
        Some(_) => keymap
            .errors
            .push(file_issue("bindings: expected an array".into())),
    }
    keymap
}

fn file_issue(message: String) -> Issue {
    Issue {
        index: None,
        message,
    }
}

/// The file's text as plain JSON: `//` line comments and `/* */` block
/// comments removed, and a comma before a closing `]` or `}` dropped. Both are
/// replaced with spaces (newlines kept), so the parser's line and column still
/// point at the original place.
fn strip_jsonc(text: &str) -> Result<String, String> {
    Ok(drop_trailing_commas(&strip_comments(text)?))
}

fn strip_comments(text: &str) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            out.push(byte);
            match byte {
                // A backslash escapes the next byte, `"` included.
                b'\\' => {
                    if let Some(next) = bytes.get(i + 1) {
                        out.push(*next);
                    }
                    i += 2;
                    continue;
                }
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                out.push(byte);
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    out.push(b' ');
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                out.extend_from_slice(b"  ");
                let mut closed = false;
                while i < bytes.len() {
                    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                        i += 2;
                        out.extend_from_slice(b"  ");
                        closed = true;
                        break;
                    }
                    out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
                if !closed {
                    return Err("unterminated block comment".into());
                }
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

fn drop_trailing_commas(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let byte = bytes[i];
        if in_string {
            out.push(byte);
            match byte {
                b'\\' => {
                    if let Some(next) = bytes.get(i + 1) {
                        out.push(*next);
                    }
                    i += 2;
                    continue;
                }
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                out.push(byte);
            }
            b',' => {
                let mut next = i + 1;
                while next < bytes.len() && bytes[next].is_ascii_whitespace() {
                    next += 1;
                }
                if matches!(bytes.get(next), Some(b']') | Some(b'}')) {
                    // A comma directly inside an empty container (`[,]` or
                    // `{,}`) is not a trailing comma: keep it so it becomes
                    // one file-level JSON error instead of silently
                    // disappearing.
                    if matches!(previous_non_whitespace(bytes, i), Some(b'[') | Some(b'{')) {
                        out.push(byte);
                    } else {
                        out.push(b' ');
                    }
                } else {
                    out.push(byte);
                }
            }
            _ => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The nearest non-whitespace byte before `index`, scanning backwards.
fn previous_non_whitespace(bytes: &[u8], index: usize) -> Option<u8> {
    let mut j = index;
    while j > 0 {
        j -= 1;
        if !bytes[j].is_ascii_whitespace() {
            return Some(bytes[j]);
        }
    }
    None
}

fn leader_ok(value: &Value) -> Result<String, String> {
    let keys = value.as_str().ok_or("expected a string")?;
    validate_keys(keys)?;
    if keys.split_whitespace().count() != 1 {
        return Err("must be a single keystroke".into());
    }
    let keys = keys.trim();
    // A bare key as the prefix would swallow typing everywhere.
    if !MODIFIERS.iter().any(|m| keys.starts_with(&format!("{m}-"))) {
        return Err("needs a modifier (ctrl, alt, cmd…)".into());
    }
    Ok(keys.into())
}

fn binding(index: usize, entry: &Value) -> Result<Binding, String> {
    let entry = entry.as_object().ok_or("expected an object")?;
    let keys = entry
        .get("keys")
        .and_then(Value::as_str)
        .ok_or("\"keys\" must be a string")?;
    validate_keys(keys).map_err(|e| format!("keys {keys:?}: {e}"))?;
    let action = match entry.get("action") {
        Some(Value::Null) => None,
        Some(Value::String(name)) if !name.trim().is_empty() => Some(name.trim().to_string()),
        _ => return Err("\"action\" must be an action name or null".into()),
    };
    let context = match entry.get("context") {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) if !c.trim().is_empty() => Some(c.trim().to_string()),
        Some(_) => return Err("\"context\" must be a string".into()),
    };
    Ok(Binding {
        index,
        keys: keys.split_whitespace().collect::<Vec<_>>().join(" "),
        action,
        context,
    })
}

/// Check a keystroke or space-separated sequence; the error says what's wrong.
pub fn validate_keys(keys: &str) -> Result<(), String> {
    let mut any = false;
    for stroke in keys.split_whitespace() {
        any = true;
        validate_keystroke(stroke)?;
    }
    if any { Ok(()) } else { Err("empty".into()) }
}

/// `modifier-…-key`; the key may be `-` itself (`cmd--`).
fn validate_keystroke(stroke: &str) -> Result<(), String> {
    let mut rest = stroke;
    while let Some((head, tail)) = rest.split_once('-') {
        if tail.is_empty() || !MODIFIERS.contains(&head) {
            break;
        }
        rest = tail;
    }
    if rest.is_empty() || (rest.contains('-') && rest != "-") {
        return Err(format!("{stroke:?} is not modifiers followed by one key"));
    }
    if MODIFIERS.contains(&rest) {
        return Err(format!("{stroke:?} has no key after its modifiers"));
    }
    Ok(())
}

/// A minimal file for "Open keymap file": the current leader, an empty
/// `bindings` array, and a comment on the format and where the action names
/// are documented.
pub fn template(leader: &str) -> String {
    format!(
        "// Gentle Shell GPUI keymap. Comments and trailing commas are allowed.\n\
         // \"leader\": the prefix key of the leader commands (default \"{DEFAULT_LEADER}\").\n\
         // \"bindings\": entries like {{ \"keys\": \"ctrl-alt-p\", \"action\": \"gentle::OpenPalette\" }};\n\
         // \"action\": null unbinds the keys, and an optional \"context\" limits where they apply.\n\
         // Action names and contexts: \"Keymap file\" in docs/integrations.md.\n\
         // After editing, run \"Reload keymap\" from the palette or Configuration.\n\
         {{\n  \"leader\": {leader:?},\n  \"bindings\": []\n}}\n"
    )
}

/// One keystroke with its modifiers in a fixed order and their usual
/// aliases folded (`shift-ctrl-a` and `ctrl-shift-a` are the same chord).
pub fn canonical_keystroke(stroke: &str) -> String {
    let mut mods = [false; 5];
    let mut rest = stroke;
    while let Some((head, tail)) = rest.split_once('-') {
        let slot = match head {
            "ctrl" | "control" => 0,
            "cmd" | "super" | "win" => 1,
            "alt" | "option" => 2,
            "shift" => 3,
            "fn" => 4,
            _ => break,
        };
        mods[slot] = true;
        rest = tail;
    }
    let mut out = String::new();
    for (on, name) in mods.iter().zip(["ctrl", "super", "alt", "shift", "fn"]) {
        if *on {
            out.push_str(name);
            out.push('-');
        }
    }
    out.push_str(rest);
    out
}

/// Whether two keystroke sequences press the same keys, whatever order the
/// modifiers are written in.
pub fn same_keys(a: &str, b: &str) -> bool {
    let mut a = a.split_whitespace();
    let mut b = b.split_whitespace();
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if canonical_keystroke(x) == canonical_keystroke(y) => {}
            _ => return false,
        }
    }
}

/// The warning for an entry that names a context but whose keys the app binds
/// without one by default: GPUI ranks a context-less binding deepest, so the
/// entry would never win. `globals` are the default bindings that have no
/// context, one binding string each. `None` when the entry is fine.
pub fn contextual_override_warning(entry: &Binding, globals: &[String]) -> Option<Issue> {
    entry.context.as_ref()?;
    globals
        .iter()
        .any(|g| same_keys(g, &entry.keys))
        .then(|| Issue {
            index: Some(entry.index),
            message: format!(
                "\"{}\" is bound globally by default; omit \"context\" to change it",
                entry.keys
            ),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(index: usize, keys: &str, action: Option<&str>, context: Option<&str>) -> Binding {
        Binding {
            index,
            keys: keys.into(),
            action: action.map(Into::into),
            context: context.map(Into::into),
        }
    }

    #[test]
    fn no_file_content_means_defaults() {
        assert_eq!(parse(""), Keymap::default());
        assert_eq!(Keymap::default().leader, "ctrl-space");
    }

    #[test]
    fn valid_leader_overrides_the_default() {
        let k = parse(r#"{"leader": "ctrl-a"}"#);
        assert_eq!(k.leader, "ctrl-a");
        assert!(k.errors.is_empty());
    }

    #[test]
    fn invalid_leader_falls_back_with_an_error() {
        for bad in [r#""ctrl-a b""#, r#""ctrl-""#, r#""a""#, "3"] {
            let k = parse(&format!(r#"{{"leader": {bad}}}"#));
            assert_eq!(k.leader, DEFAULT_LEADER, "{bad}");
            assert_eq!(k.errors.len(), 1, "{bad}");
            assert_eq!(k.errors[0].index, None);
            assert!(k.errors[0].message.contains("leader"), "{bad}");
        }
    }

    #[test]
    fn valid_binding_keeps_keys_action_and_context() {
        let k = parse(
            r#"{"bindings": [
              {"keys": "cmd-shift-p", "action": "gentle::OpenPalette"},
              {"keys": "ctrl-space o", "action": "gentle::FocusFiles", "context": "GentleWorkspace"}
            ]}"#,
        );
        assert!(k.errors.is_empty());
        assert_eq!(
            k.bindings,
            vec![
                b(0, "cmd-shift-p", Some("gentle::OpenPalette"), None),
                b(
                    1,
                    "ctrl-space o",
                    Some("gentle::FocusFiles"),
                    Some("GentleWorkspace")
                ),
            ]
        );
    }

    #[test]
    fn null_action_unbinds() {
        let k = parse(r#"{"bindings": [{"keys": "cmd-l", "action": null}]}"#);
        assert!(k.errors.is_empty());
        assert_eq!(k.bindings, vec![b(0, "cmd-l", None, None)]);
    }

    #[test]
    fn invalid_entry_is_reported_with_its_index_and_the_rest_kept() {
        let k = parse(
            r#"{"bindings": [
              {"keys": "cmd-p", "action": "gentle::OpenPalette"},
              {"keys": "ctrl-", "action": "gentle::OpenPalette"},
              {"action": "gentle::OpenPalette"},
              {"keys": "cmd-k", "action": 5},
              "nope",
              {"keys": "cmd-j", "action": "gentle::NewTab"}
            ]}"#,
        );
        let indexes: Vec<_> = k.errors.iter().map(|e| e.index).collect();
        assert_eq!(indexes, vec![Some(1), Some(2), Some(3), Some(4)]);
        let kept: Vec<_> = k.bindings.iter().map(|b| b.index).collect();
        assert_eq!(kept, vec![0, 5]);
        assert!(
            k.errors[0]
                .describe()
                .starts_with("keymap.json bindings[1]:")
        );
    }

    #[test]
    fn malformed_json_gives_defaults_and_one_error() {
        let k = parse("{ not json");
        assert_eq!(k.leader, DEFAULT_LEADER);
        assert!(k.bindings.is_empty());
        assert_eq!(k.errors.len(), 1);
        assert_eq!(k.errors[0].index, None);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let k = parse(
            r#"{"version": 2, "bindings": [
              {"keys": "cmd-j", "action": "gentle::NewTab", "note": "x"}
            ]}"#,
        );
        assert!(k.errors.is_empty());
        assert_eq!(k.bindings.len(), 1);
    }

    #[test]
    fn keystroke_syntax() {
        for ok in [
            "a",
            "cmd-shift-p",
            "ctrl-space h",
            "cmd--",
            "shift-;",
            "f2",
            "alt-enter",
        ] {
            assert_eq!(validate_keys(ok), Ok(()), "{ok}");
        }
        for bad in ["", "   ", "ctrl-", "ctrl-shift", "cmd-p-q", "ctrl- p"] {
            assert!(validate_keys(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn comments_and_trailing_commas_are_tolerated() {
        let k = parse(
            r#"// my keymap
            {
              /* the prefix */
              "leader": "ctrl-a", // one keystroke
              "bindings": [
                {"keys": "cmd-p", "action": "gentle::OpenPalette"}, // palette
                {"keys": "ctrl-a h", "action": "gentle::FocusPaneLeft"},
              ],
            }
            // the end
            "#,
        );
        assert!(k.errors.is_empty(), "{:?}", k.errors);
        assert_eq!(k.leader, "ctrl-a");
        assert_eq!(
            k.bindings,
            vec![
                b(0, "cmd-p", Some("gentle::OpenPalette"), None),
                b(1, "ctrl-a h", Some("gentle::FocusPaneLeft"), None),
            ]
        );
    }

    #[test]
    fn slashes_and_commas_inside_strings_are_not_comments() {
        let k = parse(
            r#"{"leader": "ctrl-/", "bindings": [
              {"keys": "ctrl-/", "action": "gentle::OpenPalette", "url": "https://x//y/*z*/"},
              {"keys": "cmd-space", "action": null, "note": "a,],} and \"//\""},
            ],}"#,
        );
        assert!(k.errors.is_empty(), "{:?}", k.errors);
        assert_eq!(k.leader, "ctrl-/");
        assert_eq!(
            k.bindings,
            vec![
                b(0, "ctrl-/", Some("gentle::OpenPalette"), None),
                b(1, "cmd-space", None, None),
            ]
        );
    }

    #[test]
    fn comments_do_not_move_the_reported_binding_index() {
        let k = parse(
            r#"{
              "bindings": [
                // the first one is fine
                {"keys": "cmd-p", "action": "gentle::OpenPalette"},
                /* this one is not */
                {"keys": "ctrl-", "action": "gentle::OpenPalette"},
                {"keys": "cmd-j", "action": "gentle::NewTab"}, // and this one
              ],
            }"#,
        );
        assert_eq!(k.errors.len(), 1, "{:?}", k.errors);
        assert_eq!(k.errors[0].index, Some(1));
        assert!(
            k.errors[0]
                .describe()
                .starts_with("keymap.json bindings[1]:"),
            "{}",
            k.errors[0].describe()
        );
        let kept: Vec<_> = k.bindings.iter().map(|b| b.index).collect();
        assert_eq!(kept, vec![0, 2]);
    }

    #[test]
    fn an_unterminated_block_comment_is_one_file_error() {
        let k = parse("/* never closed");
        assert_eq!(k.errors.len(), 1);
        assert_eq!(k.errors[0].index, None);
        assert_eq!(k.leader, DEFAULT_LEADER);
    }

    #[test]
    fn contextual_entry_on_a_global_default_warns() {
        let globals = vec!["ctrl-space h".to_string(), "cmd-t".to_string()];
        let entry = b(3, "ctrl-space h", None, Some("GentleWorkspace"));
        let issue = contextual_override_warning(&entry, &globals).unwrap();
        assert_eq!(
            issue.describe(),
            "keymap.json bindings[3]: \"ctrl-space h\" is bound globally by default; omit \"context\" to change it"
        );
        // Spelled differently, same keys.
        let entry = b(0, "ctrl-space  h", Some("x"), Some("GentleWorkspace"));
        assert!(contextual_override_warning(&entry, &globals).is_some());
    }

    #[test]
    fn no_warning_without_context_or_without_a_global_default() {
        let globals = vec!["ctrl-space h".to_string()];
        assert!(contextual_override_warning(&b(0, "ctrl-space h", None, None), &globals).is_none());
        let other = b(0, "ctrl-space j", None, Some("GentleWorkspace"));
        assert!(contextual_override_warning(&other, &globals).is_none());
    }

    #[test]
    fn modifier_order_and_aliases_do_not_matter() {
        assert!(same_keys("shift-ctrl-a", "ctrl-shift-a"));
        assert!(same_keys("control-space h", "ctrl-space h"));
        assert!(!same_keys("ctrl-a", "ctrl-b"));
        assert!(!same_keys("ctrl-space h", "ctrl-space"));
    }

    #[test]
    fn empty_object_with_a_dangling_comma_is_one_file_error() {
        let k = parse("{,}");
        assert_eq!(k.leader, DEFAULT_LEADER);
        assert!(k.bindings.is_empty());
        assert_eq!(k.errors.len(), 1);
        assert_eq!(k.errors[0].index, None);
    }

    #[test]
    fn empty_bindings_array_with_a_dangling_comma_is_one_file_error() {
        let k = parse(r#"{"bindings":[,]}"#);
        assert_eq!(k.leader, DEFAULT_LEADER);
        assert!(k.bindings.is_empty());
        assert_eq!(k.errors.len(), 1);
        assert_eq!(k.errors[0].index, None);
    }

    #[test]
    fn unterminated_block_comment_after_valid_json_is_one_file_error() {
        let k = parse(r#"{"leader":"ctrl-a"} /* unfinished"#);
        assert_eq!(k.leader, DEFAULT_LEADER);
        assert!(k.bindings.is_empty());
        assert_eq!(k.errors.len(), 1);
        assert_eq!(k.errors[0].index, None);
    }

    #[test]
    fn template_parses_with_the_leader_and_no_bindings() {
        let parsed = parse(&template("ctrl-a"));
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        assert_eq!(parsed.leader, "ctrl-a");
        assert!(parsed.bindings.is_empty());
    }
}
