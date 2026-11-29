use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use wry::WebViewBuilder;

/// 同時ダウンロード開始時のパス衝突防止と、macOS で完了ハンドラの `filepath` が `None` になる制約を補うための追跡状態
#[derive(Default)]
struct DownloadTracker {
    reserved: HashSet<PathBuf>,
    /// 同一 URL の同時ダウンロードにも対応するため URL ごとに FIFO で保存先パスを保持する
    in_flight_by_url: HashMap<String, VecDeque<PathBuf>>,
}

static DOWNLOAD_TRACKER: OnceLock<Mutex<DownloadTracker>> = OnceLock::new();

fn tracker() -> &'static Mutex<DownloadTracker> {
    DOWNLOAD_TRACKER.get_or_init(|| Mutex::new(DownloadTracker::default()))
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

/// 既存ファイル・シンボリックリンクおよび進行中ダウンロードと衝突しない一意な保存パスを予約し、URL と紐づけて記録する
pub fn reserve_download_for_url(dir: &Path, filename: &str, url: &str) -> PathBuf {
    let mut guard = tracker().lock().unwrap_or_else(|e| e.into_inner());
    let dest = {
        let first = dir.join(filename);
        if !path_is_taken(&first, &guard.reserved) {
            first
        } else {
            let (stem, ext) = split_stem_and_ext(filename);
            let mut chosen = None;
            for n in 1..=9999u32 {
                let candidate = dir.join(format!("{stem} ({n}){ext}"));
                if !path_is_taken(&candidate, &guard.reserved) {
                    chosen = Some(candidate);
                    break;
                }
            }
            chosen.unwrap_or_else(|| {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                dir.join(format!("{stem} ({ts}){ext}"))
            })
        }
    };
    guard.reserved.insert(dest.clone());
    guard
        .in_flight_by_url
        .entry(url.to_string())
        .or_default()
        .push_back(dest.clone());
    dest
}

/// ダウンロード完了（成功・失敗問わず）時に予約を解放し、実際の保存先パスを返す。
/// macOS の `wry` は完了ハンドラへ `filepath = None` を渡すため、開始時に URL へ紐づけた予約パスで補完する。
pub fn complete_download_for_url(url: &str, filepath: Option<PathBuf>) -> Option<PathBuf> {
    let mut guard = tracker().lock().unwrap_or_else(|e| e.into_inner());
    let popped = if let Some(queue) = guard.in_flight_by_url.get_mut(url) {
        let path = queue.pop_front();
        if queue.is_empty() {
            guard.in_flight_by_url.remove(url);
        }
        path
    } else {
        None
    };
    if let Some(ref p) = popped {
        guard.reserved.remove(p);
    }
    if let Some(ref p) = filepath {
        guard.reserved.remove(p);
    }
    filepath.or(popped)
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
            *suggested_path = reserve_download_for_url(&dir, &filename, &url);
            true
        })
        .with_download_completed_handler(|url, filepath, success| {
            let resolved_path = complete_download_for_url(&url, filepath);
            let (title, body) =
                build_download_notification(resolved_path.as_deref(), &url, success);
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
        // パストラバーサル（Unix / Windows 双方）・制御文字・`.`/`..` が安全に整形されること
        assert_eq!(
            sanitize_download_filename(Path::new("../../etc/passwd"), "https://example.com/a"),
            "passwd"
        );
        assert_eq!(clean_filename("..\\..\\evil.txt"), "evil.txt");
        assert_eq!(clean_filename("a\nb\0c.txt"), "abc.txt");
        assert_eq!(clean_filename("."), "");
        assert_eq!(clean_filename(".."), "");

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
    fn test_reserve_and_complete_with_none_filepath_on_macos() {
        let base = std::env::temp_dir().join(format!(
            "tent_dl_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&base).unwrap();
        let url = format!("https://example.com/download?test={}", base.display());

        // 1回目: 予約 → macOS 同様に filepath=None で完了 → 実保存先が復元され予約が解放されること
        let p1 = reserve_download_for_url(&base, "report.pdf", &url);
        assert_eq!(p1, base.join("report.pdf"));
        let completed1 = complete_download_for_url(&url, None);
        assert_eq!(completed1, Some(p1.clone()));
        let (title, body) = build_download_notification(completed1.as_deref(), &url, true);
        assert_eq!(title, "ダウンロード完了");
        assert!(body.contains("report.pdf"));
        assert!(body.contains(&base.display().to_string()));

        // ファイルを保存せず（または削除後）にもう一度落とすと、予約解放済みのため同じ名前に戻ること
        let p_again = reserve_download_for_url(&base, "report.pdf", &url);
        assert_eq!(p_again, base.join("report.pdf"));
        // 同時にもう1件同じ URL を開始すると連番になること
        let p_concurrent = reserve_download_for_url(&base, "report.pdf", &url);
        assert_eq!(p_concurrent, base.join("report (1).pdf"));
        // FIFO 順で完了・解放されること
        assert_eq!(complete_download_for_url(&url, None), Some(p_again));
        assert_eq!(complete_download_for_url(&url, None), Some(p_concurrent));

        // 複合拡張子（.tar.gz）やドットファイル（.env）も自然に連番が付くこと
        fs::write(base.join("archive.tar.gz"), b"b").unwrap();
        let p_tar = reserve_download_for_url(&base, "archive.tar.gz", &url);
        assert_eq!(p_tar, base.join("archive (1).tar.gz"));
        assert_eq!(complete_download_for_url(&url, None), Some(p_tar));

        fs::write(base.join(".env"), b"c").unwrap();
        let p_env = reserve_download_for_url(&base, ".env", &url);
        assert_eq!(p_env, base.join(".env (1)"));
        assert_eq!(complete_download_for_url(&url, None), Some(p_env));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_build_download_notification_failure() {
        let (err_title, err_body) =
            build_download_notification(None, "https://example.com/files/broken.zip?x=1", false);
        assert_eq!(err_title, "ダウンロード失敗");
        assert!(err_body.contains("broken.zip"));
    }
}
