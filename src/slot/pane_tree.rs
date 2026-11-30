use std::collections::HashSet;
use std::path::PathBuf;

use crate::browser::BrowserPaneMeta;
use crate::key_map::FocusDir;
use crate::layout::Rect;
use crate::state::SavedPaneTree;
use crate::terminal_pane::{PaneId, TerminalPane};

/// ペイン分割方向
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    /// 左右分割 (Cmd+D)
    Vertical,
    /// 上下分割 (Cmd+Shift+D)
    Horizontal,
}

/// 分割ペイン間の境界線情報（マウスホバー・ドラッグリサイズ用）
#[derive(Clone, Debug)]
pub struct SplitDivider {
    /// ルートから対象 `PaneNode::Split` までの経路（false = first, true = second）
    pub path: Vec<bool>,
    pub axis: SplitAxis,
    /// 対象 `Split` ノードが占有する親領域矩形
    pub parent_rect: Rect,
}

/// ドラッグ中のポインタ座標から分割比率（`0.1..=0.9`）を算出する
pub fn ratio_from_pointer(axis: SplitAxis, parent_rect: Rect, gap: f32, px: f32, py: f32) -> f32 {
    match axis {
        SplitAxis::Vertical => {
            let avail = (parent_rect.w - gap).max(2.0);
            ((px - parent_rect.x - gap * 0.5) / avail).clamp(0.1, 0.9)
        }
        SplitAxis::Horizontal => {
            let avail = (parent_rect.h - gap).max(2.0);
            ((py - parent_rect.y - gap * 0.5) / avail).clamp(0.1, 0.9)
        }
    }
}

/// スロットの表示モード（ペイン分割ビュー ⇔ スロット専用フルブラウザ）
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SlotViewMode {
    #[default]
    Panes,
    Browser,
}

/// 分割木内の1ペイン（ターミナルまたは組み込みブラウザ）
pub enum Pane {
    Terminal(Box<TerminalPane>),
    Browser(Box<BrowserPaneMeta>),
}

impl Pane {
    pub fn id(&self) -> PaneId {
        match self {
            Pane::Terminal(t) => t.id,
            Pane::Browser(b) => b.id,
        }
    }

    pub fn as_terminal(&self) -> Option<&TerminalPane> {
        match self {
            Pane::Terminal(t) => Some(t),
            Pane::Browser(_) => None,
        }
    }

    pub fn as_terminal_mut(&mut self) -> Option<&mut TerminalPane> {
        match self {
            Pane::Terminal(t) => Some(t),
            Pane::Browser(_) => None,
        }
    }

    pub fn as_browser(&self) -> Option<&BrowserPaneMeta> {
        match self {
            Pane::Browser(b) => Some(b),
            Pane::Terminal(_) => None,
        }
    }

    pub fn as_browser_mut(&mut self) -> Option<&mut BrowserPaneMeta> {
        match self {
            Pane::Browser(b) => Some(b),
            Pane::Terminal(_) => None,
        }
    }
}

/// ペイン分割の二分木
pub enum PaneNode {
    Leaf(Pane),
    Split {
        axis: SplitAxis,
        ratio: f32,
        first: Box<PaneNode>,
        second: Box<PaneNode>,
    },
}

impl PaneNode {
    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        match self {
            PaneNode::Leaf(p) => (p.id() == id).then_some(p),
            PaneNode::Split { first, second, .. } => first.pane(id).or_else(|| second.pane(id)),
        }
    }

    pub fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        match self {
            PaneNode::Leaf(p) => (p.id() == id).then_some(p),
            PaneNode::Split { first, second, .. } => {
                first.pane_mut(id).or_else(|| second.pane_mut(id))
            }
        }
    }

    pub fn terminal_pane(&self, id: PaneId) -> Option<&TerminalPane> {
        self.pane(id).and_then(Pane::as_terminal)
    }

    pub fn terminal_pane_mut(&mut self, id: PaneId) -> Option<&mut TerminalPane> {
        self.pane_mut(id).and_then(Pane::as_terminal_mut)
    }

    pub fn first_pane(&self) -> &Pane {
        match self {
            PaneNode::Leaf(p) => p,
            PaneNode::Split { first, .. } => first.first_pane(),
        }
    }

    pub fn first_pane_id(&self) -> PaneId {
        self.first_pane().id()
    }

    pub fn for_each_terminal(&self, f: &mut impl FnMut(&TerminalPane)) {
        match self {
            PaneNode::Leaf(Pane::Terminal(t)) => f(t),
            PaneNode::Leaf(Pane::Browser(_)) => {}
            PaneNode::Split { first, second, .. } => {
                first.for_each_terminal(f);
                second.for_each_terminal(f);
            }
        }
    }

    pub fn for_each_terminal_mut(&mut self, f: &mut impl FnMut(&mut TerminalPane)) {
        match self {
            PaneNode::Leaf(Pane::Terminal(t)) => f(t),
            PaneNode::Leaf(Pane::Browser(_)) => {}
            PaneNode::Split { first, second, .. } => {
                first.for_each_terminal_mut(f);
                second.for_each_terminal_mut(f);
            }
        }
    }

    pub fn for_each_browser(&self, f: &mut impl FnMut(&BrowserPaneMeta)) {
        match self {
            PaneNode::Leaf(Pane::Browser(b)) => f(b),
            PaneNode::Leaf(Pane::Terminal(_)) => {}
            PaneNode::Split { first, second, .. } => {
                first.for_each_browser(f);
                second.for_each_browser(f);
            }
        }
    }

    pub fn collect_pane_ids(&self, out: &mut Vec<PaneId>) {
        match self {
            PaneNode::Leaf(p) => out.push(p.id()),
            PaneNode::Split { first, second, .. } => {
                first.collect_pane_ids(out);
                second.collect_pane_ids(out);
            }
        }
    }

    pub fn pane_count(&self) -> usize {
        match self {
            PaneNode::Leaf(_) => 1,
            PaneNode::Split { first, second, .. } => first.pane_count() + second.pane_count(),
        }
    }

    pub fn to_saved_tree_with_minimized(&self, minimized: &HashSet<PaneId>) -> SavedPaneTree {
        match self {
            PaneNode::Leaf(Pane::Terminal(p)) => SavedPaneTree::Leaf {
                pane_id: p.id,
                cwd: p.cwd.clone(),
                minimized: minimized.contains(&p.id),
            },
            PaneNode::Leaf(Pane::Browser(b)) => SavedPaneTree::Browser {
                pane_id: b.id,
                url: b.url.clone(),
                minimized: minimized.contains(&b.id),
            },
            PaneNode::Split {
                axis,
                ratio,
                first,
                second,
            } => SavedPaneTree::Split {
                axis: *axis,
                ratio: *ratio,
                first: Box::new(first.to_saved_tree_with_minimized(minimized)),
                second: Box::new(second.to_saved_tree_with_minimized(minimized)),
            },
        }
    }

    #[cfg(test)]
    pub fn to_saved_tree(&self) -> SavedPaneTree {
        self.to_saved_tree_with_minimized(&HashSet::new())
    }

    /// このサブツリー内の全ペインが現在折りたたみ表示状態（最小化ONかつ非フォーカス）か
    pub fn is_all_collapsed(
        &self,
        focused_id: Option<PaneId>,
        minimized: &HashSet<PaneId>,
    ) -> bool {
        match self {
            PaneNode::Leaf(p) => minimized.contains(&p.id()) && focused_id != Some(p.id()),
            PaneNode::Split { first, second, .. } => {
                first.is_all_collapsed(focused_id, minimized)
                    && second.is_all_collapsed(focused_id, minimized)
            }
        }
    }

    /// すべて折りたたまれたサブツリーが指定軸上で必要とするバー幅・高さ
    fn collapsed_span(&self, axis: SplitAxis, gap: f32, bar_size: f32) -> f32 {
        match self {
            PaneNode::Leaf(_) => bar_size,
            PaneNode::Split {
                axis: child_axis,
                first,
                second,
                ..
            } => {
                let s1 = first.collapsed_span(axis, gap, bar_size);
                let s2 = second.collapsed_span(axis, gap, bar_size);
                if *child_axis == axis {
                    s1 + gap + s2
                } else {
                    s1.max(s2)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn split_child_rects(
        axis: SplitAxis,
        ratio: f32,
        first: &PaneNode,
        second: &PaneNode,
        area: Rect,
        gap: f32,
        bar_size: f32,
        focused_id: Option<PaneId>,
        minimized: &HashSet<PaneId>,
    ) -> (Rect, Rect, bool) {
        let c1 = !minimized.is_empty() && first.is_all_collapsed(focused_id, minimized);
        let c2 = !minimized.is_empty() && second.is_all_collapsed(focused_id, minimized);
        let avail = match axis {
            SplitAxis::Vertical => (area.w - gap).max(2.0),
            SplitAxis::Horizontal => (area.h - gap).max(2.0),
        };
        let size1 = if c1 && !c2 {
            first
                .collapsed_span(axis, gap, bar_size)
                .min(avail * 0.5)
                .max(1.0)
        } else if !c1 && c2 {
            let size2 = second
                .collapsed_span(axis, gap, bar_size)
                .min(avail * 0.5)
                .max(1.0);
            (avail - size2).max(1.0)
        } else if c1 && c2 {
            let s1 = first.collapsed_span(axis, gap, bar_size);
            let s2 = second.collapsed_span(axis, gap, bar_size);
            (avail * (s1 / (s1 + s2).max(1.0))).max(1.0)
        } else {
            (avail * ratio).max(1.0)
        };
        let size2 = (avail - size1).max(1.0);
        let (r1, r2) = match axis {
            SplitAxis::Vertical => (
                Rect::new(area.x, area.y, size1, area.h),
                Rect::new(area.x + size1 + gap, area.y, size2, area.h),
            ),
            SplitAxis::Horizontal => (
                Rect::new(area.x, area.y, area.w, size1),
                Rect::new(area.x, area.y + size1 + gap, area.w, size2),
            ),
        };
        (r1, r2, c1 || c2)
    }

    /// 指定領域を分割木に従って再帰的に割り当て、各ペインの矩形リストを返す
    #[cfg(test)]
    pub fn compute_rects(&self, area: Rect, gap: f32, out: &mut Vec<(PaneId, Rect)>) {
        self.compute_rects_with_collapsed(area, gap, 26.0, None, &HashSet::new(), out);
    }

    /// 最小化ペイン（非フォーカス時は細いバーに縮める）を考慮して各ペインの矩形リストを返す
    pub fn compute_rects_with_collapsed(
        &self,
        area: Rect,
        gap: f32,
        bar_size: f32,
        focused_id: Option<PaneId>,
        minimized: &HashSet<PaneId>,
        out: &mut Vec<(PaneId, Rect)>,
    ) {
        match self {
            PaneNode::Leaf(p) => out.push((p.id(), area)),
            PaneNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let (r1, r2, _) = Self::split_child_rects(
                    *axis, *ratio, first, second, area, gap, bar_size, focused_id, minimized,
                );
                first.compute_rects_with_collapsed(r1, gap, bar_size, focused_id, minimized, out);
                second.compute_rects_with_collapsed(r2, gap, bar_size, focused_id, minimized, out);
            }
        }
    }

    /// 指定座標 `(px, py)` が分割境界線（幅 `hit_half_thickness * 2`）上にあれば該当境界情報を返す
    #[cfg(test)]
    pub fn hit_test_divider(
        &self,
        area: Rect,
        gap: f32,
        hit_half_thickness: f32,
        px: f32,
        py: f32,
    ) -> Option<SplitDivider> {
        self.hit_test_divider_with_collapsed(
            area,
            gap,
            26.0,
            None,
            &HashSet::new(),
            hit_half_thickness,
            px,
            py,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hit_test_divider_with_collapsed(
        &self,
        area: Rect,
        gap: f32,
        bar_size: f32,
        focused_id: Option<PaneId>,
        minimized: &HashSet<PaneId>,
        hit_half_thickness: f32,
        px: f32,
        py: f32,
    ) -> Option<SplitDivider> {
        let mut path = Vec::new();
        self.hit_test_divider_inner(
            area,
            gap,
            bar_size,
            focused_id,
            minimized,
            hit_half_thickness,
            px,
            py,
            &mut path,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn hit_test_divider_inner(
        &self,
        area: Rect,
        gap: f32,
        bar_size: f32,
        focused_id: Option<PaneId>,
        minimized: &HashSet<PaneId>,
        hit_half_thickness: f32,
        px: f32,
        py: f32,
        path: &mut Vec<bool>,
    ) -> Option<SplitDivider> {
        let PaneNode::Split {
            axis,
            ratio,
            first,
            second,
        } = self
        else {
            return None;
        };

        let half = hit_half_thickness.max(gap * 0.5);
        let (r1, r2, has_collapsed_side) = Self::split_child_rects(
            *axis, *ratio, first, second, area, gap, bar_size, focused_id, minimized,
        );
        let hit_rect = match axis {
            SplitAxis::Vertical => {
                let center_x = area.x + r1.w + gap * 0.5;
                Rect::new(center_x - half, area.y, half * 2.0, area.h)
            }
            SplitAxis::Horizontal => {
                let center_y = area.y + r1.h + gap * 0.5;
                Rect::new(area.x, center_y - half, area.w, half * 2.0)
            }
        };

        if !has_collapsed_side && hit_rect.contains(px, py) {
            return Some(SplitDivider {
                path: path.clone(),
                axis: *axis,
                parent_rect: area,
            });
        }

        path.push(false);
        if let Some(found) = first.hit_test_divider_inner(
            r1,
            gap,
            bar_size,
            focused_id,
            minimized,
            hit_half_thickness,
            px,
            py,
            path,
        ) {
            return Some(found);
        }
        path.pop();

        path.push(true);
        let found = second.hit_test_divider_inner(
            r2,
            gap,
            bar_size,
            focused_id,
            minimized,
            hit_half_thickness,
            px,
            py,
            path,
        );
        path.pop();
        found
    }

    /// 指定軸におけるこのサブツリーの最小必要サイズを返す。
    /// 内側の分割が持つ現在の `ratio` を保ったまま、各葉がそのペインのセル寸法（未設定時は `default_min_leaf`）
    /// に基づく最小サイズ以上になるための必要十分下限を計算する。
    fn min_extent(&self, target_axis: SplitAxis, gap: f32, default_min_leaf: f32) -> f32 {
        match self {
            PaneNode::Leaf(pane) => match pane {
                Pane::Terminal(p) => match p.custom_cell_size {
                    Some((cw, ch)) => match target_axis {
                        SplitAxis::Vertical => cw * 10.0,
                        SplitAxis::Horizontal => ch * 4.0,
                    },
                    None => default_min_leaf,
                },
                Pane::Browser(_) => default_min_leaf,
            },
            PaneNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let a = first.min_extent(target_axis, gap, default_min_leaf);
                let b = second.min_extent(target_axis, gap, default_min_leaf);
                if *axis == target_axis {
                    let r = ratio.clamp(0.01, 0.99);
                    gap + (a / r).max(b / (1.0 - r))
                } else {
                    a.max(b)
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clamp_split_ratio(
        axis: SplitAxis,
        first: &PaneNode,
        second: &PaneNode,
        parent_rect: Rect,
        gap: f32,
        min_leaf_size: (f32, f32),
        current_ratio: f32,
        desired: f32,
    ) -> f32 {
        let (avail, min_leaf) = match axis {
            SplitAxis::Vertical => ((parent_rect.w - gap).max(2.0), min_leaf_size.0),
            SplitAxis::Horizontal => ((parent_rect.h - gap).max(2.0), min_leaf_size.1),
        };
        let min_first = first.min_extent(axis, gap, min_leaf);
        let min_second = second.min_extent(axis, gap, min_leaf);
        let min_r = (min_first / avail).clamp(0.1, 0.9);
        let max_r = (1.0 - min_second / avail).clamp(0.1, 0.9);
        if min_r <= max_r {
            desired.clamp(min_r, max_r)
        } else {
            current_ratio
        }
    }

    /// 経路 `path` で指定された `Split` ノードの比率を、全葉ペインが最小サイズ（`min_leaf_w` × `min_leaf_h`）
    /// を下回らない範囲にクランプして更新する
    pub fn set_split_ratio(
        &mut self,
        path: &[bool],
        ratio: f32,
        area: Rect,
        gap: f32,
        min_leaf_w: f32,
        min_leaf_h: f32,
    ) -> bool {
        match (self, path.split_first()) {
            (
                PaneNode::Split {
                    axis,
                    ratio: r,
                    first,
                    second,
                },
                None,
            ) => {
                let clamped = Self::clamp_split_ratio(
                    *axis,
                    first,
                    second,
                    area,
                    gap,
                    (min_leaf_w, min_leaf_h),
                    *r,
                    ratio,
                );
                if (*r - clamped).abs() > 1e-4 {
                    *r = clamped;
                    true
                } else {
                    false
                }
            }
            (
                PaneNode::Split {
                    axis,
                    ratio: r,
                    first,
                    second,
                },
                Some((go_second, rest)),
            ) => {
                let (r1, r2) = match axis {
                    SplitAxis::Vertical => {
                        let avail = (area.w - gap).max(2.0);
                        let w1 = (avail * *r).max(1.0);
                        let w2 = (avail - w1).max(1.0);
                        (
                            Rect::new(area.x, area.y, w1, area.h),
                            Rect::new(area.x + w1 + gap, area.y, w2, area.h),
                        )
                    }
                    SplitAxis::Horizontal => {
                        let avail = (area.h - gap).max(2.0);
                        let h1 = (avail * *r).max(1.0);
                        let h2 = (avail - h1).max(1.0);
                        (
                            Rect::new(area.x, area.y, area.w, h1),
                            Rect::new(area.x, area.y + h1 + gap, area.w, h2),
                        )
                    }
                };
                if *go_second {
                    second.set_split_ratio(rest, ratio, r2, gap, min_leaf_w, min_leaf_h)
                } else {
                    first.set_split_ratio(rest, ratio, r1, gap, min_leaf_w, min_leaf_h)
                }
            }
            _ => false,
        }
    }

    /// `target_id` を含む最も内側の指定軸 `Split` ノードの比率を、全葉ペインの最小サイズを守りつつ `delta` 調整する
    #[allow(clippy::too_many_arguments)]
    pub fn resize_pane_axis(
        &mut self,
        target_id: PaneId,
        axis: SplitAxis,
        delta: f32,
        area: Rect,
        gap: f32,
        min_leaf_w: f32,
        min_leaf_h: f32,
    ) -> bool {
        let mut path = Vec::new();
        let Some(target_split_path) = self.find_nearest_split_path(target_id, axis, &mut path)
        else {
            return false;
        };
        let mut cur_area = area;
        let mut node: &mut PaneNode = self;
        for go_second in target_split_path {
            match node {
                PaneNode::Split {
                    axis: a,
                    ratio: r,
                    first,
                    second,
                } => {
                    let (r1, r2) = match a {
                        SplitAxis::Vertical => {
                            let avail = (cur_area.w - gap).max(2.0);
                            let w1 = (avail * *r).max(1.0);
                            let w2 = (avail - w1).max(1.0);
                            (
                                Rect::new(cur_area.x, cur_area.y, w1, cur_area.h),
                                Rect::new(cur_area.x + w1 + gap, cur_area.y, w2, cur_area.h),
                            )
                        }
                        SplitAxis::Horizontal => {
                            let avail = (cur_area.h - gap).max(2.0);
                            let h1 = (avail * *r).max(1.0);
                            let h2 = (avail - h1).max(1.0);
                            (
                                Rect::new(cur_area.x, cur_area.y, cur_area.w, h1),
                                Rect::new(cur_area.x, cur_area.y + h1 + gap, cur_area.w, h2),
                            )
                        }
                    };
                    if go_second {
                        cur_area = r2;
                        node = second;
                    } else {
                        cur_area = r1;
                        node = first;
                    }
                }
                PaneNode::Leaf(_) => return false,
            }
        }
        if let PaneNode::Split {
            axis: a,
            ratio,
            first,
            second,
        } = node
        {
            let next = Self::clamp_split_ratio(
                *a,
                first,
                second,
                cur_area,
                gap,
                (min_leaf_w, min_leaf_h),
                *ratio,
                *ratio + delta,
            );
            if (*ratio - next).abs() > 1e-4 {
                *ratio = next;
                return true;
            }
        }
        false
    }

    fn find_nearest_split_path(
        &self,
        target_id: PaneId,
        target_axis: SplitAxis,
        cur_path: &mut Vec<bool>,
    ) -> Option<Vec<bool>> {
        match self {
            PaneNode::Leaf(_) => None,
            PaneNode::Split {
                axis,
                first,
                second,
                ..
            } => {
                let in_first = first.pane(target_id).is_some();
                let in_second = !in_first && second.pane(target_id).is_some();
                if !in_first && !in_second {
                    return None;
                }
                let child_res = if in_first {
                    cur_path.push(false);
                    let r = first.find_nearest_split_path(target_id, target_axis, cur_path);
                    cur_path.pop();
                    r
                } else {
                    cur_path.push(true);
                    let r = second.find_nearest_split_path(target_id, target_axis, cur_path);
                    cur_path.pop();
                    r
                };
                if child_res.is_some() {
                    child_res
                } else if *axis == target_axis {
                    Some(cur_path.clone())
                } else {
                    None
                }
            }
        }
    }
}

pub(super) fn split_node_mut(
    node: PaneNode,
    target_id: PaneId,
    axis: SplitAxis,
    new_pane: &mut Option<Pane>,
) -> (PaneNode, bool) {
    match node {
        PaneNode::Leaf(p) if p.id() == target_id => {
            let second = new_pane.take().expect("new_pane available");
            (
                PaneNode::Split {
                    axis,
                    ratio: 0.5,
                    first: Box::new(PaneNode::Leaf(p)),
                    second: Box::new(PaneNode::Leaf(second)),
                },
                true,
            )
        }
        PaneNode::Leaf(p) => (PaneNode::Leaf(p), false),
        PaneNode::Split {
            axis: a,
            ratio,
            first,
            second,
        } => {
            let (first, ok) = split_node_mut(*first, target_id, axis, new_pane);
            if ok {
                return (
                    PaneNode::Split {
                        axis: a,
                        ratio,
                        first: Box::new(first),
                        second,
                    },
                    true,
                );
            }
            let (second, ok2) = split_node_mut(*second, target_id, axis, new_pane);
            (
                PaneNode::Split {
                    axis: a,
                    ratio,
                    first: Box::new(first),
                    second: Box::new(second),
                },
                ok2,
            )
        }
    }
}

pub(super) struct RemovedInfo {
    pub(super) cwd: Option<PathBuf>,
}

pub(super) fn remove_node(
    node: PaneNode,
    target_id: PaneId,
) -> (Option<PaneNode>, Option<RemovedInfo>) {
    match node {
        PaneNode::Leaf(p) => {
            if p.id() == target_id {
                let cwd = match p {
                    Pane::Terminal(t) => Some(t.cwd),
                    Pane::Browser(_) => None,
                };
                (None, Some(RemovedInfo { cwd }))
            } else {
                (Some(PaneNode::Leaf(p)), None)
            }
        }
        PaneNode::Split {
            axis,
            ratio,
            first,
            second,
        } => {
            let (f_opt, removed) = remove_node(*first, target_id);
            if removed.is_some() {
                return match f_opt {
                    Some(f) => (
                        Some(PaneNode::Split {
                            axis,
                            ratio,
                            first: Box::new(f),
                            second,
                        }),
                        removed,
                    ),
                    None => (Some(*second), removed),
                };
            }
            let first_kept = f_opt.expect("first not removed");
            let (s_opt, removed2) = remove_node(*second, target_id);
            if removed2.is_some() {
                return match s_opt {
                    Some(s) => (
                        Some(PaneNode::Split {
                            axis,
                            ratio,
                            first: Box::new(first_kept),
                            second: Box::new(s),
                        }),
                        removed2,
                    ),
                    None => (Some(first_kept), removed2),
                };
            }
            let second_kept = s_opt.expect("second not removed");
            (
                Some(PaneNode::Split {
                    axis,
                    ratio,
                    first: Box::new(first_kept),
                    second: Box::new(second_kept),
                }),
                None,
            )
        }
    }
}

pub(super) fn select_next_pane(
    rects: &mut [(PaneId, Rect)],
    cur_id: PaneId,
    dir: FocusDir,
) -> PaneId {
    match dir {
        FocusDir::Prev | FocusDir::Next => {
            rects.sort_by(|a, b| {
                let ay = (a.1.y / 8.0).round() as i32;
                let by = (b.1.y / 8.0).round() as i32;
                ay.cmp(&by).then_with(|| {
                    ((a.1.x / 8.0).round() as i32).cmp(&((b.1.x / 8.0).round() as i32))
                })
            });
            let Some(cur_idx) = rects.iter().position(|(id, _)| *id == cur_id) else {
                return cur_id;
            };
            let next_idx = if dir == FocusDir::Next {
                (cur_idx + 1) % rects.len()
            } else {
                (cur_idx + rects.len() - 1) % rects.len()
            };
            rects[next_idx].0
        }
        FocusDir::Left | FocusDir::Right | FocusDir::Up | FocusDir::Down => {
            let Some(&(_, cur_r)) = rects.iter().find(|(id, _)| *id == cur_id) else {
                return cur_id;
            };
            let cur_cx = cur_r.x + cur_r.w * 0.5;
            let cur_cy = cur_r.y + cur_r.h * 0.5;
            let mut best: Option<(PaneId, bool, f32)> = None;

            for &(id, r) in rects.iter() {
                if id == cur_id {
                    continue;
                }
                let cx = r.x + r.w * 0.5;
                let cy = r.y + r.h * 0.5;
                let (primary, secondary, overlaps) = match dir {
                    FocusDir::Left if r.right() <= cur_r.x + 2.0 => {
                        let ov = r.y < cur_r.bottom() && r.bottom() > cur_r.y;
                        (cur_r.x - r.right(), (cy - cur_cy).abs(), ov)
                    }
                    FocusDir::Right if r.x >= cur_r.right() - 2.0 => {
                        let ov = r.y < cur_r.bottom() && r.bottom() > cur_r.y;
                        (r.x - cur_r.right(), (cy - cur_cy).abs(), ov)
                    }
                    FocusDir::Up if r.bottom() <= cur_r.y + 2.0 => {
                        let ov = r.x < cur_r.right() && r.right() > cur_r.x;
                        (cur_r.y - r.bottom(), (cx - cur_cx).abs(), ov)
                    }
                    FocusDir::Down if r.y >= cur_r.bottom() - 2.0 => {
                        let ov = r.x < cur_r.right() && r.right() > cur_r.x;
                        (r.y - cur_r.bottom(), (cx - cur_cx).abs(), ov)
                    }
                    _ => continue,
                };
                let score = primary.max(0.0) * 4.0 + secondary;
                let better = match best {
                    None => true,
                    Some((_, best_ov, best_score)) => {
                        (overlaps && !best_ov) || (overlaps == best_ov && score < best_score)
                    }
                };
                if better {
                    best = Some((id, overlaps, score));
                }
            }
            best.map(|(id, _, _)| id).unwrap_or(cur_id)
        }
    }
}
