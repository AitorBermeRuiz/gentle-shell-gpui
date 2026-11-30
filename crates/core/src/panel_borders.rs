//! A thin edge round the window's panels (panes, sidebars, docks): a
//! neutral line by default, as in Tern; else the theme's border color, a
//! color of the user's, or none, where space and surface changes separate
//! them. Saved as `panelBorders` (and `panelBorderColor` for the custom
//! color) in the app's `settings.json`.

use serde_json::Value;

/// The `panelBorders` key of the app's settings file.
pub const KEY: &str = "panelBorders";
/// The `panelBorderColor` key: the custom color, `"#rrggbb"`.
pub const COLOR_KEY: &str = "panelBorderColor";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PanelBorders {
    /// No edge: panels read as glass on their own.
    Off,
    /// The theme's own border color.
    Theme,
    /// A light line over dark themes and a dark one over light themes, the
    /// same on every theme.
    #[default]
    Neutral,
    /// The color the user picked.
    Custom,
}

impl PanelBorders {
    pub const ALL: [PanelBorders; 4] = [
        PanelBorders::Off,
        PanelBorders::Theme,
        PanelBorders::Neutral,
        PanelBorders::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PanelBorders::Off => "Off",
            PanelBorders::Theme => "Theme",
            PanelBorders::Neutral => "Neutral",
            PanelBorders::Custom => "Custom",
        }
    }

    /// One line for Configuration, next to the choice: what it does.
    pub fn summary(self) -> &'static str {
        match self {
            PanelBorders::Off => "Panels are separated by space only.",
            PanelBorders::Theme => "A thin line in the theme's border color.",
            PanelBorders::Neutral => "A thin neutral line, the same on every theme.",
            PanelBorders::Custom => "A thin line in the color you pick.",
        }
    }

    /// The saved value; anything unknown, or nothing, is the default.
    pub fn from_json(value: Option<&Value>) -> Self {
        let text = value.and_then(Value::as_str).unwrap_or_default();
        Self::ALL
            .into_iter()
            .find(|choice| choice.label().eq_ignore_ascii_case(text))
            .unwrap_or_default()
    }

    pub fn to_json(self) -> Value {
        Value::String(self.label().to_ascii_lowercase())
    }
}

/// The saved custom color as `0xRRGGBB`: `"#rrggbb"` only.
pub fn color_from_json(value: Option<&Value>) -> Option<u32> {
    let hex = value?.as_str()?.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

pub fn color_to_json(rgb: u32) -> Value {
    Value::String(format!("#{:06x}", rgb & 0xff_ff_ff))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_choice_round_trips_and_unknown_values_keep_the_default() {
        assert_eq!(PanelBorders::from_json(None), PanelBorders::Neutral);
        assert_eq!(
            PanelBorders::from_json(Some(&json!("OFF"))),
            PanelBorders::Off
        );
        // A hand-edited boolean or typo keeps the default look.
        assert_eq!(
            PanelBorders::from_json(Some(&json!(true))),
            PanelBorders::Neutral
        );
        assert_eq!(
            PanelBorders::from_json(Some(&json!("on"))),
            PanelBorders::Neutral
        );
        for choice in PanelBorders::ALL {
            assert_eq!(PanelBorders::from_json(Some(&choice.to_json())), choice);
        }
    }

    #[test]
    fn the_custom_color_is_six_digit_hex() {
        assert_eq!(color_from_json(Some(&json!("#3C3E3A"))), Some(0x3c3e3a));
        assert_eq!(color_to_json(0x3c3e3a), json!("#3c3e3a"));
        assert_eq!(
            color_from_json(Some(&color_to_json(0x0000ff))),
            Some(0x0000ff)
        );
        for bad in [
            json!("3c3e3a"),
            json!("#fff"),
            json!("#3c3e3a80"),
            json!("#zzzzzz"),
            json!(1),
        ] {
            assert_eq!(color_from_json(Some(&bad)), None, "{bad}");
        }
    }
}
