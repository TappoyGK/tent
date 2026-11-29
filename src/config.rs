use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

pub const DEFAULT_FONT_FAMILY: &str = "Menlo";
pub const DEFAULT_FONT_SIZE_PT: f32 = 13.5;
pub const MIN_FONT_SIZE_PT: f32 = 8.0;
pub const MAX_FONT_SIZE_PT: f32 = 36.0;
pub const FONT_SIZE_STEP_PT: f32 = 1.0;
/// 既定のスクロールバック上限（バイト数: 1 MiB）
pub const DEFAULT_SCROLLBACK_BYTES: usize = 1_000_000;
pub const MIN_SCROLLBACK_BYTES: usize = 1_000;
pub const MAX_SCROLLBACK_BYTES: usize = 10_000_000;
#[cfg(not(test))]
const MAX_CONFIG_LOG_BYTES: u64 = 64 * 1024;

#[cfg(not(test))]
static CONFIG_LOG_ROTATED: AtomicBool = AtomicBool::new(false);

/// 起動時の設定読み込み・検証で発生した警告の要約（GUI ダイアログ通知用）
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigWarningSummary {
    /// `config.toml` の TOML 構文エラーにより全体が既定値へ戻ったか
    pub has_parse_error: bool,
    /// 発生した警告メッセージ一覧
    pub warnings: Vec<String>,
}

static STARTUP_WARNINGS: OnceLock<Mutex<ConfigWarningSummary>> = OnceLock::new();

fn record_startup_warning(msg: &str, is_parse_error: bool) {
    #[cfg(not(test))]
    {
        let mutex = STARTUP_WARNINGS.get_or_init(|| Mutex::new(ConfigWarningSummary::default()));
        if let Ok(mut summary) = mutex.lock() {
            if is_parse_error {
                summary.has_parse_error = true;
            }
            summary.warnings.push(msg.to_string());
        }
    }
    #[cfg(test)]
    {
        let _ = (msg, is_parse_error, &STARTUP_WARNINGS);
    }
}

/// 起動時に蓄積された設定警告を取り出してクリアする
pub fn take_startup_warnings() -> ConfigWarningSummary {
    let mutex = STARTUP_WARNINGS.get_or_init(|| Mutex::new(ConfigWarningSummary::default()));
    mutex
        .lock()
        .map(|mut s| std::mem::take(&mut *s))
        .unwrap_or_default()
}

/// 設定警告の要約から起動時ダイアログの `(タイトル, 本文)` を組み立てる。
/// 警告がない場合は `None` を返す。
pub fn build_config_warning_dialog(
    summary: &ConfigWarningSummary,
    log_path: &Path,
) -> Option<(String, String)> {
    if !summary.has_parse_error && summary.warnings.is_empty() {
        return None;
    }
    let log_str = log_path.display();
    if summary.has_parse_error {
        let title = "config.toml を読み込めませんでした".to_string();
        let body = format!(
            "config.toml に構文エラーがあるため、すべての設定を既定値で起動しました。\n\n\
             詳細（行・列・エラー内容）は以下のログファイルを確認してください：\n{log_str}"
        );
        return Some((title, body));
    }

    let count = summary.warnings.len();
    let mut preview = String::new();
    for msg in summary.warnings.iter().take(3) {
        preview.push_str("• ");
        preview.push_str(msg);
        preview.push('\n');
    }
    if count > 3 {
        preview.push_str(&format!("…他 {} 件\n", count - 3));
    }
    let title = "config.toml の設定に警告があります".to_string();
    let body = format!(
        "設定の一部に無効な項目があったため、該当項目を既定値へ戻して起動しました（{count} 件）。\n\n\
         {preview}\n\
         詳細は以下のログファイルを確認してください：\n{log_str}"
    );
    Some((title, body))
}

/// 設定・起動時の警告を標準エラーおよびログファイル（`~/Library/Logs/TenT/config.log`）へ記録する
pub fn log_config_warning(msg: &str) {
    record_startup_warning(msg, false);
    write_config_warning_io(msg);
}

fn log_config_parse_error(msg: &str) {
    record_startup_warning(msg, true);
    write_config_warning_io(msg);
}

fn write_config_warning_io(msg: &str) {
    eprintln!("{msg}");
    #[cfg(not(test))]
    {
        use std::io::Write;
        let log_path = config_log_path();
        if let Some(parent) = log_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        // プロセス最初の書き込み時にログが上限を超えていれば切り詰めて肥大化を防ぐ
        let truncate = !CONFIG_LOG_ROTATED.swap(true, Ordering::Relaxed)
            && fs::metadata(&log_path)
                .map(|m| m.len() >= MAX_CONFIG_LOG_BYTES)
                .unwrap_or(false);
        let mut opts = fs::OpenOptions::new();
        opts.create(true);
        if truncate {
            opts.write(true).truncate(true);
        } else {
            opts.append(true);
        }
        if let Ok(mut f) = opts.open(&log_path) {
            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = writeln!(f, "[{ts}] {msg}");
        }
    }
}

pub fn config_log_path_for_home(home: Option<&Path>) -> PathBuf {
    match home {
        Some(h) => h
            .join("Library")
            .join("Logs")
            .join("TenT")
            .join("config.log"),
        None => PathBuf::from("/tmp/tent-config.log"),
    }
}

pub fn config_log_path() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    config_log_path_for_home(home.as_deref())
}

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
    /// スクロールバック上限（バイト数）
    pub scrollback_bytes: usize,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            font_size: DEFAULT_FONT_SIZE_PT,
            theme: ThemeColors::default(),
            shell: None,
            scrollback_bytes: DEFAULT_SCROLLBACK_BYTES,
        }
    }
}

static GLOBAL_CONFIG: OnceLock<AppConfig> = OnceLock::new();

impl AppConfig {
    /// プロセス共通の読み込み済み設定を返す（テスト時はユーザーの HOME に依存しないよう既定値を返す）
    pub fn current() -> &'static Self {
        #[cfg(test)]
        {
            GLOBAL_CONFIG.get_or_init(Self::default)
        }
        #[cfg(not(test))]
        {
            GLOBAL_CONFIG.get_or_init(Self::load)
        }
    }

    /// 指定ホームディレクトリに対する設定ファイル探索候補パス（優先順）
    pub fn candidate_paths_for_home(home: &Path) -> Vec<PathBuf> {
        vec![
            home.join("Library")
                .join("Application Support")
                .join("TenT")
                .join("config.toml"),
            home.join(".config").join("tent").join("config.toml"),
        ]
    }

    /// 設定ファイルの探索候補パス（優先順）
    #[cfg(not(test))]
    pub fn candidate_paths() -> Vec<PathBuf> {
        std::env::var_os("HOME")
            .map(|h| Self::candidate_paths_for_home(Path::new(&h)))
            .unwrap_or_default()
    }

    /// 候補パスを優先順に読み込み、最初に読めた設定ファイルをパースする
    pub fn load_from_candidates(paths: &[PathBuf]) -> Self {
        for path in paths {
            match fs::read_to_string(path) {
                Ok(content) => return Self::parse(&content),
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => {
                    log_config_warning(&format!(
                        "TenT: failed to read `{}`: {err}",
                        path.display()
                    ));
                }
            }
        }
        Self::default()
    }

    #[cfg(not(test))]
    pub fn load() -> Self {
        Self::load_from_candidates(&Self::candidate_paths())
    }

    /// `toml` クレートで `config.toml` をパースして `AppConfig` を生成する。
    /// 構文エラー・不正な値・未知のキーは警告ログへ記録して既定値を維持する。
    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);
        let root: toml::Table = match toml::from_str(content) {
            Ok(table) => table,
            Err(err) => {
                log_config_parse_error(&format!("TenT config.toml: parse error: {err}"));
                return cfg;
            }
        };

        let mut fg_override: Option<[u8; 3]> = None;
        let mut bg_override: Option<[u8; 3]> = None;
        let mut cursor_override: Option<[u8; 3]> = None;

        for (key, val) in &root {
            if let toml::Value::Table(sub) = val {
                for (sub_key, sub_val) in sub {
                    apply_config_entry(
                        key,
                        sub_key,
                        sub_val,
                        &mut cfg,
                        &mut fg_override,
                        &mut bg_override,
                        &mut cursor_override,
                    );
                }
            } else {
                apply_config_entry(
                    "",
                    key,
                    val,
                    &mut cfg,
                    &mut fg_override,
                    &mut bg_override,
                    &mut cursor_override,
                );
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

    /// 設定されたシェルを検証・解決して実行可能な絶対パスを返す（プロセス内で 1 回のみ解決・キャッシュする）。
    /// 絶対パス・`~` 展開・`PATH`（および Homebrew 等の標準パス）検索に対応し、
    /// 実行不可や引数付き文字列は拒否して `$SHELL` → `/bin/zsh` へフォールバックする。
    pub fn resolved_shell(&self) -> &'static str {
        static RESOLVED_SHELL: OnceLock<String> = OnceLock::new();
        RESOLVED_SHELL
            .get_or_init(|| resolve_valid_shell_from(self.shell.as_deref()))
            .as_str()
    }
}

fn value_as_f32(val: &toml::Value) -> Option<f32> {
    match val {
        toml::Value::Float(f) if f.is_finite() => Some(*f as f32),
        toml::Value::Integer(i) => Some(*i as f32),
        _ => None,
    }
}

fn value_as_usize(val: &toml::Value) -> Option<usize> {
    match val {
        toml::Value::Integer(i) => usize::try_from(*i).ok(),
        _ => None,
    }
}

fn apply_config_entry(
    section: &str,
    key: &str,
    val: &toml::Value,
    cfg: &mut AppConfig,
    fg_override: &mut Option<[u8; 3]>,
    bg_override: &mut Option<[u8; 3]>,
    cursor_override: &mut Option<[u8; 3]>,
) {
    let label = if section.is_empty() {
        key.to_string()
    } else {
        format!("{section}.{key}")
    };

    match (section, key) {
        ("", "font_family") | ("font", "family") | ("font", "font_family") => match val.as_str() {
            Some(s) if !s.is_empty() => cfg.font_family = s.to_string(),
            _ => log_config_warning(&format!(
                "TenT config.toml: invalid `{label}` value `{val:?}`"
            )),
        },
        ("", "font_size") | ("font", "size") | ("font", "font_size") => match value_as_f32(val) {
            Some(n) => cfg.font_size = clamp_font_size(n),
            None => log_config_warning(&format!(
                "TenT config.toml: invalid `{label}` value `{val:?}`"
            )),
        },
        ("", "theme") | ("colors", "theme") | ("theme", "name") => {
            match val.as_str().and_then(ThemeColors::from_preset) {
                Some(preset) => cfg.theme = preset,
                None => log_config_warning(&format!("TenT config.toml: unknown theme `{val:?}`")),
            }
        }
        ("", "foreground") | ("colors", "foreground") | ("colors", "fg") => {
            match val.as_str().and_then(parse_hex_rgb) {
                Some(rgb) => *fg_override = Some(rgb),
                None => log_config_warning(&format!(
                    "TenT config.toml: invalid `{label}` color `{val:?}`"
                )),
            }
        }
        ("", "background") | ("colors", "background") | ("colors", "bg") => {
            match val.as_str().and_then(parse_hex_rgb) {
                Some(rgb) => *bg_override = Some(rgb),
                None => log_config_warning(&format!(
                    "TenT config.toml: invalid `{label}` color `{val:?}`"
                )),
            }
        }
        ("", "cursor") | ("colors", "cursor") | ("colors", "cursor_color") => {
            match val.as_str().and_then(parse_hex_rgb) {
                Some(rgb) => *cursor_override = Some(rgb),
                None => log_config_warning(&format!(
                    "TenT config.toml: invalid `{label}` color `{val:?}`"
                )),
            }
        }
        ("", "shell") | ("terminal", "shell") => match val.as_str() {
            Some(s) if !s.is_empty() => cfg.shell = Some(s.to_string()),
            _ => log_config_warning(&format!(
                "TenT config.toml: invalid `{label}` value `{val:?}`"
            )),
        },
        ("", "scrollback_bytes") | ("terminal", "scrollback_bytes") => match value_as_usize(val) {
            Some(n) => {
                cfg.scrollback_bytes = n.clamp(MIN_SCROLLBACK_BYTES, MAX_SCROLLBACK_BYTES);
            }
            None => log_config_warning(&format!(
                "TenT config.toml: invalid `{label}` value `{val:?}`"
            )),
        },
        ("", "scrollback") | ("terminal", "scrollback") | ("terminal", "max_scrollback") => {
            log_config_warning(&format!(
                "TenT config.toml: `{label}` is not supported; use `scrollback_bytes` (in bytes)"
            ));
        }
        _ => {
            log_config_warning(&format!("TenT config.toml: unknown key `{label}`"));
        }
    }
}

/// シェル指定（任意）を検証・解決して実行可能なパスを返す
pub fn resolve_valid_shell_from(configured: Option<&str>) -> String {
    if let Some(spec) = configured.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = find_executable_shell(spec) {
            return found;
        }
        log_config_warning(&format!(
            "TenT: configured shell `{spec}` not found or not executable, falling back to default shell"
        ));
    }
    if let Ok(env_shell) = std::env::var("SHELL")
        && let Some(found) = find_executable_shell(env_shell.trim())
    {
        return found;
    }
    "/bin/zsh".to_string()
}

fn expand_tilde(path: &str) -> String {
    if path == "~" {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).to_string_lossy().into_owned();
        }
    } else if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home)
            .join(rest)
            .to_string_lossy()
            .into_owned();
    }
    path.to_string()
}

fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_executable_shell(spec: &str) -> Option<String> {
    if spec.is_empty() {
        return None;
    }
    let expanded = expand_tilde(spec);
    if expanded.contains('/') {
        // 相対パスはデーモンのカレントディレクトリに依存するため絶対パスのみ許可
        let p = Path::new(&expanded);
        return (p.is_absolute() && is_executable_file(p)).then_some(expanded);
    }
    if expanded.chars().any(char::is_whitespace) {
        return None;
    }
    // Finder 起動時の GUI / デーモンは Homebrew の PATH を持たないことがあるため標準パスも補完する
    let extra_dirs = ["/opt/homebrew/bin", "/usr/local/bin", "/bin", "/usr/bin"];
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(&expanded);
            if is_executable_file(&candidate) {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    for dir in extra_dirs {
        let candidate = Path::new(dir).join(&expanded);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

pub fn clamp_font_size(pt: f32) -> f32 {
    if pt.is_finite() {
        (pt.clamp(MIN_FONT_SIZE_PT, MAX_FONT_SIZE_PT) * 2.0).round() / 2.0
    } else {
        DEFAULT_FONT_SIZE_PT
    }
}

pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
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
        let toml = r##"
            # comment
            [font]
            family = "JetBrains Mono"
            size = 15.2 # rounded to 15.0

            [colors]
            theme = "nord"
            cursor = "#ff5500"

            [terminal]
            shell = "/bin/bash"
            scrollback_bytes = 250_000
        "##;
        let cfg = AppConfig::parse(toml);
        assert_eq!(cfg.font_family, "JetBrains Mono");
        assert!((cfg.font_size - 15.0).abs() < 0.01);
        assert_eq!(cfg.theme.bg, [0x2e, 0x34, 0x40]);
        assert_eq!(cfg.theme.fg, [0xd8, 0xde, 0xe9]);
        assert_eq!(cfg.theme.cursor, [0xff, 0x55, 0x00]);
        assert_eq!(cfg.shell.as_deref(), Some("/bin/bash"));
        assert_eq!(cfg.scrollback_bytes, 250_000);
    }

    #[test]
    fn test_parse_flat_keys_and_clamping() {
        let toml = r#"
            font_family = 'SF Mono'
            font_size = 99
            theme = "light"
            background = "112233"
            scrollback_bytes = 500
        "#;
        let cfg = AppConfig::parse(toml);
        assert_eq!(cfg.font_family, "SF Mono");
        assert_eq!(cfg.font_size, MAX_FONT_SIZE_PT);
        assert_eq!(cfg.theme.bg, [0x11, 0x22, 0x33]);
        assert_eq!(cfg.theme.fg, [0x24, 0x29, 0x2f]);
        assert_eq!(cfg.scrollback_bytes, MIN_SCROLLBACK_BYTES);
    }

    #[test]
    fn test_parse_rejects_malformed_values_without_panic() {
        assert_eq!(parse_hex_rgb("#ああ"), None);
        assert_eq!(parse_hex_rgb("#+1+2+3"), None);
        assert_eq!(parse_hex_rgb("#12345g"), None);

        // 構文エラーのある TOML はパニックせず既定値へフォールバックすること
        let bad_syntax = "[font]\nsize = 1_.5\n";
        assert_eq!(AppConfig::parse(bad_syntax), AppConfig::default());

        // 構文は正しいが値やキーが不正・廃止別名のものは既定値を維持すること
        let bad_values = "\u{FEFF}[colors]\n\
            foreground = \"#ああ\"\n\
            theme = \"no-such-theme\"\n\
            [terminal]\n\
            scrollback = 300000\n\
            scrollback_bytes = -1\n";
        assert_eq!(AppConfig::parse(bad_values), AppConfig::default());
    }

    #[test]
    fn test_parse_toml_spec_features() {
        // 16 進・`+` 符号・文字列エスケープ・複数行配列・インラインテーブルが TOML 仕様通りに処理されること
        let toml = r#"
            [font]
            family = "Caf\u00e9\bMono"
            size = 14.5

            [extra]
            arr = [
                { a = 1 },
                [1, 2],
            ]

            [terminal]
            scrollback_bytes = 0x100000
        "#;
        let cfg = AppConfig::parse(toml);
        assert_eq!(cfg.font_family, "Café\u{0008}Mono");
        assert!((cfg.font_size - 14.5).abs() < 0.01);
        assert_eq!(cfg.scrollback_bytes, 0x10_0000);

        let cfg2 = AppConfig::parse("[terminal]\nscrollback_bytes = +200000\n");
        assert_eq!(cfg2.scrollback_bytes, 200_000);
    }

    #[test]
    fn test_load_from_candidates_priority_and_fallback() {
        let base = std::env::temp_dir().join(format!(
            "tent_config_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = AppConfig::candidate_paths_for_home(&base);
        assert_eq!(paths.len(), 2);

        assert_eq!(
            config_log_path_for_home(None),
            PathBuf::from("/tmp/tent-config.log")
        );

        assert_eq!(
            AppConfig::load_from_candidates(&paths),
            AppConfig::default()
        );

        fs::create_dir_all(paths[1].parent().unwrap()).unwrap();
        fs::write(&paths[1], "[font]\nsize = 16.0\n").unwrap();
        let cfg_second = AppConfig::load_from_candidates(&paths);
        assert!((cfg_second.font_size - 16.0).abs() < 0.01);

        fs::create_dir_all(paths[0].parent().unwrap()).unwrap();
        fs::write(&paths[0], "[font]\nsize = 18.0\n").unwrap();
        let cfg_first = AppConfig::load_from_candidates(&paths);
        assert!((cfg_first.font_size - 18.0).abs() < 0.01);

        fs::remove_file(&paths[0]).unwrap();
        fs::create_dir(&paths[0]).unwrap();
        let cfg_fallback = AppConfig::load_from_candidates(&paths);
        assert!((cfg_fallback.font_size - 16.0).abs() < 0.01);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_resolve_valid_shell_path_lookup_and_validation() {
        let resolved_sh = resolve_valid_shell_from(Some("sh"));
        assert!(resolved_sh.ends_with("/sh"));
        assert!(is_executable_file(Path::new(&resolved_sh)));

        let fallback_arg = resolve_valid_shell_from(Some("/bin/zsh -l"));
        assert!(!fallback_arg.contains(' '));
        assert!(is_executable_file(Path::new(&fallback_arg)));

        let fallback_rel = resolve_valid_shell_from(Some("bin/zsh"));
        assert!(Path::new(&fallback_rel).is_absolute());

        let fallback_missing = resolve_valid_shell_from(Some("/no/such/shell/xyz"));
        assert_ne!(fallback_missing, "/no/such/shell/xyz");
        assert!(is_executable_file(Path::new(&fallback_missing)));
    }

    #[test]
    fn test_build_config_warning_dialog() {
        let log_path = Path::new("/Users/tester/Library/Logs/TenT/config.log");

        // 警告なしなら None
        assert_eq!(
            build_config_warning_dialog(&ConfigWarningSummary::default(), log_path),
            None
        );

        // 構文エラー時は全体が既定値になったこととログパスを含む
        let parse_err = ConfigWarningSummary {
            has_parse_error: true,
            warnings: vec!["TenT config.toml: parse error: ...".to_string()],
        };
        let (title, body) = build_config_warning_dialog(&parse_err, log_path).unwrap();
        assert!(title.contains("読み込めませんでした"));
        assert!(body.contains("すべての設定を既定値"));
        assert!(body.contains("/Users/tester/Library/Logs/TenT/config.log"));

        // 個別警告（4 件）時は件数・先頭 3 件プレビュー・省略表記・ログパスを含む
        let warn_summary = ConfigWarningSummary {
            has_parse_error: false,
            warnings: vec![
                "warn 1".to_string(),
                "warn 2".to_string(),
                "warn 3".to_string(),
                "warn 4".to_string(),
            ],
        };
        let (w_title, w_body) = build_config_warning_dialog(&warn_summary, log_path).unwrap();
        assert!(w_title.contains("警告"));
        assert!(w_body.contains("4 件"));
        assert!(w_body.contains("• warn 1"));
        assert!(w_body.contains("• warn 3"));
        assert!(!w_body.contains("• warn 4"));
        assert!(w_body.contains("…他 1 件"));
        assert!(w_body.contains("/Users/tester/Library/Logs/TenT/config.log"));
    }
}
