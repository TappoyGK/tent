use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use wry::WebViewBuilder;

/// 同時ダウンロード開始時に、ファイル作成前の同一パス衝突を防ぐための予約済みパス集合
static RESERVED_PATHS: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

fn reserved_paths() -> &'static Mutex<HashSet<PathBuf>> {
    RESERVED_PATHS.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn downloads_dir_for_home(home: Option<&Path>) -> PathBuf {
    match home {
        Some(h) => h.join("Downloads"),
        None => std::env::temp_dir(),
    }
}

pub fn default_downloads_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    downloads_dir_for_home(home.as_deref())
}

/// `suggested_path` または `url` から安全なファイル名（パス区切り・制御文字・`.`/`..` を除外）を取り出す
pub fn sanitize_download_filename(suggested: &Path, url: &str) -> String {
    let from_suggested = suggested
        .file_name()
        .and_then(|s| s.to_str())
        .map(clean_filename)
        .filter(|s| !s.is_empty());
    if let Some(name) = from_suggested {
        return name;
    }

    let without_query = url.split(['?', '#']).next().unwrap_or("");
    let after_scheme = without_query
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(without_query);
    if let Some((_, path_part)) = after_scheme.split_once('/') {
        let trimmed = path_part.trim_end_matches('/');
        if let Some(last_seg) = trimmed.rsplit('/').next() {
            let cleaned = clean_filename(last_seg);
            if !cleaned.is_empty() {
                return cleaned;
            }
        }
    }

    "download".to_string()
}

fn clean_filename(raw: &str) -> String {
    // Windows / Unix 両方のパス区切りと制御文字を除去し、ディレクトリトラバーサルを防ぐ
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '/' && *c != '\\')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed.trim_matches('.').is_empty() {
        String::new()
    } else {
        trimmed.to_string()
    }
}

/// 拡張子（`.tar.gz` 等の複合アーカイブ拡張子含む）とベース名を分離する
fn split_stem_and_ext(filename: &str) -> (&str, &str) {
    const COMPOUND_EXTS: &[&str] = &[".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tar.lz4"];
    let lower = filename.to_ascii_lowercase();
    for ext in COMPOUND_EXTS {
        if lower.ends_with(ext) && filename.len() > ext.len() {
            let split = filename.len() - ext.len();
            return (&filename[..split], &filename[split..]);
        }
    }
    match filename.rfind('.') {
        Some(dot) if dot > 0 => (&filename[..dot], &filename[dot..]),
        _ => (filename, ""),
    }
}

fn path_is_taken(path: &Path, reserved: &HashSet<PathBuf>) -> bool {
    reserved.contains(path) || fs::symlink_metadata(path).is_ok()
}

/// 既存ファイル・シンボリックリンクおよび進行中ダウンロードと衝突しない一意な保存パスを予約して返す
pub fn reserve_unique_download_path(dir: &Path, filename: &str) -> PathBuf {
    let mut guard = reserved_paths().lock().unwrap_or_else(|e| e.into_inner());
    let first = dir.join(filename);
    if !path_is_taken(&first, &guard) {
        guard.insert(first.clone());
        return first;
    }

    let (stem, ext) = split_stem_and_ext(filename);
    for n in 1..=9999u32 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !path_is_taken(&candidate, &guard) {
            guard.insert(candidate.clone());
            return candidate;
        }
    }

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let fallback = dir.join(format!("{stem} ({ts}){ext}"));
    guard.insert(fallback.clone());
    fallback
}

pub fn release_reserved_path(path: &Path) {
    if let Ok(mut guard) = reserved_paths().lock() {
        guard.remove(path);
    }
}

/// ダウンロード完了・失敗時の通知 `(タイトル, 本文)` を組み立てる
pub fn build_download_notification(
    filepath: Option<&Path>,
    url: &str,
    success: bool,
) -> (String, String) {
    let display_name = filepath
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| sanitize_download_filename(Path::new(""), url));

    if success {
        let title = "ダウンロード完了".to_string();
        let body = match filepath.and_then(|p| p.parent()) {
            Some(parent) => format!("{display_name} を {} に保存しました", parent.display()),
            None => format!("{display_name} を保存しました"),
        };
        (title, body)
    } else {
        (
            "ダウンロード失敗".to_string(),
            format!("{display_name} のダウンロードに失敗しました"),
        )
    }
}

/// `WebViewBuilder` に `~/Downloads` への安全な保存と完了通知ハンドラを設定する
pub fn configure_download_handlers<'a>(builder: WebViewBuilder<'a>) -> WebViewBuilder<'a> {
    builder
        .with_download_started_handler(|url, suggested_path| {
            let dir = default_downloads_dir();
            if fs::create_dir_all(&dir).is_err() {
                let (title, body) = build_download_notification(None, &url, false);
                crate::macos::send_notification(title, body);
                return false;
            }
            let filename = sanitize_download_filename(suggested_path, &url);
            *suggested_path = reserve_unique_download_path(&dir, &filename);
            true
        })
        .with_download_completed_handler(|url, filepath, success| {
            if let Some(ref path) = filepath {
                release_reserved_path(path);
            }
            let (title, body) = build_download_notification(filepath.as_deref(), &url, success);
            crate::macos::send_notification(title, body);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_download_filename() {
        assert_eq!(
            sanitize_download_filename(Path::new("/tmp/report.pdf"), "https://example.com/a"),
            "report.pdf"
        );
        // パストラバーサルを含んでもファイル名部分のみ取り出されること
        assert_eq!(
            sanitize_download_filename(Path::new("../../etc/passwd"), "https://example.com/a"),
            "passwd"
        );
        // suggested が空や不正な場合は URL 末尾セグメントへフォールバックすること
        assert_eq!(
            sanitize_download_filename(Path::new(".."), "https://example.com/files/doc.pdf?dl=1"),
            "doc.pdf"
        );
        // どちらも得られない場合は "download" へフォールバックすること
        assert_eq!(
            sanitize_download_filename(Path::new(""), "https://example.com/"),
            "download"
        );
    }

    #[test]
    fn test_reserve_unique_download_path_numbering_and_concurrency() {
        let base = std::env::temp_dir().join(format!(
            "tent_dl_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&base).unwrap();

        // 既存ファイルがあると連番が付与されること
        fs::write(base.join("report.pdf"), b"a").unwrap();
        let p1 = reserve_unique_download_path(&base, "report.pdf");
        assert_eq!(p1, base.join("report (1).pdf"));

        // 予約中に同じファイル名を再度要求しても衝突しないこと
        let p2 = reserve_unique_download_path(&base, "report.pdf");
        assert_eq!(p2, base.join("report (2).pdf"));
        release_reserved_path(&p1);
        release_reserved_path(&p2);

        // 複合拡張子（.tar.gz）やドットファイル（.env）も自然に連番が付くこと
        fs::write(base.join("archive.tar.gz"), b"b").unwrap();
        let p_tar = reserve_unique_download_path(&base, "archive.tar.gz");
        assert_eq!(p_tar, base.join("archive (1).tar.gz"));
        release_reserved_path(&p_tar);

        fs::write(base.join(".env"), b"c").unwrap();
        let p_env = reserve_unique_download_path(&base, ".env");
        assert_eq!(p_env, base.join(".env (1)"));
        release_reserved_path(&p_env);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_build_download_notification() {
        let (title, body) = build_download_notification(
            Some(Path::new("/Users/tester/Downloads/report (1).pdf")),
            "https://example.com/report.pdf",
            true,
        );
        assert_eq!(title, "ダウンロード完了");
        assert!(body.contains("report (1).pdf"));
        assert!(body.contains("/Users/tester/Downloads"));

        let (err_title, err_body) =
            build_download_notification(None, "https://example.com/files/broken.zip?x=1", false);
        assert_eq!(err_title, "ダウンロード失敗");
        assert!(err_body.contains("broken.zip"));
    }
}
