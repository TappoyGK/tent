use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::terminal_pane::PaneId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionKind {
    Waiting,
    Notification,
}

impl AttentionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AttentionKind::Waiting => "yellow_waiting",
            AttentionKind::Notification => "orange_notification",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionTrigger {
    AiHookWaiting,
    AgyPermissionPrompt,
    Osc133Completed,
    IdleTimeout,
    DesktopNotification,
    Bell,
}

impl AttentionTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            AttentionTrigger::AiHookWaiting => "ai_hook_waiting",
            AttentionTrigger::AgyPermissionPrompt => "agy_permission_prompt",
            AttentionTrigger::Osc133Completed => "osc133_completed",
            AttentionTrigger::IdleTimeout => "idle_timeout",
            AttentionTrigger::DesktopNotification => "desktop_notification",
            AttentionTrigger::Bell => "bell",
        }
    }
}

/// 黄色・オレンジ通知が発火した瞬間のペイン状態スナップショット（分類 AI 学習・誤検知解析用）
#[derive(Clone, Debug, PartialEq)]
pub struct AttentionSnapshot {
    pub triggered_at_unix: u64,
    pub pane_id: PaneId,
    pub kind: AttentionKind,
    pub trigger: AttentionTrigger,
    pub folder_name: String,
    pub ai_tool: Option<&'static str>,
    pub ai_hook_managed: bool,
    pub alt_screen: bool,
    pub cols: u16,
    pub rows: u16,
    pub secs_since_last_output: Option<f32>,
    pub has_work_indicator: bool,
    pub tail_lines: Vec<String>,
}

#[cfg(not(test))]
pub fn default_feedback_log_path() -> std::path::PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        std::path::PathBuf::from(home)
            .join(".config")
            .join("tent")
            .join("status_feedback.jsonl")
    } else {
        std::path::PathBuf::from("/tmp/tent-status-feedback.jsonl")
    }
}

pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 正誤フィードバック 1 件を JSONL 行へフォーマットする
pub fn format_feedback_jsonl(
    snapshot: &AttentionSnapshot,
    slot_index: usize,
    is_correct: bool,
    recorded_at_unix: u64,
) -> String {
    let verdict = if is_correct {
        "correct"
    } else {
        "false_positive_active"
    };
    let actual = if is_correct { "idle" } else { "active" };
    let ai_tool_json = match snapshot.ai_tool {
        Some(t) => format!("\"{}\"", escape_json_str(t)),
        None => "null".to_string(),
    };
    let secs_json = match snapshot.secs_since_last_output {
        Some(s) if s.is_finite() => format!("{s:.2}"),
        _ => "null".to_string(),
    };
    let lines_json: Vec<String> = snapshot
        .tail_lines
        .iter()
        .map(|line| format!("\"{}\"", escape_json_str(line)))
        .collect();

    format!(
        "{{\"recorded_at\":{recorded_at_unix},\"triggered_at\":{},\"verdict\":\"{verdict}\",\"actual\":\"{actual}\",\"slot_index\":{slot_index},\"pane_id\":{},\"kind\":\"{}\",\"trigger\":\"{}\",\"folder_name\":\"{}\",\"ai_tool\":{ai_tool_json},\"ai_hook_managed\":{},\"alt_screen\":{},\"cols\":{},\"rows\":{},\"secs_since_last_output\":{secs_json},\"has_work_indicator\":{},\"tail_lines\":[{}]}}\n",
        snapshot.triggered_at_unix,
        snapshot.pane_id,
        snapshot.kind.as_str(),
        snapshot.trigger.as_str(),
        escape_json_str(&snapshot.folder_name),
        snapshot.ai_hook_managed,
        snapshot.alt_screen,
        snapshot.cols,
        snapshot.rows,
        snapshot.has_work_indicator,
        lines_json.join(",")
    )
}

/// 正誤フィードバックを `~/.config/tent/status_feedback.jsonl` へ追記する
pub fn append_feedback(slot_index: usize, snapshot: &AttentionSnapshot, is_correct: bool) {
    #[cfg(not(test))]
    {
        let path = default_feedback_log_path();
        let _ = append_feedback_to(&path, slot_index, snapshot, is_correct);
    }
    #[cfg(test)]
    {
        let _ = (slot_index, snapshot, is_correct);
    }
}

pub fn append_feedback_to(
    path: &Path,
    slot_index: usize,
    snapshot: &AttentionSnapshot,
    is_correct: bool,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let line = format_feedback_jsonl(snapshot, slot_index, is_correct, unix_now_secs());
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_and_append_status_feedback_jsonl() {
        let path = std::env::temp_dir().join(format!(
            "tent_status_feedback_test_{}_{}.jsonl",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let snap = AttentionSnapshot {
            triggered_at_unix: 1_700_000_000,
            pane_id: 7,
            kind: AttentionKind::Waiting,
            trigger: AttentionTrigger::IdleTimeout,
            folder_name: "my\"proj\\1".to_string(),
            ai_tool: Some("agy"),
            ai_hook_managed: false,
            alt_screen: true,
            cols: 120,
            rows: 40,
            secs_since_last_output: Some(4.12),
            has_work_indicator: false,
            tail_lines: vec!["Thinking...".to_string(), "line\t2".to_string()],
        };
        append_feedback_to(&path, 2, &snap, false).expect("append false positive");
        append_feedback_to(&path, 2, &snap, true).expect("append correct");

        let content = fs::read_to_string(&path).expect("read jsonl");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\"verdict\":\"false_positive_active\""));
        assert!(lines[0].contains("\"actual\":\"active\""));
        assert!(lines[0].contains("\"trigger\":\"idle_timeout\""));
        assert!(lines[0].contains("\"folder_name\":\"my\\\"proj\\\\1\""));
        assert!(lines[0].contains("\"line\\t2\""));
        assert!(lines[1].contains("\"verdict\":\"correct\""));
        assert!(lines[1].contains("\"actual\":\"idle\""));

        let _ = fs::remove_file(&path);
    }
}
