use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

pub const DEFAULT_FONT_FAMILY: &str = "Menlo";
pub const DEFAULT_FONT_SIZE_PT: f32 = 13.5;
pub const MIN_FONT_SIZE_PT: f32 = 8.0;
pub const MAX_FONT_SIZE_PT: f32 = 36.0;
pub const FONT_SIZE_STEP_PT: f32 = 1.0;
/// 既定のスクロールバック上限（バイト数: 1 MiB）
pub const DEFAULT_SCROLLBACK_BYTES: usize = 1_000_000;
const MIN_SCROLLBACK_BYTES: usize = 1_000;
const MAX_SCROLLBACK_BYTES: usize = 10_000_000;
#[cfg(not(test))]
const MAX_CONFIG_LOG_BYTES: u64 = 64 * 1024;

#[cfg(not(test))]
static SILENCE_CONFIG_LOG_FILE: AtomicBool = AtomicBool::new(false);
#[cfg(not(test))]
static CONFIG_LOG_ROTATED: AtomicBool = AtomicBool::new(false);

/// デーモンプロセスなど、GUI と重複して `config.log` へ書き出す必要がない場合にファイル出力を抑止する
pub fn silence_config_log_file() {
    #[cfg(not(test))]
    SILENCE_CONFIG_LOG_FILE.store(true, Ordering::Relaxed);
}

/// 設定・起動時の警告を標準エラーおよびログファイル（`~/Library/Logs/TenT/config.log`）へ記録する
pub fn log_config_warning(msg: &str) {
    eprintln!("{msg}");
    #[cfg(not(test))]
    {
        if SILENCE_CONFIG_LOG_FILE.load(Ordering::Relaxed) {
            return;
        }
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

#[cfg(not(test))]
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

    /// TOML サブセット（`[section]`、`key = value`、`# コメント`）をパースして `AppConfig` を生成する。
    /// 不正な行・値は警告ログへ記録して既定値を維持する。
    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = String::new();
        let mut fg_override: Option<[u8; 3]> = None;
        let mut bg_override: Option<[u8; 3]> = None;
        let mut cursor_override: Option<[u8; 3]> = None;
        let mut array_depth: usize = 0;

        // UTF-8 BOM が先頭にあっても 1 行目の [section] を正しく認識する
        let content = content.strip_prefix('\u{FEFF}').unwrap_or(content);

        for (idx, raw_line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let line = strip_toml_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }
            // 複数行配列リテラル継続中は `[1, 2]` 等をセクション見出しと誤認しない。
            // ただし閉じ忘れで次のセクション見出しや `key = value` に到達した場合は警告して復帰する。
            if array_depth > 0 {
                let looks_like_section = line.starts_with('[')
                    && line.ends_with(']')
                    && is_valid_toml_section_name(line[1..line.len() - 1].trim());
                let looks_like_kv = split_unquoted_eq(line).is_some();
                if looks_like_section || looks_like_kv {
                    log_config_warning(&format!(
                        "TenT config.toml:{line_no}: unclosed array before `{line}`"
                    ));
                    array_depth = 0;
                } else {
                    array_depth = update_bracket_depth(line, array_depth);
                    continue;
                }
            }
            if line.starts_with('[') && line.ends_with(']') {
                let inner = line[1..line.len() - 1].trim();
                if is_valid_toml_section_name(inner) {
                    section = inner.to_string();
                } else {
                    log_config_warning(&format!(
                        "TenT config.toml:{line_no}: ignored invalid section `{line}`"
                    ));
                }
                continue;
            }
            let Some((raw_key, raw_val)) = line.split_once('=') else {
                log_config_warning(&format!("TenT config.toml:{line_no}: ignored invalid line"));
                continue;
            };
            let key = raw_key.trim();
            let val = raw_val.trim();
            if val.starts_with('[') {
                array_depth = update_bracket_depth(val, 0);
            }

            match (section.as_str(), key) {
                ("", "font_family") | ("font", "family") | ("font", "font_family") => {
                    match parse_toml_string(val) {
                        Some(s) if !s.is_empty() => cfg.font_family = s,
                        _ => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: invalid font family `{val}`"
                        )),
                    }
                }
                ("", "font_size") | ("font", "size") | ("font", "font_size") => {
                    match parse_toml_f32(val) {
                        Some(n) => cfg.font_size = clamp_font_size(n),
                        None => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: invalid font size `{val}`"
                        )),
                    }
                }
                ("", "theme") | ("colors", "theme") | ("theme", "name") => {
                    match parse_toml_string(val).and_then(|s| ThemeColors::from_preset(&s)) {
                        Some(preset) => cfg.theme = preset,
                        None => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: unknown theme `{val}`"
                        )),
                    }
                }
                ("", "foreground") | ("colors", "foreground") | ("colors", "fg") => {
                    match parse_toml_string(val).and_then(|s| parse_hex_rgb(&s)) {
                        Some(rgb) => fg_override = Some(rgb),
                        None => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: invalid color `{val}`"
                        )),
                    }
                }
                ("", "background") | ("colors", "background") | ("colors", "bg") => {
                    match parse_toml_string(val).and_then(|s| parse_hex_rgb(&s)) {
                        Some(rgb) => bg_override = Some(rgb),
                        None => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: invalid color `{val}`"
                        )),
                    }
                }
                ("", "cursor") | ("colors", "cursor") | ("colors", "cursor_color") => {
                    match parse_toml_string(val).and_then(|s| parse_hex_rgb(&s)) {
                        Some(rgb) => cursor_override = Some(rgb),
                        None => log_config_warning(&format!(
                            "TenT config.toml:{line_no}: invalid color `{val}`"
                        )),
                    }
                }
                ("", "shell") | ("terminal", "shell") => match parse_toml_string(val) {
                    Some(s) if !s.is_empty() => cfg.shell = Some(s),
                    _ => log_config_warning(&format!(
                        "TenT config.toml:{line_no}: invalid shell `{val}`"
                    )),
                },
                ("", "scrollback_bytes") | ("terminal", "scrollback_bytes") => {
                    match parse_toml_usize(val) {
                        Some(n) => {
                            cfg.scrollback_bytes =
                                n.clamp(MIN_SCROLLBACK_BYTES, MAX_SCROLLBACK_BYTES);
                        }
                        None => {
                            log_config_warning(&format!(
                                "TenT config.toml:{line_no}: invalid scrollback_bytes `{val}`"
                            ));
                        }
                    }
                }
                ("", "scrollback")
                | ("terminal", "scrollback")
                | ("terminal", "max_scrollback") => {
                    log_config_warning(&format!(
                        "TenT config.toml:{line_no}: `{key}` is not supported; use `scrollback_bytes` (in bytes)"
                    ));
                }
                _ => {
                    log_config_warning(&format!("TenT config.toml:{line_no}: unknown key `{key}`"));
                }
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

    /// 設定されたシェルを検証・解決して実行可能なパスを返す。
    /// 絶対パス・`~` 展開・`PATH`（および Homebrew 等の標準パス）検索に対応し、
    /// 実行不可や引数付き文字列は拒否して `$SHELL` → `/bin/zsh` へフォールバックする。
    pub fn resolve_valid_shell(&self) -> String {
        resolve_valid_shell_from(self.shell.as_deref())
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

fn is_valid_toml_section_name(name: &str) -> bool {
    !name.is_empty()
        && name.split('.').all(|part| {
            let part = part.trim();
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

fn split_unquoted_eq(line: &str) -> Option<(&str, &str)> {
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
                '=' => return Some((&line[..idx], &line[idx + 1..])),
                _ => {}
            }
        }
    }
    None
}

fn update_bracket_depth(line: &str, mut depth: usize) -> usize {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for ch in line.chars() {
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
                '[' => depth = depth.saturating_add(1),
                ']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    depth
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

/// TOML の基本文字列（`"..."`）またはリテラル文字列（`'...'`）を厳格にパースする
fn parse_toml_string(val: &str) -> Option<String> {
    let val = val.trim();
    // 三重引用符は未対応として拒否する
    if val.starts_with("\"\"\"") || val.starts_with("'''") {
        return None;
    }
    if let Some(rest) = val.strip_prefix('"') {
        let mut out = String::with_capacity(rest.len());
        let mut chars = rest.chars();
        let mut closed = false;
        while let Some(c) = chars.next() {
            match c {
                '"' => {
                    closed = true;
                    break;
                }
                '\\' => match chars.next()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            hex.push(chars.next()?);
                        }
                        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        let cp = u32::from_str_radix(&hex, 16).ok()?;
                        out.push(char::from_u32(cp)?);
                    }
                    'U' => {
                        let mut hex = String::with_capacity(8);
                        for _ in 0..8 {
                            hex.push(chars.next()?);
                        }
                        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return None;
                        }
                        let cp = u32::from_str_radix(&hex, 16).ok()?;
                        out.push(char::from_u32(cp)?);
                    }
                    _ => return None,
                },
                other => out.push(other),
            }
        }
        // 閉じ引用符の後ろに余計なトークンがある場合は不正
        if closed && chars.as_str().trim().is_empty() {
            Some(out)
        } else {
            None
        }
    } else if let Some(rest) = val.strip_prefix('\'') {
        let end = rest.find('\'')?;
        if rest[end + 1..].trim().is_empty() {
            Some(rest[..end].to_string())
        } else {
            None
        }
    } else {
        None
    }
}

fn validate_underscores(s: &str, is_digit: fn(u8) -> bool) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'_' {
            if i == 0 || i + 1 == bytes.len() {
                return false;
            }
            if !is_digit(bytes[i - 1]) || !is_digit(bytes[i + 1]) {
                return false;
            }
        }
    }
    true
}

/// TOML の整数リテラル（10 進・`+` 符号・`0x`/`0o`/`0b`・アンダースコア区切り対応、先頭 0 拒否）
fn parse_toml_usize(val: &str) -> Option<usize> {
    let val = val.trim();
    if val.is_empty() {
        return None;
    }
    let (radix, body, is_digit): (u32, &str, fn(u8) -> bool) =
        if let Some(hex) = val.strip_prefix("0x") {
            (16, hex, |b| b.is_ascii_hexdigit())
        } else if let Some(oct) = val.strip_prefix("0o") {
            (8, oct, |b| (b'0'..=b'7').contains(&b))
        } else if let Some(bin) = val.strip_prefix("0b") {
            (2, bin, |b| b == b'0' || b == b'1')
        } else {
            let dec = val.strip_prefix('+').unwrap_or(val);
            // TOML 仕様では 10 進整数の先頭 0（例: 0123）は不正
            if dec.len() > 1 && dec.starts_with('0') {
                return None;
            }
            (10, dec, |b| b.is_ascii_digit())
        };

    if !validate_underscores(body, is_digit) {
        return None;
    }
    if !body.bytes().all(|b| is_digit(b) || b == b'_') {
        return None;
    }
    let digits: String = body.chars().filter(|&c| c != '_').collect();
    usize::from_str_radix(&digits, radix).ok()
}

/// TOML の数値リテラル（`f32`、TOML 文法に従い `.5e2` / `14.` / `01.5` / 不正 `_` を拒否）
fn parse_toml_f32(val: &str) -> Option<f32> {
    let val = val.trim();
    if !validate_underscores(val, |b| b.is_ascii_digit()) {
        return None;
    }
    let body = val
        .strip_prefix('+')
        .or_else(|| val.strip_prefix('-'))
        .unwrap_or(val);
    if body.is_empty() {
        return None;
    }

    // 指数部を分離
    let (mantissa, exp_opt) = match body.find(['e', 'E']) {
        Some(idx) => (&body[..idx], Some(&body[idx + 1..])),
        None => (body, None),
    };

    // 仮数部（整数部と任意の小数部）を検証
    let (int_part, frac_opt) = match mantissa.find('.') {
        Some(idx) => (&mantissa[..idx], Some(&mantissa[idx + 1..])),
        None => (mantissa, None),
    };
    if int_part.is_empty()
        || !int_part.bytes().all(|b| b.is_ascii_digit() || b == b'_')
        || (int_part.len() > 1 && int_part.starts_with('0'))
    {
        return None;
    }
    if let Some(frac) = frac_opt
        && (frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit() || b == b'_'))
    {
        return None;
    }
    if let Some(exp) = exp_opt {
        let exp_digits = exp
            .strip_prefix('+')
            .or_else(|| exp.strip_prefix('-'))
            .unwrap_or(exp);
        if exp_digits.is_empty() || !exp_digits.bytes().all(|b| b.is_ascii_digit() || b == b'_') {
            return None;
        }
    }

    let cleaned: String = val.chars().filter(|&c| c != '_').collect();
    let n = cleaned.parse::<f32>().ok()?;
    if n.is_finite() { Some(n) } else { None }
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
        // マルチバイト文字の HEX 色や `+` 付き HEX でパニックせず拒否されること
        assert_eq!(parse_hex_rgb("#ああ"), None);
        assert_eq!(parse_hex_rgb("#+1+2+3"), None);
        assert_eq!(parse_hex_rgb("#12345g"), None);

        // 不正な TOML 値（未クォート・三重引用符・閉じ忘れ・後続トークン・不正 `_`・先頭0・不完全小数・不正エスケープ・廃止別名）
        assert_eq!(parse_toml_f32(".5e2"), None);
        assert_eq!(parse_toml_f32("14."), None);
        assert_eq!(parse_toml_f32("01.5"), None);
        assert_eq!(parse_toml_usize("0123456"), None);
        assert_eq!(parse_toml_string("\"\\u+0e9\""), None);

        let toml = "\u{FEFF}[font]\n\
            family = Menlo\n\
            size = 1_.5\n\
            [colors]\n\
            foreground = \"#ああ\"\n\
            background = \"#112233\" extra\n\
            cursor = \"\"\"#ffffff\"\"\"\n\
            [terminal]\n\
            scrollback = 300000\n\
            scrollback_bytes = 100__000\n";
        let cfg = AppConfig::parse(toml);
        assert_eq!(cfg, AppConfig::default());
    }

    #[test]
    fn test_parse_toml_spec_features_and_unclosed_array_recovery() {
        // 16 進・`+` 符号・文字列エスケープ・複数行配列が正しく扱われること
        let toml = r#"
            [font]
            family = "Caf\u00e9\bMono"
            size = 14.5

            [extra]
            arr = [
                [1, 2],
                [3, 4],
            ]

            [terminal]
            scrollback_bytes = 0x100000
        "#;
        let cfg = AppConfig::parse(toml);
        assert_eq!(cfg.font_family, "Café\u{0008}Mono");
        assert!((cfg.font_size - 14.5).abs() < 0.01);
        assert_eq!(cfg.scrollback_bytes, 0x10_0000);

        // `+` 符号付き 10 進数も受理されること
        let cfg2 = AppConfig::parse("[terminal]\nscrollback_bytes = +200000\n");
        assert_eq!(cfg2.scrollback_bytes, 200_000);

        // 閉じ忘れた複数行配列の後でも、次のキーやセクションへ復帰して解析できること
        let unclosed = r#"
            [font]
            x = [
                "A",
            size = 20.0
            [colors]
            theme = "nord"
        "#;
        let cfg3 = AppConfig::parse(unclosed);
        assert!((cfg3.font_size - 20.0).abs() < 0.01);
        assert_eq!(cfg3.theme.bg, [0x2e, 0x34, 0x40]);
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

        // HOME がないときの config.log パスが /tmp/tent-config.log になること
        assert_eq!(
            config_log_path_for_home(None),
            PathBuf::from("/tmp/tent-config.log")
        );

        // どちらも存在しない場合は既定値
        assert_eq!(
            AppConfig::load_from_candidates(&paths),
            AppConfig::default()
        );

        // 2 番目（~/.config/tent/config.toml）だけ存在する場合はそれが読まれる
        fs::create_dir_all(paths[1].parent().unwrap()).unwrap();
        fs::write(&paths[1], "[font]\nsize = 16.0\n").unwrap();
        let cfg_second = AppConfig::load_from_candidates(&paths);
        assert!((cfg_second.font_size - 16.0).abs() < 0.01);

        // 1 番目（Library/Application Support/TenT/config.toml）が存在する場合は 1 番目が優先
        fs::create_dir_all(paths[0].parent().unwrap()).unwrap();
        fs::write(&paths[0], "[font]\nsize = 18.0\n").unwrap();
        let cfg_first = AppConfig::load_from_candidates(&paths);
        assert!((cfg_first.font_size - 18.0).abs() < 0.01);

        // 1 番目がディレクトリで読めない場合は 2 番目へフォールバック
        fs::remove_file(&paths[0]).unwrap();
        fs::create_dir(&paths[0]).unwrap();
        let cfg_fallback = AppConfig::load_from_candidates(&paths);
        assert!((cfg_fallback.font_size - 16.0).abs() < 0.01);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_resolve_valid_shell_path_lookup_and_validation() {
        // PATH 上のコマンド名（sh）を解決できること
        let resolved_sh = resolve_valid_shell_from(Some("sh"));
        assert!(resolved_sh.ends_with("/sh"));
        assert!(is_executable_file(Path::new(&resolved_sh)));

        // 引数付きや存在しないパス・相対パスはフォールバックされること
        let fallback_arg = resolve_valid_shell_from(Some("/bin/zsh -l"));
        assert!(!fallback_arg.contains(' '));
        assert!(is_executable_file(Path::new(&fallback_arg)));

        let fallback_rel = resolve_valid_shell_from(Some("bin/zsh"));
        assert!(Path::new(&fallback_rel).is_absolute());

        let fallback_missing = resolve_valid_shell_from(Some("/no/such/shell/xyz"));
        assert_ne!(fallback_missing, "/no/such/shell/xyz");
        assert!(is_executable_file(Path::new(&fallback_missing)));
    }
}
