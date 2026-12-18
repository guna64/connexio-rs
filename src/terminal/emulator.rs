use crate::core::theme::{parse_hex_color, AppTheme};
use egui::{Color32, Key, Modifiers};
use std::time::{Duration, Instant};

pub struct TerminalEmulator {
    parser: vt100::Parser,
    pub cols: u16,
    pub rows: u16,
    pub scrollback_offset: usize,
    pub exited: bool,
    pub last_output_at: Option<Instant>,
    pub search_query: String,
    pub search_open: bool,
}

impl TerminalEmulator {
    pub fn new(rows: u16, cols: u16, scrollback_len: usize) -> Self {
        Self {
            parser: vt100::Parser::new(rows.max(2), cols.max(10), scrollback_len),
            cols: cols.max(10),
            rows: rows.max(2),
            scrollback_offset: 0,
            exited: false,
            last_output_at: None,
            search_query: String::new(),
            search_open: false,
        }
    }

    pub fn process(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.last_output_at = Some(Instant::now());
        }
        self.parser.process(bytes);
    }

    pub fn is_recently_active(&self, window: Duration) -> bool {
        !self.exited
            && self
                .last_output_at
                .map(|ts| ts.elapsed() <= window)
                .unwrap_or(false)
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> bool {
        let rows = rows.max(2);
        let cols = cols.max(10);
        if self.rows == rows && self.cols == cols {
            return false;
        }
        self.rows = rows;
        self.cols = cols;
        self.parser.set_size(rows, cols);
        true
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn set_scrollback(&mut self, offset: usize) {
        self.parser.set_scrollback(offset);
        self.scrollback_offset = self.parser.screen().scrollback();
    }

    pub fn scroll_by(&mut self, delta_lines: isize) {
        let current = self.parser.screen().scrollback() as isize;
        let next = (current + delta_lines).max(0) as usize;
        self.set_scrollback(next);
    }

    pub fn scroll_to_bottom(&mut self) {
        if self.scrollback_offset != 0 {
            self.set_scrollback(0);
        }
    }

    pub fn clear_screen(&mut self) {
        self.parser.process(b"\x1b[2J\x1b[H");
        self.set_scrollback(0);
    }

    pub fn visible_text(&self) -> String {
        self.parser.screen().contents()
    }
}

pub fn xterm_256_color(idx: u8, theme: &AppTheme) -> Color32 {
    if idx < 16 {
        return theme.ansi_color(idx);
    }
    if idx < 232 {
        let n = idx - 16;
        let r = n / 36;
        let g = (n % 36) / 6;
        let b = n % 6;
        let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
        return Color32::from_rgb(level(r), level(g), level(b));
    }
    let gray = 8 + (idx - 232) * 10;
    Color32::from_rgb(gray, gray, gray)
}

pub fn vt100_color_to_egui(color: vt100::Color, default: Color32, theme: &AppTheme) -> Color32 {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(idx) => xterm_256_color(idx, theme),
        vt100::Color::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

pub fn terminal_default_fg(theme: &AppTheme) -> Color32 {
    parse_hex_color(&theme.terminal.foreground)
}

pub fn terminal_default_bg(theme: &AppTheme) -> Color32 {
    parse_hex_color(&theme.terminal.background)
}

pub fn terminal_cursor_color(theme: &AppTheme) -> Color32 {
    parse_hex_color(&theme.terminal.cursor)
}

/// Encode an `egui::Key` + `Modifiers` into VT100/xterm bytes for the PTY.
pub fn encode_key(key: Key, modifiers: Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    // Ctrl+<letter> -> ASCII control codes 0x01..0x1A
    if modifiers.ctrl && !modifiers.alt && !modifiers.shift {
        let ctrl_byte = match key {
            Key::A => Some(0x01),
            Key::B => Some(0x02),
            Key::C => Some(0x03),
            Key::D => Some(0x04),
            Key::E => Some(0x05),
            Key::F => Some(0x06),
            Key::G => Some(0x07),
            Key::H => Some(0x08),
            Key::I => Some(0x09),
            Key::J => Some(0x0A),
            Key::K => Some(0x0B),
            Key::L => Some(0x0C),
            Key::M => Some(0x0D),
            Key::N => Some(0x0E),
            Key::O => Some(0x0F),
            Key::P => Some(0x10),
            Key::Q => Some(0x11),
            Key::R => Some(0x12),
            Key::S => Some(0x13),
            Key::T => Some(0x14),
            Key::U => Some(0x15),
            Key::V => Some(0x16),
            Key::W => Some(0x17),
            Key::X => Some(0x18),
            Key::Y => Some(0x19),
            Key::Z => Some(0x1A),
            Key::OpenBracket => Some(0x1B),
            Key::Backslash => Some(0x1C),
            Key::CloseBracket => Some(0x1D),
            _ => None,
        };
        if let Some(b) = ctrl_byte {
            return Some(vec![b]);
        }
    }

    // Alt+<letter> -> ESC + lowercase ASCII (used by terminal TUIs e.g. Alt+V image paste)
    if modifiers.alt && !modifiers.ctrl {
        let alt_char = match key {
            Key::A => Some(b'a'),
            Key::B => Some(b'b'),
            Key::C => Some(b'c'),
            Key::D => Some(b'd'),
            Key::E => Some(b'e'),
            Key::F => Some(b'f'),
            Key::G => Some(b'g'),
            Key::H => Some(b'h'),
            Key::I => Some(b'i'),
            Key::J => Some(b'j'),
            Key::K => Some(b'k'),
            Key::L => Some(b'l'),
            Key::M => Some(b'm'),
            Key::N => Some(b'n'),
            Key::O => Some(b'o'),
            Key::P => Some(b'p'),
            Key::Q => Some(b'q'),
            Key::R => Some(b'r'),
            Key::S => Some(b's'),
            Key::T => Some(b't'),
            Key::U => Some(b'u'),
            Key::V => Some(b'v'),
            Key::W => Some(b'w'),
            Key::X => Some(b'x'),
            Key::Y => Some(b'y'),
            Key::Z => Some(b'z'),
            _ => None,
        };
        if let Some(ch) = alt_char {
            return Some(vec![0x1b, ch]);
        }
    }

    let seq: &[u8] = match key {
        Key::Enter => b"\r",
        Key::Backspace => b"\x7f",
        Key::Tab => {
            if modifiers.shift {
                b"\x1b[Z"
            } else {
                b"\t"
            }
        }
        Key::Escape => b"\x1b",
        Key::ArrowUp => {
            if app_cursor {
                b"\x1bOA"
            } else {
                b"\x1b[A"
            }
        }
        Key::ArrowDown => {
            if app_cursor {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            }
        }
        Key::ArrowRight => {
            if app_cursor {
                b"\x1bOC"
            } else {
                b"\x1b[C"
            }
        }
        Key::ArrowLeft => {
            if app_cursor {
                b"\x1bOD"
            } else {
                b"\x1b[D"
            }
        }
        Key::Home => b"\x1b[H",
        Key::End => b"\x1b[F",
        Key::Insert => b"\x1b[2~",
        Key::Delete => b"\x1b[3~",
        Key::PageUp => b"\x1b[5~",
        Key::PageDown => b"\x1b[6~",
        Key::F1 => b"\x1bOP",
        Key::F2 => b"\x1bOQ",
        Key::F3 => b"\x1bOR",
        Key::F4 => b"\x1bOS",
        Key::F5 => b"\x1b[15~",
        Key::F6 => b"\x1b[17~",
        Key::F7 => b"\x1b[18~",
        Key::F8 => b"\x1b[19~",
        Key::F9 => b"\x1b[20~",
        Key::F10 => b"\x1b[21~",
        Key::F11 => b"\x1b[23~",
        Key::F12 => b"\x1b[24~",
        _ => return None,
    };

    Some(seq.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::theme;

    #[test]
    fn processes_ansi_text_and_cursor() {
        let mut emu = TerminalEmulator::new(24, 80, 500);
        emu.process(b"\x1b[32mHello\x1b[0m Connexio");
        let text = emu.visible_text();
        assert!(text.contains("Hello Connexio"));
        let cell = emu.screen().cell(0, 0).unwrap();
        assert_eq!(cell.contents(), "H");
        assert_eq!(cell.fgcolor(), vt100::Color::Idx(2));
    }

    #[test]
    fn encodes_ctrl_c_and_arrows() {
        assert_eq!(
            encode_key(Key::C, Modifiers::CTRL, false),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_key(Key::V, Modifiers::ALT, false),
            Some(vec![0x1b, b'v'])
        );
        assert_eq!(
            encode_key(Key::ArrowUp, Modifiers::NONE, false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_key(Key::ArrowUp, Modifiers::NONE, true),
            Some(b"\x1bOA".to_vec())
        );
    }

    #[test]
    fn maps_xterm_256_cube_and_grayscale() {
        let t = theme::list().remove(0);
        // 16 = rgb(0,0,0), 21 = rgb(0,0,255), 232 = gray(8)
        assert_eq!(xterm_256_color(16, &t), Color32::from_rgb(0, 0, 0));
        assert_eq!(xterm_256_color(21, &t), Color32::from_rgb(0, 0, 255));
        assert_eq!(xterm_256_color(232, &t), Color32::from_rgb(8, 8, 8));
    }
}
