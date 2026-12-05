//! Category navigation for Configuration. Existing settings retain their own
//! state and persistence; this module owns only navigation and search metadata.
//!
//! Appearance unfolds into sections of its own (Workspace, Tool placement,
//! Typography, Themes, Visual effects, Terminal), as an editor's settings
//! tree does: each is a page, found by the search like any category.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::SettingsView;
use crate::shared::ui::ScrollArea as _;
use crate::shared::{language, ui};

/// The pages Appearance unfolds into.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum AppearanceSection {
    #[default]
    Workspace,
    Tools,
    Typography,
    Themes,
    Effects,
    Terminal,
}

#[cfg(test)]
impl AppearanceSection {
    pub const ALL: [Self; 6] = [
        Self::Workspace,
        Self::Tools,
        Self::Typography,
        Self::Themes,
        Self::Effects,
        Self::Terminal,
    ];
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum SettingsPage {
    #[default]
    General,
    Appearance(AppearanceSection),
    Keyboard,
    Agents,
    Models,
    Devices,
    Integrations,
    Notifications,
    Extensions,
    Updates,
    About,
}

impl SettingsPage {
    /// Every page, in the rail's order: Appearance's sections in its place.
    pub const ALL: [Self; 16] = [
        Self::General,
        Self::Appearance(AppearanceSection::Workspace),
        Self::Appearance(AppearanceSection::Tools),
        Self::Appearance(AppearanceSection::Typography),
        Self::Appearance(AppearanceSection::Themes),
        Self::Appearance(AppearanceSection::Effects),
        Self::Appearance(AppearanceSection::Terminal),
        Self::Keyboard,
        Self::Agents,
        Self::Models,
        Self::Devices,
        Self::Integrations,
        Self::Notifications,
        Self::Extensions,
        Self::Updates,
        Self::About,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::General => "settings-nav-general",
            Self::Appearance(AppearanceSection::Workspace) => "settings-nav-appearance-workspace",
            Self::Appearance(AppearanceSection::Tools) => "settings-nav-appearance-tools",
            Self::Appearance(AppearanceSection::Typography) => "settings-nav-appearance-typography",
            Self::Appearance(AppearanceSection::Themes) => "settings-nav-appearance-themes",
            Self::Appearance(AppearanceSection::Effects) => "settings-nav-appearance-effects",
            Self::Appearance(AppearanceSection::Terminal) => "settings-nav-appearance-terminal",
            Self::Keyboard => "settings-nav-keyboard",
            Self::Agents => "settings-nav-agents",
            Self::Models => "settings-nav-models",
            Self::Devices => "settings-nav-devices",
            Self::Integrations => "settings-nav-integrations",
            Self::Notifications => "settings-nav-notifications",
            Self::Updates => "settings-nav-updates",
            Self::Extensions => "settings-nav-extensions",
            Self::About => "settings-nav-about",
        }
    }

    /// The catalog key of the page's title.
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "settings.nav.general",
            Self::Appearance(AppearanceSection::Workspace) => "settings.nav.appearance.workspace",
            Self::Appearance(AppearanceSection::Tools) => "settings.nav.appearance.tools",
            Self::Appearance(AppearanceSection::Typography) => "settings.nav.appearance.typography",
            Self::Appearance(AppearanceSection::Themes) => "settings.nav.appearance.themes",
            Self::Appearance(AppearanceSection::Effects) => "settings.nav.appearance.effects",
            Self::Appearance(AppearanceSection::Terminal) => "settings.nav.appearance.terminal",
            Self::Keyboard => "settings.nav.keyboard",
            Self::Agents => "settings.nav.agents",
            Self::Models => "settings.nav.models",
            Self::Devices => "settings.nav.devices",
            Self::Integrations => "settings.nav.integrations",
            Self::Notifications => "settings.nav.notifications",
            Self::Updates => "settings.nav.updates",
            Self::Extensions => "settings.nav.extensions",
            Self::About => "settings.nav.about",
        }
    }

    /// The catalog key of the page's one-line description.
    pub fn description(self) -> &'static str {
        match self {
            Self::General => "settings.nav.general.description",
            Self::Appearance(AppearanceSection::Workspace) => {
                "settings.nav.appearance.workspace.description"
            }
            Self::Appearance(AppearanceSection::Tools) => {
                "settings.nav.appearance.tools.description"
            }
            Self::Appearance(AppearanceSection::Typography) => {
                "settings.nav.appearance.typography.description"
            }
            Self::Appearance(AppearanceSection::Themes) => {
                "settings.nav.appearance.themes.description"
            }
            Self::Appearance(AppearanceSection::Effects) => {
                "settings.nav.appearance.effects.description"
            }
            Self::Appearance(AppearanceSection::Terminal) => {
                "settings.nav.appearance.terminal.description"
            }
            Self::Keyboard => "settings.nav.keyboard.description",
            Self::Agents => "settings.nav.agents.description",
            Self::Models => "settings.nav.models.description",
            Self::Devices => "settings.nav.devices.description",
            Self::Integrations => "settings.nav.integrations.description",
            Self::Notifications => "settings.nav.notifications.description",
            Self::Updates => "settings.nav.updates.description",
            Self::Extensions => "settings.nav.extensions.description",
            Self::About => "settings.nav.about.description",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::General => IconName::Settings,
            Self::Appearance(_) => IconName::Sparkles,
            Self::Keyboard => IconName::Keyboard,
            Self::Agents => IconName::ShieldCheck,
            Self::Models => IconName::Cpu,
            Self::Devices => IconName::Smartphone,
            Self::Integrations => IconName::Bot,
            Self::Notifications => IconName::Bell,
            Self::Updates => IconName::RefreshCw,
            Self::Extensions => IconName::Layers,
            Self::About => IconName::Info,
        }
    }

    /// The category a section belongs to, as the catalog key of its title:
    /// the header's breadcrumb. `None` for a category of its own.
    pub fn parent_label(self) -> Option<&'static str> {
        matches!(self, Self::Appearance(_)).then_some("settings.nav.appearance")
    }

    /// Search covers the visible page and commonly used setting names.
    /// It only locates a page; it never changes a setting or its storage.
    fn keywords(self) -> &'static str {
        match self {
            Self::General => {
                "home setup requirements agent directory configuration launcher path environment initial diagnostics performance cpu memory slow record recording report bug feedback backend wsl linux distro remote vm orbstack lima docker container where agents run status doctor dev binary assets routing workspace workspaces close closing last tab keep ask"
            }
            Self::Appearance(AppearanceSection::Workspace) => {
                "window layout presets minimal expanded custom reset tabs vertical horizontal sidebar panels navigator icon rail expand compact right panel title bar utilities original controls composer input style card bar prompt pill soft conversation width full reading task tasks todo todos list checklist plan island chip line panel corner drawer board progress ring tab notices toasts language idioma"
            }
            Self::Appearance(AppearanceSection::Tools) => {
                "tool tools placement place reorder drag rail left right title bar commands hidden show hide visibility shortcuts files agents engram git history devices tower docs usage stats profiles sessions providers"
            }
            Self::Appearance(AppearanceSection::Typography) => {
                "font fonts family typeface nerd monospace code terminal interface zoom size scale text reading desk"
            }
            Self::Appearance(AppearanceSection::Themes) => {
                "theme themes color colors dark light import share link library animated background picture wallpaper gentle pi popular"
            }
            Self::Appearance(AppearanceSection::Effects) => {
                "transparency window opacity blur glass contrast readable readability accessibility scene motion decorations typing kisses hearts particles panel borders border outline edge lines oled"
            }
            Self::Appearance(AppearanceSection::Terminal) => {
                "terminal theme banner rose text shell"
            }
            Self::Keyboard => {
                "keyboard shortcuts shortcut keys keymap keybindings key bindings hotkeys commands leader ctrl space reload vim keys navigation lists changes change rebind unbind reset actions"
            }
            Self::Agents => {
                "background subagents gentle ai persona permissions helpers agent ui generative proactive when asked"
            }
            Self::Models => {
                "model models provider providers thinking effort profile profiles routing default scoped sign-ins authentication claude bridge pro max code manage"
            }
            Self::Devices => {
                "devices device discovery phone android emulator ios simulator switches node ffmpeg sdk agent access browser browsers web page pages link links url open external default system safari chrome chromium canary arc dia firefox zen librewolf brave edge opera vivaldi orion inside app"
            }
            Self::Integrations => {
                "mcp servers maestro ui testing music gentle stream player instruments soundfont external tools integrations"
            }
            Self::Notifications => {
                "notification notifications sounds alert alerts toggle status turn ended needs you context threshold water hydration reminder frequency preview"
            }
            Self::Updates => {
                "update upgrade versions app gentle shell engram release install notes changelog history what's new check github restart desktop rpc"
            }
            Self::Extensions => {
                "package packages extension extensions install remove npm git local updates version management advanced"
            }
            Self::About => {
                "about credits authors contributors thanks people license licenses mit third-party third party open source repository repo github issues bug feedback"
            }
        }
    }

    /// `text` is the interface language's text for a key, so a page is
    /// found by its title and description (and a section by its category's
    /// too) in the language it is drawn in, and by the names people use for
    /// it.
    pub fn matches_query(self, query: &str, text: &dyn Fn(&'static str) -> String) -> bool {
        let parent = self.parent_label().map(text).unwrap_or_default();
        let searchable = format!(
            "{parent} {} {} {}",
            text(self.label()),
            text(self.description()),
            self.keywords()
        )
        .to_lowercase();

        query
            .split_whitespace()
            .all(|word| searchable.contains(&word.to_lowercase()))
    }
}

fn search_field(filter: &Entity<InputState>, query: &str, cx: &mut Context<SettingsView>) -> Div {
    ui::field()
        .w_full()
        .child(Icon::new(IconName::Search).small().text_color(ui::faint()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(Input::new(filter).appearance(false).small()),
        )
        .when(!query.is_empty(), |field| {
            field.child(
                Button::new("settings-search-clear")
                    .ghost()
                    .xsmall()
                    .icon(Icon::new(IconName::X))
                    .tooltip(language::text(cx, "settings.nav.search_clear"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.settings_search.update(cx, |state, cx| {
                            state.set_value("", window, cx);
                        });
                        cx.notify();
                    })),
            )
        })
}

/// One row of the rail: a category, or (`nested`) one of Appearance's
/// sections under it. `chevron` marks a category that unfolds.
fn nav_row(
    id: &'static str,
    icon: Option<IconName>,
    label: String,
    active: bool,
    chevron: Option<bool>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let nested = icon.is_none();
    div()
        .id(id)
        .debug_selector(move || id.to_string())
        .w_full()
        .rounded_md()
        .cursor_pointer()
        .hover(|row| row.bg(ui::surface_hover()))
        .when(active, |row| row.bg(ui::accent().opacity(0.12)))
        .on_click(on_click)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(if nested {
                    rems(6. / 16.)
                } else {
                    rems(8. / 16.)
                })
                .when(nested, |row| row.pl(rems(34. / 16.)))
                .when(!nested, |row| {
                    row.child(
                        div()
                            .w(rems(3. / 16.))
                            .h(rems(20. / 16.))
                            .rounded_full()
                            .bg(if active {
                                ui::accent()
                            } else {
                                gpui_kit::transparent_black()
                            }),
                    )
                })
                .children(icon.map(|icon| {
                    Icon::new(icon).small().text_color(if active {
                        ui::accent()
                    } else {
                        ui::muted()
                    })
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(if active { ui::fg() } else { ui::muted() })
                        .when(active, |title| title.font_weight(FontWeight::SEMIBOLD))
                        .child(label),
                )
                .children(chevron.map(|open| {
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall()
                    .text_color(ui::faint())
                })),
        )
}

fn navigation_items(selected: SettingsPage, query: &str, cx: &mut Context<SettingsView>) -> Div {
    let text = |key: &'static str| language::text(cx, key);
    let matches: Vec<_> = SettingsPage::ALL
        .into_iter()
        .filter(|page| page.matches_query(query, &text))
        .collect();
    let searching = !query.trim().is_empty();
    let in_appearance = matches!(selected, SettingsPage::Appearance(_));

    let mut list = v_flex().gap_0p5().when(matches.is_empty(), |list| {
        list.child(
            div()
                .p_3()
                .text_xs()
                .text_color(ui::muted())
                .child(language::text(cx, "settings.nav.no_match")),
        )
    });
    let mut appearance_drawn = false;
    for page in matches.iter().copied() {
        let SettingsPage::Appearance(section) = page else {
            list = list.child(nav_row(
                page.id(),
                Some(page.icon()),
                language::text(cx, page.label()),
                page == selected,
                None,
                cx.listener(move |this, _, _, cx| this.navigate_to(page, cx)),
            ));
            continue;
        };
        // The category's own row, once, above its first section shown.
        if !appearance_drawn {
            appearance_drawn = true;
            let open = in_appearance || searching;
            let target = match selected {
                SettingsPage::Appearance(_) => selected,
                _ => SettingsPage::Appearance(section),
            };
            list = list.child(nav_row(
                "settings-nav-appearance",
                Some(page.icon()),
                language::text(cx, "settings.nav.appearance"),
                in_appearance && !open,
                Some(open),
                cx.listener(move |this, _, _, cx| this.navigate_to(target, cx)),
            ));
        }
        // Unfolded while one of its sections is shown, or while searching
        // (then only the sections that match).
        if in_appearance || searching {
            list = list.child(nav_row(
                page.id(),
                None,
                language::text(cx, page.label()),
                page == selected,
                None,
                cx.listener(move |this, _, _, cx| this.navigate_to(page, cx)),
            ));
        }
    }
    list
}

/// Persistent desktop navigation with inline search.
pub(super) fn sidebar(
    selected: SettingsPage,
    filter: &Entity<InputState>,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    let query = filter.read(cx).value().to_string();

    v_flex()
        .id("settings-navigation")
        .w(rems(220. / 16.))
        .h_full()
        .flex_shrink_0()
        .min_h_0()
        .bg(ui::surface())
        .child(
            v_flex()
                .px_3()
                .pt_4()
                .pb_3()
                .gap_2()
                .child(ui::section_label(language::text(
                    cx,
                    "settings.nav.categories",
                )))
                .child(search_field(filter, &query, cx)),
        )
        .child(
            v_flex()
                .id("settings-navigation-scroll")
                .flex_1()
                .min_h_0()
                .scroll_y()
                .px_2()
                .pb_2()
                .child(navigation_items(selected, &query, cx)),
        )
}

/// When the window is narrow, replace the left rail with an inline selector.
/// The same search field and navigation actions are reused in both layouts.
pub(super) fn compact(
    selected: SettingsPage,
    filter: &Entity<InputState>,
    expanded: bool,
    cx: &mut Context<SettingsView>,
) -> Div {
    let query = filter.read(cx).value().to_string();
    let title = match selected.parent_label() {
        Some(parent) => format!(
            "{} / {}",
            language::text(cx, parent),
            language::text(cx, selected.label())
        ),
        None => language::text(cx, selected.label()),
    };

    v_flex()
        .gap_2()
        .px_3()
        .pt_3()
        .pb_2()
        .child(
            Button::new("settings-compact-picker")
                .ghost()
                .small()
                .icon(Icon::new(IconName::ChevronDown))
                .label(format!(
                    "{}: {title}",
                    language::text(cx, "settings.nav.category"),
                ))
                .tooltip(language::text(cx, "settings.nav.choose_category"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.compact_categories_open = !this.compact_categories_open;
                    cx.notify();
                })),
        )
        .when(expanded, |panel| {
            panel.child(search_field(filter, &query, cx)).child(
                div()
                    .id("settings-compact-scroll")
                    .max_h(rems(260. / 16.))
                    .scroll_y()
                    .child(navigation_items(selected, &query, cx)),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::{AppearanceSection, SettingsPage};

    /// The text every page is drawn with in English: what the search sees
    /// when the interface language is the default one.
    fn english() -> impl Fn(&'static str) -> String {
        let catalog = gentle_core::locale::Catalog::builtin();
        move |key| catalog.text("en", key).to_string()
    }

    fn appearance(section: AppearanceSection) -> SettingsPage {
        SettingsPage::Appearance(section)
    }

    /// The first page the search lands on (Enter's), as the rail orders them.
    fn first(query: &str) -> Option<SettingsPage> {
        SettingsPage::ALL
            .into_iter()
            .find(|page| page.matches_query(query, &english()))
    }

    #[test]
    fn pages_have_unique_ids_and_a_title_and_description_in_every_language() {
        let mut ids = std::collections::HashSet::new();
        let catalog = gentle_core::locale::Catalog::builtin();

        for page in SettingsPage::ALL {
            assert!(ids.insert(page.id()), "duplicate settings page id");
            for key in [page.label(), page.description()]
                .into_iter()
                .chain(page.parent_label())
            {
                assert!(!key.is_empty(), "settings page without text key");
                for language in ["en", "es"] {
                    assert_ne!(
                        catalog.text(language, key),
                        key,
                        "`{key}` has no `{language}` text"
                    );
                }
            }
        }
        assert_eq!(ids.len(), 16);
        // Appearance's sections sit in its place, in the proposal's order.
        let sections: Vec<_> = AppearanceSection::ALL.into_iter().map(appearance).collect();
        assert_eq!(SettingsPage::ALL[1..7], sections[..]);
        assert_eq!(SettingsPage::ALL[7], SettingsPage::Keyboard);
        assert_eq!(SettingsPage::ALL[15], SettingsPage::About);
        assert!(SettingsPage::Keyboard.matches_query("hotkeys", &english()));
    }

    #[test]
    fn searching_appearance_finds_every_one_of_its_sections() {
        for section in AppearanceSection::ALL {
            assert!(appearance(section).matches_query("appearance", &english()));
        }
        assert_eq!(
            first("appearance"),
            Some(appearance(AppearanceSection::Workspace))
        );
    }

    #[test]
    fn searching_for_credits_or_licenses_lands_on_about() {
        for query in ["about", "credits", "contributors", "license", "third-party"] {
            assert_eq!(first(query), Some(SettingsPage::About), "{query:?}");
        }
    }

    #[test]
    fn every_page_can_be_found_by_its_display_name() {
        for page in SettingsPage::ALL {
            let label = english()(page.label());
            assert!(
                page.matches_query(&label, &english()),
                "{label} must remain discoverable"
            );
            assert!(
                page.matches_query(&label.to_ascii_uppercase(), &english()),
                "{label} must match case-insensitively"
            );
        }
    }

    #[test]
    fn search_requires_all_terms_and_ignores_whitespace_and_case() {
        let text = english();
        let effects = appearance(AppearanceSection::Effects);
        assert!(effects.matches_query("  WiNdOw   TRANSPARENCY  ", &text));
        assert!(SettingsPage::Notifications.matches_query("HYDRATION water", &text));
        assert!(SettingsPage::Models.matches_query("thinking provider", &text));
        assert!(!effects.matches_query("blur no-such-option", &text));
        assert!(!SettingsPage::Extensions.matches_query("theme", &text));
        for section in AppearanceSection::ALL {
            assert!(!appearance(section).matches_query("vim keys", &text));
            assert!(!appearance(section).matches_query("keymap", &text));
        }
        assert!(!SettingsPage::General.matches_query("this-setting-does-not-exist", &text));

        // Empty search returns every page, so clearing it restores the rail.
        for page in SettingsPage::ALL {
            assert!(page.matches_query("", &text));
            assert!(page.matches_query("  \t ", &text));
        }
    }

    #[test]
    fn settings_are_found_in_the_section_that_shows_them() {
        let locations = [
            ("water reminder", SettingsPage::Notifications),
            ("hydration", SettingsPage::Notifications),
            ("claude bridge", SettingsPage::Models),
            ("profiles", SettingsPage::Models),
            ("mcp servers", SettingsPage::Integrations),
            ("maestro", SettingsPage::Integrations),
            ("terminal theme", appearance(AppearanceSection::Terminal)),
            ("banner", appearance(AppearanceSection::Terminal)),
            ("scene motion", appearance(AppearanceSection::Effects)),
            ("transparency", appearance(AppearanceSection::Effects)),
            ("panel borders", appearance(AppearanceSection::Effects)),
            ("theme library", appearance(AppearanceSection::Themes)),
            ("import theme", appearance(AppearanceSection::Themes)),
            ("font", appearance(AppearanceSection::Typography)),
            ("reading desk", appearance(AppearanceSection::Typography)),
            ("interface size", appearance(AppearanceSection::Typography)),
            ("placement", appearance(AppearanceSection::Tools)),
            ("vertical tabs", appearance(AppearanceSection::Workspace)),
            ("composer", appearance(AppearanceSection::Workspace)),
            ("task list", appearance(AppearanceSection::Workspace)),
            ("ffmpeg", SettingsPage::Devices),
            ("agent ui", SettingsPage::Agents),
            ("packages npm", SettingsPage::Extensions),
            ("engram", SettingsPage::Updates),
            ("vim keys", SettingsPage::Keyboard),
            ("keymap", SettingsPage::Keyboard),
            ("leader", SettingsPage::Keyboard),
        ];
        for (query, owner) in locations {
            assert!(
                owner.matches_query(query, &english()),
                "{query:?} must locate {}",
                english()(owner.label())
            );
        }
        assert_eq!(first("blur"), Some(appearance(AppearanceSection::Effects)));
        assert_eq!(
            first("font"),
            Some(appearance(AppearanceSection::Typography))
        );
        assert!(!SettingsPage::Agents.matches_query("hydration", &english()));
        assert!(!SettingsPage::Integrations.matches_query("claude bridge", &english()));
    }

    #[test]
    fn the_browser_choice_is_found_under_devices_first() {
        for query in ["browser", "open pages", "firefox", "inside app", "safari"] {
            assert_eq!(first(query), Some(SettingsPage::Devices), "{query:?}");
        }
    }
}
