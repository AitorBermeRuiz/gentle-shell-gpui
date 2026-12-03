//! One declaration for each binding and its user-facing shortcut row.
//! Context-specific bindings stay with their owning features.

#[derive(Clone, Copy, Debug)]
pub(crate) struct Shortcut {
    pub group: &'static str,
    pub label: &'static str,
    pub keys: &'static str,
}

impl Shortcut {
    pub fn display(self) -> String {
        let mut rest = self.keys;
        let mut parts = Vec::new();
        while let Some((modifier, key)) = rest.split_once('-') {
            let name = match modifier {
                "cmd" => "Cmd",
                "ctrl" => "Ctrl",
                "shift" => "Shift",
                "alt" => "Alt",
                _ => break,
            };
            parts.push(name.to_owned());
            rest = key;
        }
        parts.push(match rest {
            "escape" => "Esc".into(),
            "backspace" => "Backspace".into(),
            "delete" => "Delete".into(),
            "insert" => "Insert".into(),
            "enter" => "Enter".into(),
            "tab" => "Tab".into(),
            "up" => "↑".into(),
            "down" => "↓".into(),
            "left" => "←".into(),
            "right" => "→".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            key => key.to_ascii_uppercase(),
        });
        parts.join("+")
    }

    pub fn matches(self, query: &str) -> bool {
        let text = format!(
            "{} {} {} {}",
            self.group,
            self.label,
            self.keys,
            self.display()
        )
        .to_lowercase();
        query
            .split_whitespace()
            .all(|word| text.contains(&word.to_lowercase()))
    }
}

/// Generate the actual bindings and the searchable catalog from the same
/// key expressions. An empty label hides an alternative spelling of a key.
macro_rules! define_shortcuts {
    ($bind:ident, $catalog:ident; $(
        $(#[$attr:meta])*
        ($group:literal, $label:literal, $key:expr, $action:expr, $context:expr)
    ),* $(,)?) => {
        pub(crate) fn $bind(cx: &mut gpui_kit::App) {
            cx.bind_keys([
                $(
                    $(#[$attr])*
                    gpui_kit::KeyBinding::new($key, $action, $context),
                )*
            ]);
        }

        pub(crate) fn $catalog() -> Vec<$crate::app::shortcuts::Shortcut> {
            [
                $(
                    $(#[$attr])*
                    $crate::app::shortcuts::Shortcut {
                        group: $group,
                        label: $label,
                        keys: $key,
                    },
                )*
            ]
            .into_iter()
            .filter(|shortcut| !shortcut.label.is_empty())
            .collect()
        }
    };
}

pub(crate) use define_shortcuts;

pub(crate) fn catalog() -> Vec<Shortcut> {
    let mut rows = super::shortcut_catalog();
    rows.extend(crate::features::files::tree_shortcuts());
    rows.extend(crate::features::files::FileView::shortcut_catalog());
    rows.extend(crate::features::canvas::shortcut_catalog());
    rows.extend(crate::features::terminal::shortcut_catalog());
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_search_use_the_actual_platform_binding() {
        let rows = catalog();
        let row = rows
            .iter()
            .find(|row| row.label == "New agent tab")
            .unwrap();
        assert_eq!(
            row.display(),
            if cfg!(target_os = "macos") {
                "Cmd+T"
            } else {
                "Ctrl+T"
            }
        );
        assert!(row.matches("agent tab"));
        assert!(row.matches(&row.display()));
        assert!(!row.matches("no-such-shortcut"));
        let minus = rows.iter().find(|row| row.label == "Zoom out").unwrap();
        assert!(minus.display().ends_with("+-"));
        let next_space = rows
            .iter()
            .find(|row| row.label == "Next workspace")
            .unwrap();
        assert_eq!(
            next_space.display(),
            if cfg!(target_os = "macos") {
                "Ctrl+Cmd+]"
            } else {
                "Ctrl+Alt+Page Down"
            }
        );
        assert!(rows.iter().any(|row| row.group == "File explorer"));
        assert!(rows.iter().any(|row| row.group == "Canvas"));
    }
}
