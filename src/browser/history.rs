use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_HISTORY_ENTRIES: usize = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visit_count: u32,
    pub last_visited: u64,
}

/// 内蔵ブラウザの訪問履歴（URL・タイトル・訪問回数・最終訪問時刻）を管理・永続化する
pub struct BrowserHistory {
    entries: Vec<HistoryEntry>,
    path: PathBuf,
}

impl BrowserHistory {
    #[cfg(not(test))]
    pub fn default_path() -> PathBuf {
        if let Some(home) = std::env::var_os("HOME") {
            PathBuf::from(home)
                .join(".config")
                .join("tent")
                .join("browser_history.tsv")
        } else {
            PathBuf::from("/tmp/tent-browser-history.tsv")
        }
    }

    pub fn load() -> Self {
        #[cfg(test)]
        {
            Self::load_from(PathBuf::from("/tmp/tent-test-browser-history-unused.tsv"))
        }
        #[cfg(not(test))]
        {
            Self::load_from(Self::default_path())
        }
    }

    pub fn load_from(path: PathBuf) -> Self {
        let mut entries = Vec::new();
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                if let Some(entry) = parse_history_line(line) {
                    entries.push(entry);
                }
            }
        }
        Self { entries, path }
    }

    /// URL 訪問を記録する（`http://` / `https://` のみ対象）。変更があれば `true` を返す。
    pub fn record_visit(&mut self, url: &str, title: &str) -> bool {
        let url = sanitize_tsv_field(url);
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return false;
        }
        let title = sanitize_tsv_field(title);
        let now = unix_now_secs();

        if let Some(existing) = self.entries.iter_mut().find(|e| e.url == url) {
            existing.visit_count = existing.visit_count.saturating_add(1);
            existing.last_visited = now;
            if !title.is_empty() {
                existing.title = title;
            }
        } else {
            self.entries.push(HistoryEntry {
                url,
                title,
                visit_count: 1,
                last_visited: now,
            });
            self.prune();
        }
        true
    }

    /// 既存エントリのタイトルを更新する（未登録なら新規記録）。変更があれば `true` を返す。
    pub fn update_title(&mut self, url: &str, title: &str) -> bool {
        let url = sanitize_tsv_field(url);
        let title = sanitize_tsv_field(title);
        if !(url.starts_with("http://") || url.starts_with("https://")) || title.is_empty() {
            return false;
        }
        if let Some(existing) = self.entries.iter_mut().find(|e| e.url == url) {
            if existing.title == title {
                return false;
            }
            existing.title = title;
            return true;
        }
        self.record_visit(&url, &title)
    }

    fn prune(&mut self) {
        if self.entries.len() <= MAX_HISTORY_ENTRIES {
            return;
        }
        self.entries
            .sort_by_key(|a| std::cmp::Reverse(a.last_visited));
        self.entries.truncate(MAX_HISTORY_ENTRIES);
    }

    /// 入力クエリに一致する URL 補完候補をスコア順で最大 `limit` 件返す
    pub fn search(&self, query: &str, limit: usize) -> Vec<HistoryEntry> {
        if limit == 0 {
            return Vec::new();
        }
        let q = query.trim().to_ascii_lowercase();
        let mut scored: Vec<(u8, u32, u64, &HistoryEntry)> = Vec::new();

        for entry in &self.entries {
            if q.is_empty() {
                scored.push((0, entry.visit_count, entry.last_visited, entry));
                continue;
            }
            let url_lower = entry.url.to_ascii_lowercase();
            let without_scheme = url_lower
                .strip_prefix("https://")
                .or_else(|| url_lower.strip_prefix("http://"))
                .unwrap_or(&url_lower);
            let without_www = without_scheme
                .strip_prefix("www.")
                .unwrap_or(without_scheme);
            let title_lower = entry.title.to_ascii_lowercase();

            let rank = if url_lower.starts_with(&q)
                || without_scheme.starts_with(&q)
                || without_www.starts_with(&q)
            {
                3
            } else if url_lower.contains(&q) {
                2
            } else if title_lower.contains(&q) {
                1
            } else {
                continue;
            };
            scored.push((rank, entry.visit_count, entry.last_visited, entry));
        }

        // rank 降順 → last_visited 降順 → visit_count 降順
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.2.cmp(&a.2)).then(b.1.cmp(&a.1)));
        scored
            .into_iter()
            .take(limit)
            .map(|(_, _, _, e)| e.clone())
            .collect()
    }

    pub fn save(&self) {
        self.save_to(&self.path);
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let mut out = String::new();
        for e in &self.entries {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                e.visit_count, e.last_visited, e.url, e.title
            ));
        }
        let tmp = path.with_extension("tsv.tmp");
        if fs::write(&tmp, out).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }
}

fn sanitize_tsv_field(raw: &str) -> String {
    raw.chars()
        .filter(|&c| c != '\t' && c != '\r' && c != '\n' && !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

fn parse_history_line(line: &str) -> Option<HistoryEntry> {
    let mut parts = line.splitn(4, '\t');
    let visit_count = parts.next()?.parse::<u32>().ok()?;
    let last_visited = parts.next()?.parse::<u64>().ok()?;
    let url = parts.next()?.trim().to_string();
    let title = parts.next().unwrap_or("").trim().to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    Some(HistoryEntry {
        url,
        title,
        visit_count,
        last_visited,
    })
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_history_record_search_and_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "tent_history_test_{}_{}.tsv",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));

        let mut h = BrowserHistory::load_from(path.clone());
        assert!(!h.record_visit("about:blank", "Blank"));
        assert!(h.record_visit("https://github.com/TappoyGK/tent", "TenT Repo\nLine2"));
        assert!(h.record_visit("https://docs.rs/wry", "wry - Rust"));
        assert!(h.record_visit("https://github.com/TappoyGK/tent", "TenT Repo Updated"));

        // 前方一致 > URL 部分一致 > タイトル部分一致の順位になること
        assert!(h.record_visit("https://example.com/search?q=github", "Search"));
        assert!(h.record_visit("https://example.org/docs", "GitHub Guide"));
        let res = h.search("github", 5);
        assert_eq!(res.len(), 3);
        assert_eq!(res[0].url, "https://github.com/TappoyGK/tent");
        assert_eq!(res[0].title, "TenT Repo Updated");
        assert_eq!(res[0].visit_count, 2);
        assert_eq!(res[1].url, "https://example.com/search?q=github");
        assert_eq!(res[2].url, "https://example.org/docs");

        // タイトル部分一致でもヒットすること
        let by_title = h.search("rust", 5);
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].url, "https://docs.rs/wry");

        // 永続化と再読み込みが往復すること
        h.save();
        let reloaded = BrowserHistory::load_from(path.clone());
        let all = reloaded.search("", 10);
        assert_eq!(all.len(), 4);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn test_history_update_title_preserves_last_visited_and_prunes_at_max() {
        let path = std::env::temp_dir().join(format!(
            "tent_history_prune_test_{}_{}.tsv",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut h = BrowserHistory::load_from(path.clone());

        assert!(h.record_visit("https://example.com/old", "Old"));
        assert!(h.record_visit("https://example.com/new", "New"));
        // old を古く、new を新しく固定
        h.entries[0].last_visited = 100;
        h.entries[1].last_visited = 200;

        // タイトル更新しても last_visited は変わらず、順位も入れ替わらないこと
        assert!(h.update_title("https://example.com/old", "(3) Old"));
        assert_eq!(h.entries[0].last_visited, 100);
        assert_eq!(h.entries[0].title, "(3) Old");
        let ordered = h.search("", 5);
        assert_eq!(ordered[0].url, "https://example.com/new");
        assert_eq!(ordered[1].url, "https://example.com/old");

        // 上限 500 件を超えると古いエントリが切り捨てられること
        for i in 0..(MAX_HISTORY_ENTRIES + 20) {
            assert!(h.record_visit(&format!("https://site{i}.example/"), ""));
        }
        assert_eq!(h.entries.len(), MAX_HISTORY_ENTRIES);
        assert!(!h.entries.iter().any(|e| e.url == "https://example.com/old"));

        let _ = fs::remove_file(&path);
    }
}
