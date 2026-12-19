// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Looks. "Phosphor Modern" (the default) uses Phosphor Mic's tokens, copied
//! token for token (design guide: never invent colours in an app). Convert
//! uses the suite's GREEN token as its accent and white hairlines for
//! structure, per the Dec 2026 suite look (DECISIONS D16).
//! "System" follows the desktop's own light/dark libadwaita colors.

use gtk::gdk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    PhosphorModern,
    System,
}

impl Look {
    pub fn id(self) -> &'static str {
        match self {
            Look::PhosphorModern => "modern",
            Look::System => "system",
        }
    }

    pub fn from_id(id: &str) -> Look {
        match id {
            "system" => Look::System,
            _ => Look::PhosphorModern,
        }
    }
}

#[allow(dead_code)]
/// Phosphor MODERN tokens (phosphor/ui/theme.py, `_MODERN`).
mod modern {
    pub const DEFAULT_BG: &str = "#111318"; // window
    pub const DEFAULT_FG: &str = "#e3e6ec";
    pub const PANEL_BG: &str = "#0d0f13"; // header bar
    pub const PANEL_FACE: &str = "#171a21"; // cards / rows
    pub const PANEL_EDGE: &str = "#262b35";
    pub const LABEL: &str = "#c4c9d4";
    pub const DIM: &str = "#737b8a";
    pub const ACCENT: &str = "#8ab4ff";
    pub const SELECT_BG: &str = "#24314a";
    pub const BTN: &str = "#1b1f27";
    pub const INPUT_BG: &str = "#14171d";
    pub const STATUS_BG: &str = "#0b0d10";
    pub const GREEN: &str = "#4ade80";
    pub const AMBER: &str = "#f2b25c";
    pub const RED: &str = "#f26b6b";
    pub const FONT: &str = r#""Inter", "Noto Sans", "Cantarell", "DejaVu Sans", sans-serif"#;
}

/// Widget styling shared by every look (meters, readouts).
fn base_css(look: Look) -> String {
    let (green, line, face) = match look {
        Look::PhosphorModern => (modern::GREEN, "rgba(255,255,255,0.22)", modern::PANEL_FACE),
        Look::System => ("@accent_color", "alpha(currentColor,0.18)", "@card_bg_color"),
    };
    format!(
        r#"
.pc-drop {{ border: 2px dashed {line}; border-radius: 18px; padding: 36px 24px; background-color: {face}; }}
.pc-drop.pc-hover {{ border-color: {green}; }}
.pc-drop-title {{ font-size: 1.5em; font-weight: 800; }}
.pc-goal {{ border: 1px solid {line}; border-radius: 12px; padding: 12px 14px; background-color: {face}; }}
.pc-goal .pc-goal-title {{ font-weight: 700; }}
.pc-goal:hover {{ border-color: rgba(255,255,255,0.45); }}
.pc-goal.pc-selected {{ border-color: {green}; box-shadow: inset 0 0 0 1px {green}; }}
.pc-goal.pc-selected .pc-goal-title {{ color: {green}; }}
.pc-mono {{ font-family: monospace; font-size: 0.92em; }}
.pc-green {{ color: {green}; }}
.pc-job {{ padding: 12px 14px; }}
.pc-job progressbar trough {{ min-height: 6px; }}
.pc-job progressbar progress {{ min-height: 6px; background-color: {green}; }}
"#
    )
}

/// Phosphor Modern as libadwaita colors. libadwaita 1.6+ reads CSS
/// variables; 1.5 reads `@define-color`. Each version gets only the syntax it
/// understands, so neither logs parse warnings.
fn modern_css() -> String {
    use modern::*;
    let pairs: [(&str, &str); 26] = [
        ("window_bg_color", DEFAULT_BG),
        ("window_fg_color", DEFAULT_FG),
        ("view_bg_color", DEFAULT_BG),
        ("view_fg_color", DEFAULT_FG),
        ("headerbar_bg_color", PANEL_BG),
        ("headerbar_fg_color", DEFAULT_FG),
        ("headerbar_border_color", PANEL_EDGE),
        ("headerbar_backdrop_color", PANEL_BG),
        ("headerbar_shade_color", "rgba(0,0,0,0.6)"),
        ("card_bg_color", PANEL_FACE),
        ("card_fg_color", DEFAULT_FG),
        ("card_shade_color", "rgba(0,0,0,0.5)"),
        ("popover_bg_color", PANEL_FACE),
        ("popover_fg_color", DEFAULT_FG),
        ("dialog_bg_color", PANEL_FACE),
        ("dialog_fg_color", DEFAULT_FG),
        ("accent_bg_color", "#1f6b3d"),
        ("accent_fg_color", "#ffffff"),
        ("accent_color", GREEN),
        ("success_color", GREEN),
        ("success_bg_color", "#1f6b3d"),
        ("warning_color", AMBER),
        ("warning_bg_color", "#7a5520"),
        ("error_color", RED),
        ("destructive_bg_color", "#a63a3a"),
        ("borders", PANEL_EDGE),
    ];
    let new_syntax = adw::major_version() > 1 || adw::minor_version() >= 6;
    let mut css = String::new();
    if new_syntax {
        css.push_str(":root {\n");
        for (k, v) in pairs {
            css.push_str(&format!("  --{}: {v};\n", k.replace('_', "-")));
        }
        css.push_str("}\n");
    } else {
        for (k, v) in pairs {
            css.push_str(&format!("@define-color {k} {v};\n"));
        }
    }
    css.push_str(&format!(
        r#"
window, .background {{ font-family: {FONT}; }}
.dim-label, row .subtitle, preferencesgroup .description {{ color: {DIM}; opacity: 1; }}
row .title {{ color: {LABEL}; }}
headerbar {{ box-shadow: inset 0 -1px {PANEL_EDGE}; }}
.boxed-list, list.boxed-list {{ box-shadow: 0 0 0 1px {PANEL_EDGE}; }}
banner > revealer > widget {{ background-color: {STATUS_BG}; }}
button.flat:hover, menubutton > button:hover {{ background-color: {BTN}; }}
dropdown > button, entry {{ background-color: {INPUT_BG}; }}
scale trough {{ background-color: {PANEL_EDGE}; }}
scale highlight {{ background-color: {GREEN}; }}
switch:checked {{ background-color: #1f6b3d; }}
button.suggested-action {{ background-color: #1f6b3d; color: #ffffff; }}
button.suggested-action:hover {{ filter: brightness(1.15); }}
list row:selected, row:selected {{ background-color: {SELECT_BG}; }}
levelbar trough {{ background-color: {STATUS_BG}; }}
"#
    ));
    css
}

/// Keeps the providers so looks can be switched live.
pub struct Themer {
    base: gtk::CssProvider,
    look: gtk::CssProvider,
}

impl Themer {
    pub fn install() -> Themer {
        let t = Themer {
            base: gtk::CssProvider::new(),
            look: gtk::CssProvider::new(),
        };
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &t.look,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            gtk::style_context_add_provider_for_display(
                &display,
                &t.base,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
        }
        t
    }

    pub fn apply(&self, look: Look) {
        let sm = adw::StyleManager::default();
        match look {
            Look::PhosphorModern => {
                // Modern is a dark look regardless of the desktop setting.
                sm.set_color_scheme(adw::ColorScheme::ForceDark);
                self.look.load_from_string(&modern_css());
            }
            Look::System => {
                sm.set_color_scheme(adw::ColorScheme::Default);
                self.look.load_from_string("");
            }
        }
        self.base.load_from_string(&base_css(look));
    }
}
