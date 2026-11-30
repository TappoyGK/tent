use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use chrono::{DateTime, Local};

use crate::browser::BrowserPaneMeta;
use crate::layout::Rect;
use crate::state::{SavedPaneTree, SavedSlot};
use crate::terminal_pane::{PaneId, TerminalPane};

use super::pane_tree::{Pane, PaneNode, SlotViewMode};

pub struct Slot {
    pub root: Option<PaneNode>,
    pub focused_pane: Option<PaneId>,
    pub last_cwd: PathBuf,
    pub saved_tree: Option<SavedPaneTree>,
    pub view_mode: SlotViewMode,
    pub browser_root: Option<PaneNode>,
    pub browser_focused_pane: Option<PaneId>,
    pub minimized_panes: HashSet<PaneId>,
}

impl Slot {
    pub fn number_label(index: usize) -> &'static str {
        match index {
            0 => "1",
            1 => "2",
            2 => "3",
            3 => "4",
            4 => "5",
            5 => "6",
            6 => "7",
            7 => "8",
            8 => "9",
            9 => "0",
            _ => "?",
        }
    }

    pub fn is_dormant(&self) -> bool {
        self.root.is_none() && self.view_mode == SlotViewMode::Panes
    }

    pub fn is_browser_focused(&self) -> bool {
        self.focused_browser().is_some()
    }

    pub fn active_focused_pane(&self) -> Option<PaneId> {
        match self.view_mode {
            SlotViewMode::Browser => self
                .browser_focused_pane
                .or_else(|| self.browser_root.as_ref().map(PaneNode::first_pane_id)),
            SlotViewMode::Panes => self
                .focused_pane
                .or_else(|| self.root.as_ref().map(PaneNode::first_pane_id)),
        }
    }

    pub fn is_playing_audio(&self) -> bool {
        let mut playing = false;
        if let Some(broot) = &self.browser_root {
            broot.for_each_browser(&mut |b| {
                if b.is_playing_audio {
                    playing = true;
                }
            });
        }
        if !playing && let Some(root) = &self.root {
            root.for_each_browser(&mut |b| {
                if b.is_playing_audio {
                    playing = true;
                }
            });
        }
        playing
    }

    pub fn focused_pane_item(&self) -> Option<&Pane> {
        let root = self.root.as_ref()?;
        let id = self.focused_pane.unwrap_or_else(|| root.first_pane_id());
        root.pane(id).or_else(|| root.pane(root.first_pane_id()))
    }

    pub fn focused_pane_ref(&self) -> Option<&TerminalPane> {
        if self.view_mode == SlotViewMode::Browser {
            return None;
        }
        self.focused_pane_item().and_then(Pane::as_terminal)
    }

    pub fn focused_pane_mut(&mut self) -> Option<&mut TerminalPane> {
        if self.view_mode == SlotViewMode::Browser {
            return None;
        }
        let root = self.root.as_mut()?;
        let id = self.focused_pane.unwrap_or_else(|| root.first_pane_id());
        if root.pane(id).is_some() {
            root.terminal_pane_mut(id)
        } else {
            let first = root.first_pane_id();
            self.focused_pane = Some(first);
            root.terminal_pane_mut(first)
        }
    }

    pub fn focused_browser(&self) -> Option<&BrowserPaneMeta> {
        if self.view_mode == SlotViewMode::Browser {
            let broot = self.browser_root.as_ref()?;
            let id = self
                .browser_focused_pane
                .unwrap_or_else(|| broot.first_pane_id());
            return broot
                .pane(id)
                .or_else(|| broot.pane(broot.first_pane_id()))
                .and_then(Pane::as_browser);
        }
        self.focused_pane_item().and_then(Pane::as_browser)
    }

    /// スロットの代表ペイン（現在の表示モードにおける先頭ペイン。フォーカス移動では変わらない）
    pub fn primary_pane(&self) -> Option<&Pane> {
        if self.view_mode == SlotViewMode::Browser {
            self.browser_root.as_ref().map(PaneNode::first_pane)
        } else {
            self.root.as_ref().map(PaneNode::first_pane)
        }
    }

    /// スロット先頭ペインのカレントディレクトリ（ステータスバー表示用。フォーカス移動で変わらない）
    pub fn primary_terminal_cwd(&self) -> &std::path::Path {
        self.root
            .as_ref()
            .and_then(|r| r.first_pane().as_terminal())
            .map(|p| p.cwd.as_path())
            .unwrap_or(self.last_cwd.as_path())
    }

    pub fn folder_name(&self) -> String {
        match self.primary_pane() {
            Some(Pane::Browser(b)) => b.display_label(),
            Some(Pane::Terminal(p)) => p.folder_name.clone(),
            None => crate::terminal_pane::extract_folder_name(&self.last_cwd),
        }
    }

    pub fn is_actively_outputting(&self, now: Instant) -> bool {
        let mut active = false;
        if let Some(root) = &self.root {
            root.for_each_terminal(&mut |p| {
                if p.is_actively_outputting(now) {
                    active = true;
                }
            });
        }
        active
    }

    pub fn has_notification(&self) -> bool {
        let mut notif = false;
        if let Some(root) = &self.root {
            root.for_each_terminal(&mut |p| {
                if p.has_notification {
                    notif = true;
                }
            });
        }
        notif
    }

    pub fn is_waiting_input(&self) -> bool {
        let mut waiting = false;
        if let Some(root) = &self.root {
            root.for_each_terminal(&mut |p| {
                if p.is_waiting_input {
                    waiting = true;
                }
            });
        }
        waiting
    }

    pub fn has_pending_feedback(&self) -> bool {
        let mut found = false;
        if let Some(root) = &self.root {
            root.for_each_terminal(&mut |p| {
                if p.last_attention_snapshot.is_some() {
                    found = true;
                }
            });
        }
        found
    }

    /// スロット内の最新（最後に発火した）未判定フィードバック用スナップショットを取り出し、全ペインの未判定状態をクリアする
    pub fn take_pending_feedback(&mut self) -> Option<crate::status_feedback::AttentionSnapshot> {
        let mut latest: Option<crate::status_feedback::AttentionSnapshot> = None;
        if let Some(root) = &mut self.root {
            root.for_each_terminal_mut(&mut |p| {
                if let Some(snap) = p.last_attention_snapshot.take() {
                    let replace = latest
                        .as_ref()
                        .is_none_or(|cur| snap.triggered_at_unix >= cur.triggered_at_unix);
                    if replace {
                        latest = Some(snap);
                    }
                }
            });
        }
        latest
    }

    pub fn clear_attention(&mut self) {
        if let Some(root) = &mut self.root {
            root.for_each_terminal_mut(&mut |p| {
                p.has_notification = false;
                p.is_waiting_input = false;
                p.had_background_output = false;
                p.work_indicator_started_at = None;
                if p.ai_hook_state == Some(crate::daemon::AiHookState::Waiting) {
                    p.ai_hook_state = None;
                }
                p.mark_screen_seen();
            });
        }
    }

    pub fn mark_leaving_active(&mut self, now: Instant) {
        if let Some(root) = &mut self.root {
            root.for_each_terminal_mut(&mut |p| {
                p.mark_screen_seen();
                if !p.is_ai_hook_managed() && p.is_actively_outputting(now) {
                    p.had_background_output = true;
                    if p.has_active_work_indicator() {
                        p.work_indicator_started_at.get_or_insert(now);
                    }
                }
            });
        }
    }

    pub fn latest_output_time_str(&self) -> String {
        let mut latest: Option<DateTime<Local>> = None;
        if let Some(root) = &self.root {
            root.for_each_terminal(&mut |p| {
                latest = Some(match latest {
                    Some(cur) if cur >= p.last_output_at => cur,
                    _ => p.last_output_at,
                });
            });
        }
        latest
            .map(|t| t.format("%H:%M").to_string())
            .unwrap_or_default()
    }

    pub fn active_tree_ref(&self) -> Option<&PaneNode> {
        match self.view_mode {
            SlotViewMode::Panes => self.root.as_ref(),
            SlotViewMode::Browser => self.browser_root.as_ref(),
        }
    }

    pub fn is_pane_minimized(&self, id: PaneId) -> bool {
        self.minimized_panes.contains(&id)
    }

    /// 現在フォーカス中のペインが最小化（オートハイド一時展開中）か
    pub fn is_focused_pane_minimized(&self) -> bool {
        self.active_focused_pane()
            .is_some_and(|id| self.minimized_panes.contains(&id))
    }

    /// 非最小化ペインと共存している最小化ペインが一時展開中のとき、そのオーバーレイ対象 PaneId を返す
    /// （全ペイン最小化時は重畳不要なので None）
    pub fn overlay_pane_id(&self) -> Option<PaneId> {
        let fid = self.active_focused_pane()?;
        if !self.minimized_panes.contains(&fid) {
            return None;
        }
        let tree = self.active_tree_ref()?;
        let mut all_ids = Vec::new();
        tree.collect_pane_ids(&mut all_ids);
        let has_non_minimized = all_ids.iter().any(|id| !self.minimized_panes.contains(id));
        has_non_minimized.then_some(fid)
    }

    /// ペインが現在折りたたまれたバーとして表示されているか（最小化ONかつ非フォーカス）
    pub fn is_pane_collapsed(&self, id: PaneId) -> bool {
        self.minimized_panes.contains(&id) && self.active_focused_pane() != Some(id)
    }

    /// 分割ギャップに応じた折りたたみバー幅・高さ（メイン領域で ~27pt、サイドバー縮小図で ~7pt）
    pub fn collapsed_bar_size(gap: f32) -> f32 {
        (gap * 4.5).max(4.0)
    }

    fn compute_tree_rects(
        tree: &PaneNode,
        area: Rect,
        gap: f32,
        focused: Option<PaneId>,
        minimized: &HashSet<PaneId>,
        overlay_id: Option<PaneId>,
    ) -> Vec<(PaneId, Rect)> {
        let bar_size = Self::collapsed_bar_size(gap);
        if let Some(ov_id) = overlay_id {
            // ベースレイアウトは全最小化ペインを畳んだ状態のまま維持（隣ペインの幅を変えず SIGWINCH を防ぐ）
            let mut base = Vec::new();
            tree.compute_rects_with_collapsed(area, gap, bar_size, None, minimized, &mut base);
            let mut expanded = Vec::new();
            tree.compute_rects_with_collapsed(
                area,
                gap,
                bar_size,
                Some(ov_id),
                minimized,
                &mut expanded,
            );
            if let Some((_, ov_rect)) = expanded.into_iter().find(|(id, _)| *id == ov_id) {
                base.retain(|(id, _)| *id != ov_id);
                // 最前面描画・ヒットテスト優先のため末尾に配置
                base.push((ov_id, ov_rect));
            }
            return base;
        }
        let mut out = Vec::new();
        tree.compute_rects_with_collapsed(area, gap, bar_size, focused, minimized, &mut out);
        out
    }

    pub fn compute_pane_rects(&self, area: Rect, gap: f32) -> Vec<(PaneId, Rect)> {
        let Some(tree) = self.active_tree_ref() else {
            return Vec::new();
        };
        Self::compute_tree_rects(
            tree,
            area,
            gap,
            self.active_focused_pane(),
            &self.minimized_panes,
            self.overlay_pane_id(),
        )
    }

    pub fn resize_to_area(&mut self, area: Rect, gap: f32, cell_w: f32, cell_h: f32) {
        let Some(root_ref) = self.root.as_ref() else {
            return;
        };
        let focused = self.focused_pane.or_else(|| Some(root_ref.first_pane_id()));
        let overlay_id = focused.filter(|fid| {
            if !self.minimized_panes.contains(fid) {
                return false;
            }
            let mut ids = Vec::new();
            root_ref.collect_pane_ids(&mut ids);
            ids.iter().any(|id| !self.minimized_panes.contains(id))
        });
        let rects = Self::compute_tree_rects(
            root_ref,
            area,
            gap,
            focused,
            &self.minimized_panes,
            overlay_id,
        );
        let minimized = &self.minimized_panes;
        if let Some(root) = &mut self.root {
            for (pid, rect) in rects {
                // 折りたたみ中のターミナルペインは極小幅へリサイズせず前回の展開時サイズを維持する
                if minimized.contains(&pid) && focused != Some(pid) {
                    continue;
                }
                if let Some(pane) = root.terminal_pane_mut(pid) {
                    let (cw, ch) = pane.custom_cell_size.unwrap_or((cell_w, cell_h));
                    let cols = (rect.w / cw).floor().max(10.0) as u16;
                    let rows = (rect.h / ch).floor().max(4.0) as u16;
                    let cw_px = cw.round().max(1.0) as u32;
                    let ch_px = ch.round().max(1.0) as u32;
                    pane.resize(cols, rows, cw_px, ch_px);
                }
            }
        }
    }

    pub fn to_saved_slot(&self) -> SavedSlot {
        let last_cwd = self
            .focused_pane_ref()
            .map(|p| p.cwd.clone())
            .unwrap_or_else(|| self.last_cwd.clone());
        let tree = self
            .root
            .as_ref()
            .map(|r| r.to_saved_tree_with_minimized(&self.minimized_panes))
            .or_else(|| self.saved_tree.clone());
        let browser_tree = self
            .browser_root
            .as_ref()
            .map(|r| r.to_saved_tree_with_minimized(&self.minimized_panes));
        let browser_url = self.browser_root.as_ref().and_then(|br| {
            let id = self
                .browser_focused_pane
                .unwrap_or_else(|| br.first_pane_id());
            br.pane(id)
                .or_else(|| br.pane(br.first_pane_id()))
                .and_then(Pane::as_browser)
                .map(|b| b.url.clone())
        });
        SavedSlot {
            last_cwd,
            focused_pane: self.focused_pane,
            tree,
            is_browser_mode: self.view_mode == SlotViewMode::Browser,
            browser_url,
            browser_tree,
        }
    }
}
