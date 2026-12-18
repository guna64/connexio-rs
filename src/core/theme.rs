use crate::core::storage::{read_json_or_default, write_json, AppPaths};
use egui::{Color32, Stroke, Visuals};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeColors {
    pub bg_primary: String,
    pub bg_secondary: String,
    pub bg_tertiary: String,
    pub border_color: String,
    pub accent_color: String,
    pub accent_hover: String,
    pub text_primary: String,
    pub text_secondary: String,
    pub text_muted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalThemeColors {
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub cursor_accent: String,
    pub selection_background: String,
    pub black: String,
    pub red: String,
    pub green: String,
    pub yellow: String,
    pub blue: String,
    pub magenta: String,
    pub cyan: String,
    pub white: String,
    pub bright_black: String,
    pub bright_red: String,
    pub bright_green: String,
    pub bright_yellow: String,
    pub bright_blue: String,
    pub bright_magenta: String,
    pub bright_cyan: String,
    pub bright_white: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppTheme {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub theme_type: String,
    pub colors: ThemeColors,
    pub terminal: TerminalThemeColors,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ThemeState {
    active_theme_id: String,
}

pub fn parse_hex_color(hex: &str) -> Color32 {
    let trimmed = hex.trim().trim_start_matches('#');
    match trimmed.len() {
        6 => {
            let r = u8::from_str_radix(&trimmed[0..2], 16).unwrap_or(0);
            let g = u8::from_str_radix(&trimmed[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&trimmed[4..6], 16).unwrap_or(0);
            Color32::from_rgb(r, g, b)
        }
        8 => {
            let r = u8::from_str_radix(&trimmed[0..2], 16).unwrap_or(0);
            let g = u8::from_str_radix(&trimmed[2..4], 16).unwrap_or(0);
            let b = u8::from_str_radix(&trimmed[4..6], 16).unwrap_or(0);
            let a = u8::from_str_radix(&trimmed[6..8], 16).unwrap_or(255);
            Color32::from_rgba_unmultiplied(r, g, b, a)
        }
        _ => Color32::WHITE,
    }
}

impl AppTheme {
    pub fn bg_primary(&self) -> Color32 {
        parse_hex_color(&self.colors.bg_primary)
    }
    pub fn bg_secondary(&self) -> Color32 {
        parse_hex_color(&self.colors.bg_secondary)
    }
    pub fn bg_tertiary(&self) -> Color32 {
        parse_hex_color(&self.colors.bg_tertiary)
    }
    pub fn border(&self) -> Color32 {
        parse_hex_color(&self.colors.border_color)
    }
    pub fn accent(&self) -> Color32 {
        parse_hex_color(&self.colors.accent_color)
    }
    pub fn accent_hover(&self) -> Color32 {
        parse_hex_color(&self.colors.accent_hover)
    }
    pub fn text_primary(&self) -> Color32 {
        parse_hex_color(&self.colors.text_primary)
    }
    pub fn text_secondary(&self) -> Color32 {
        parse_hex_color(&self.colors.text_secondary)
    }
    pub fn text_muted(&self) -> Color32 {
        parse_hex_color(&self.colors.text_muted)
    }

    pub fn ansi_color(&self, idx: u8) -> Color32 {
        let t = &self.terminal;
        let hex = match idx {
            0 => &t.black,
            1 => &t.red,
            2 => &t.green,
            3 => &t.yellow,
            4 => &t.blue,
            5 => &t.magenta,
            6 => &t.cyan,
            7 => &t.white,
            8 => &t.bright_black,
            9 => &t.bright_red,
            10 => &t.bright_green,
            11 => &t.bright_yellow,
            12 => &t.bright_blue,
            13 => &t.bright_magenta,
            14 => &t.bright_cyan,
            _ => &t.bright_white,
        };
        parse_hex_color(hex)
    }

    pub fn to_egui_visuals(&self) -> Visuals {
        let mut v = if self.theme_type == "light" {
            Visuals::light()
        } else {
            Visuals::dark()
        };
        let bg1 = self.bg_primary();
        let bg2 = self.bg_secondary();
        let bg3 = self.bg_tertiary();
        let border = self.border();
        let accent = self.accent();
        let text = self.text_primary();
        let text2 = self.text_secondary();

        v.panel_fill = bg2;
        v.window_fill = bg2;
        v.extreme_bg_color = bg1;
        v.faint_bg_color = bg3;
        v.code_bg_color = bg1;
        v.override_text_color = Some(text);
        v.selection.bg_fill = Color32::from_rgba_unmultiplied(
            accent.r(),
            accent.g(),
            accent.b(),
            65,
        );
        v.selection.stroke = Stroke::new(1.0_f32, accent);
        v.window_stroke = Stroke::new(1.0_f32, border);

        v.widgets.noninteractive.bg_fill = bg2;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text2);

        v.widgets.inactive.bg_fill = bg3;
        v.widgets.inactive.weak_bg_fill = bg3;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text);

        v.widgets.hovered.bg_fill = bg3;
        v.widgets.hovered.weak_bg_fill = bg3;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, text);

        v.widgets.active.bg_fill = accent;
        v.widgets.active.weak_bg_fill = accent;
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, self.accent_hover());
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, bg1);

        v
    }
}

pub fn list() -> Vec<AppTheme> {
    vec![
        AppTheme {
            id: "connexio-dark".to_string(),
            name: "Connexio Dark".to_string(),
            theme_type: "dark".to_string(),
            colors: ThemeColors {
                bg_primary: "#090d14".to_string(),
                bg_secondary: "#101622".to_string(),
                bg_tertiary: "#172033".to_string(),
                border_color: "#263348".to_string(),
                accent_color: "#38bdf8".to_string(),
                accent_hover: "#0ea5e9".to_string(),
                text_primary: "#e5eefb".to_string(),
                text_secondary: "#9fb1ca".to_string(),
                text_muted: "#65758d".to_string(),
            },
            terminal: TerminalThemeColors {
                background: "#090d14".to_string(),
                foreground: "#e5eefb".to_string(),
                cursor: "#38bdf8".to_string(),
                cursor_accent: "#090d14".to_string(),
                selection_background: "#38bdf840".to_string(),
                black: "#1e2030".to_string(),
                red: "#f87171".to_string(),
                green: "#4ade80".to_string(),
                yellow: "#fbbf24".to_string(),
                blue: "#60a5fa".to_string(),
                magenta: "#c084fc".to_string(),
                cyan: "#22d3ee".to_string(),
                white: "#e2e8f0".to_string(),
                bright_black: "#64748b".to_string(),
                bright_red: "#fca5a5".to_string(),
                bright_green: "#86efac".to_string(),
                bright_yellow: "#fde68a".to_string(),
                bright_blue: "#93c5fd".to_string(),
                bright_magenta: "#d8b4fe".to_string(),
                bright_cyan: "#67e8f9".to_string(),
                bright_white: "#f8fafc".to_string(),
            },
        },
        AppTheme {
            id: "connexio-light".to_string(),
            name: "Connexio Light".to_string(),
            theme_type: "light".to_string(),
            colors: ThemeColors {
                bg_primary: "#ffffff".to_string(),
                bg_secondary: "#f8fafc".to_string(),
                bg_tertiary: "#f1f5f9".to_string(),
                border_color: "#e2e8f0".to_string(),
                accent_color: "#0ea5e9".to_string(),
                accent_hover: "#0284c7".to_string(),
                text_primary: "#1e293b".to_string(),
                text_secondary: "#475569".to_string(),
                text_muted: "#94a3b8".to_string(),
            },
            terminal: TerminalThemeColors {
                background: "#ffffff".to_string(),
                foreground: "#1e293b".to_string(),
                cursor: "#0ea5e9".to_string(),
                cursor_accent: "#ffffff".to_string(),
                selection_background: "#0ea5e930".to_string(),
                black: "#1e293b".to_string(),
                red: "#dc2626".to_string(),
                green: "#16a34a".to_string(),
                yellow: "#ca8a04".to_string(),
                blue: "#2563eb".to_string(),
                magenta: "#9333ea".to_string(),
                cyan: "#0891b2".to_string(),
                white: "#f8fafc".to_string(),
                bright_black: "#64748b".to_string(),
                bright_red: "#ef4444".to_string(),
                bright_green: "#22c55e".to_string(),
                bright_yellow: "#eab308".to_string(),
                bright_blue: "#3b82f6".to_string(),
                bright_magenta: "#a855f7".to_string(),
                bright_cyan: "#06b6d4".to_string(),
                bright_white: "#ffffff".to_string(),
            },
        },
        AppTheme {
            id: "midnight-ocean".to_string(),
            name: "Midnight Ocean".to_string(),
            theme_type: "dark".to_string(),
            colors: ThemeColors {
                bg_primary: "#0a192f".to_string(),
                bg_secondary: "#112240".to_string(),
                bg_tertiary: "#1d3461".to_string(),
                border_color: "#233554".to_string(),
                accent_color: "#64ffda".to_string(),
                accent_hover: "#4fd1c5".to_string(),
                text_primary: "#ccd6f6".to_string(),
                text_secondary: "#8892b0".to_string(),
                text_muted: "#495670".to_string(),
            },
            terminal: TerminalThemeColors {
                background: "#0a192f".to_string(),
                foreground: "#ccd6f6".to_string(),
                cursor: "#64ffda".to_string(),
                cursor_accent: "#0a192f".to_string(),
                selection_background: "#64ffda30".to_string(),
                black: "#112240".to_string(),
                red: "#ff6b6b".to_string(),
                green: "#64ffda".to_string(),
                yellow: "#ffd93d".to_string(),
                blue: "#57c7ff".to_string(),
                magenta: "#c792ea".to_string(),
                cyan: "#89ddff".to_string(),
                white: "#ccd6f6".to_string(),
                bright_black: "#495670".to_string(),
                bright_red: "#ff8a8a".to_string(),
                bright_green: "#9effec".to_string(),
                bright_yellow: "#ffe566".to_string(),
                bright_blue: "#82d7ff".to_string(),
                bright_magenta: "#dbb4f3".to_string(),
                bright_cyan: "#a6e7ff".to_string(),
                bright_white: "#e6f1ff".to_string(),
            },
        },
    ]
}

pub fn get_active(paths: &AppPaths) -> AppTheme {
    let state: ThemeState = read_json_or_default(&paths.file("theme.json"));
    let active_id = if state.active_theme_id.is_empty() {
        "connexio-dark"
    } else {
        state.active_theme_id.as_str()
    };
    list()
        .into_iter()
        .find(|t| t.id == active_id)
        .unwrap_or_else(|| list().remove(0))
}

pub fn set_active(paths: &AppPaths, theme_id: &str) -> Result<(), String> {
    write_json(
        &paths.file("theme.json"),
        &ThemeState {
            active_theme_id: theme_id.to_string(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_rgb_and_rgba() {
        assert_eq!(parse_hex_color("#38bdf8"), Color32::from_rgb(0x38, 0xbd, 0xf8));
        assert_eq!(
            parse_hex_color("#38bdf840"),
            Color32::from_rgba_unmultiplied(0x38, 0xbd, 0xf8, 0x40)
        );
    }
}
