use std::fs;
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const DEFAULT_FONT_FAMILY: &str = "Menlo";
pub const DEFAULT_FONT_SIZE_PT: f32 = 13.5;
pub const MIN_FONT_SIZE_PT: f32 = 8.0;
pub const MAX_FONT_SIZE_PT: f32 = 36.0;
pub const FONT_SIZE_STEP_PT: f32 = 1.0;
pub const DEFAULT_SCROLLBACK: usize = 1_000_000;
const MIN_SCROLLBACK: usize = 1_000;
const MAX_SCROLLBACK: usize = 10_000_000;

/// ターミナルの基本配色（RGB 0..=255）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub fg: [u8; 3],
    pub bg: [u8; 3],
    pub cursor: [u8; 3],
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            fg: [0xd8, 0xde, 0xe9],
            bg: [0x16, 0x18, 0x1e],
            cursor: [0x88, 0xc0, 0xd0],
        }
    }
}

impl ThemeColors {
    /// プリセット名からテーマ配色を返す
    pub fn from_preset(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "default" | "tent" | "dark" => Some(Self::default()),
            "tokyo-night" | "tokyonight" => Some(Self {
                fg: [0xc0, 0xca, 0xf5],
                bg: [0x1a, 0x1b, 0x26],
                cursor: [0x7a, 0xa2, 0xf7],
            }),
            "nord" => Some(Self {
                fg: [0xd8, 0xde, 0xe9],
                bg: [0x2e, 0x34, 0x40],
                cursor: [0x88, 0xc0, 0xd0],
            }),
            "solarized-dark" | "solarized" => Some(Self {
                fg: [0x93, 0xa1, 0xa1],
                bg: [0x00, 0x2b, 0x36],
                cursor: [0x2a, 0xa1, 0x98],
            }),
            "gruvbox-dark" | "gruvbox" => Some(Self {
                fg: [0xeb, 0xdb, 0xb2],
                bg: [0x28, 0x28, 0x28],
                cursor: [0xfa, 0xbd, 0x2f],
            }),
            "light" => Some(Self {
                fg: [0x24, 0x29, 0x2f],
                bg: [0xf6, 0xf8, 0xfa],
                cursor: [0x09, 0x69, 0xda],
            }),
            _ => None,
        }
    }
}

/// `~/Library/Application Support/TenT/config.toml`（または `~/.config/tent/config.toml`）から読み込む設定
#[derive(Clone, Debug, PartialEq)]
pub struct AppConfig {
    pub font_family: String,
    pub font_size: f32,
    pub theme: ThemeColors,
    pub shell: Option<String>,
    pub scrollback: usize,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            font_size: DEFAULT_FONT_SIZE_PT,
            theme: ThemeColors::default(),
            shell: None,
            scrollback: DEFAULT_SCROLLBACK,
        }
    }
}

static GLOBAL_CONFIG: OnceLock<AppConfig> = OnceLock::new();

impl AppConfig {
    /// プロセス共通の読み込み済み設定を返す（初回呼び出し時に自動ロード）
    pub fn current() -> &'static Self {
        GLOBAL_CONFIG.get_or_init(Self::load)
    }

    /// 設定ファイルの探索候補パス（優先順）
    pub fn candidate_paths() -> Vec<PathBuf> {
        let mut paths = Vec::new();
        if let Some(home) = std::env::var_os("HOME") {
            let home = PathBuf::from(home);
            paths.push(
                home.join("Library")
                    .join("Application Support")
                    .join("TenT")
                    .join("config.toml"),
            );
            paths.push(home.join(".config").join("tent").join("config.toml"));
        }
        paths
    }

    pub fn load() -> Self {
        for path in Self::candidate_paths() {
            if let Ok(content) = fs::read_to_string(&path) {
                return Self::parse(&content);
            }
        }
        Self::default()
    }

    #[cfg(test)]
    pub fn load_from(path: &Path) -> Self {
        fs::read_to_string(path)
            .map(|c| Self::parse(&c))
            .unwrap_or_default()
    }

    /// TOML サブセット（`[section]`、`key = value`、`# コメント`）をパースして `AppConfig` を生成する
    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = String::new();
        let mut fg_override: Option<[u8; 3]> = None;
        let mut bg_override: Option<[u8; 3]> = None;
        let mut cursor_override: Option<[u8; 3]> = None;

        for raw_line in content.lines() {
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].trim().to_ascii_lowercase();
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                continue;
            };
            let key = raw_key.trim().to_ascii_lowercase();
            let val = raw_val.trim();

            match (section.as_str(), key.as_str()) {
                ("", "font_family") | ("font", "family") | ("font", "font_family") => {
                    if let Some(s) = parse_toml_string(val)
                        && !s.is_empty()
                    {
                        cfg.font_family = s;
                    }
                }
                ("", "font_size") | ("font", "size") | ("font", "font_size") => {
                    if let Ok(n) = val.parse::<f32>()
                        && n.is_finite()
                    {
                        cfg.font_size = clamp_font_size(n);
                    }
                }
                ("", "theme") | ("colors", "theme") | ("theme", "name") => {
                    if let Some(s) = parse_toml_string(val)
                        && let Some(preset) = ThemeColors::from_preset(&s)
                    {
                        cfg.theme = preset;
                    }
                }
                ("", "foreground") | ("colors", "foreground") | ("colors", "fg") => {
                    if let Some(s) = parse_toml_string(val)
                        && let Some(rgb) = parse_hex_rgb(&s)
                    {
                        fg_override = Some(rgb);
                    }
                }
                ("", "background") | ("colors", "background") | ("colors", "bg") => {
                    if let Some(s) = parse_toml_string(val)
                        && let Some(rgb) = parse_hex_rgb(&s)
                    {
                        bg_override = Some(rgb);
                    }
                }
                ("", "cursor") | ("colors", "cursor") | ("colors", "cursor_color") => {
                    if let Some(s) = parse_toml_string(val)
                        && let Some(rgb) = parse_hex_rgb(&s)
                    {
                        cursor_override = Some(rgb);
                    }
                }
                ("", "shell") | ("terminal", "shell") => {
                    if let Some(s) = parse_toml_string(val)
                        && !s.is_empty()
                    {
                        cfg.shell = Some(s);
                    }
                }
                ("", "scrollback")
                | ("terminal", "scrollback")
                | ("terminal", "max_scrollback") => {
                    let digits: String = val.chars().filter(|&c| c != '_').collect();
                    if let Ok(n) = digits.parse::<usize>() {
                        cfg.scrollback = n.clamp(MIN_SCROLLBACK, MAX_SCROLLBACK);
                    }
                }
                _ => {}
            }
        }

        if let Some(fg) = fg_override {
            cfg.theme.fg = fg;
        }
        if let Some(bg) = bg_override {
            cfg.theme.bg = bg;
        }
        if let Some(cursor) = cursor_override {
            cfg.theme.cursor = cursor;
        }
        cfg
    }

    pub fn resolved_shell(&self) -> String {
        self.shell
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.trim().is_empty()))
            .unwrap_or_else(|| "/bin/zsh".to_string())
    }
}

pub fn clamp_font_size(pt: f32) -> f32 {
    if pt.is_finite() {
        (pt.clamp(MIN_FONT_SIZE_PT, MAX_FONT_SIZE_PT) * 2.0).round() / 2.0
    } else {
        DEFAULT_FONT_SIZE_PT
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return &line[..idx],
                _ => {}
            }
        }
    }
    line
}

fn parse_toml_string(val: &str) -> Option<String> {
    let val = val.trim();
    if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
        let inner = &val[1..val.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => break,
                }
            } else {
                out.push(c);
            }
        }
        Some(out)
    } else if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
        Some(val[1..val.len() - 1].to_string())
    } else if !val.is_empty() {
        Some(val.to_string())
    } else {
        None
    }
}

pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sectioned_config_toml() {
        let src = r##"
# TenT config
[font]
family = "JetBrains Mono" # comment
size = 15.5

[colors]
theme = "tokyo-night"
cursor = "#ff8800"

[terminal]
shell = "/opt/homebrew/bin/fish"
scrollback = 500_000
"##;
        let cfg = AppConfig::parse(src);
        assert_eq!(cfg.font_family, "JetBrains Mono");
        assert_eq!(cfg.font_size, 15.5);
        assert_eq!(cfg.theme.fg, [0xc0, 0xca, 0xf5]);
        assert_eq!(cfg.theme.bg, [0x1a, 0x1b, 0x26]);
        assert_eq!(cfg.theme.cursor, [0xff, 0x88, 0x00]);
        assert_eq!(cfg.shell.as_deref(), Some("/opt/homebrew/bin/fish"));
        assert_eq!(cfg.scrollback, 500_000);
    }

    #[test]
    fn test_parse_flat_keys_and_clamping() {
        let src = r##"
font_family = 'SF Mono'
font_size = 999
foreground = "#112233"
background = "#445566"
scrollback = 5
"##;
        let cfg = AppConfig::parse(src);
        assert_eq!(cfg.font_family, "SF Mono");
        assert_eq!(cfg.font_size, MAX_FONT_SIZE_PT);
        assert_eq!(cfg.theme.fg, [0x11, 0x22, 0x33]);
        assert_eq!(cfg.theme.bg, [0x44, 0x55, 0x66]);
        assert_eq!(cfg.scrollback, MIN_SCROLLBACK);
    }

    #[test]
    fn test_parse_hex_rgb_and_missing_file_fallback() {
        assert_eq!(parse_hex_rgb("#aabbcc"), Some([0xaa, 0xbb, 0xcc]));
        assert_eq!(parse_hex_rgb("123456"), Some([0x12, 0x34, 0x56]));
        assert_eq!(parse_hex_rgb("#12345"), None);
        assert_eq!(parse_hex_rgb("zzzzzz"), None);

        let fallback = AppConfig::load_from(Path::new("/nonexistent/tent/config.toml"));
        assert_eq!(fallback, AppConfig::default());
    }
}
