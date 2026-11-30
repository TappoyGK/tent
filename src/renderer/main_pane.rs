use std::collections::HashSet;
use std::time::Instant;

use ghostty_vt::render::CursorVisualStyle;
use glyphon::{Attrs, Buffer, Color, Family, Metrics, Shaping, Style, TextArea, Weight, Wrap};

use crate::layout::{AppLayout, Rect};
use crate::slot::{Pane, Slot, Workspace};
use crate::terminal_pane::PaneId;

use super::primitives::{ImageInstance, RectInstance, is_wide_char, safe_bounds};
use super::{CachedMainSpan, CachedPaneVisual, ImageDrawKey, RenderOverlays, Renderer};

pub(super) struct MainPaneBuildResult {
    pub cursor_area: Option<(f32, f32, f32, f32)>,
    pub ime_occlude: Option<(PaneId, usize, f32, f32)>,
    pub ime_pane_rect: Option<Rect>,
    pub ime_cell_w: f32,
    pub ime_wide_pad_x: f32,
    pub collapsed_ids: HashSet<PaneId>,
    pub collapsed_labels: Vec<(f32, f32, Rect, Buffer)>,
    pub overlay_pane: Option<(PaneId, Rect)>,
}

/// オーバーレイ一時展開ペインの下に隠れる部分をクリップ境界から除外する
fn subtract_overlay_from_rect(rect: Rect, ov: Rect) -> Option<Rect> {
    if rect.right() <= ov.x
        || rect.x >= ov.right()
        || rect.bottom() <= ov.y
        || rect.y >= ov.bottom()
    {
        return Some(rect);
    }
    let mut x0 = rect.x;
    let mut y0 = rect.y;
    let mut x1 = rect.right();
    let mut y1 = rect.bottom();
    let full_v = ov.y <= y0 + 1.0 && ov.bottom() >= y1 - 1.0;
    let full_h = ov.x <= x0 + 1.0 && ov.right() >= x1 - 1.0;
    if full_v {
        if ov.x <= x0 + 1.0 && ov.right() < x1 {
            x0 = ov.right();
        } else if ov.right() >= x1 - 1.0 && ov.x > x0 {
            x1 = ov.x;
        } else if ov.x <= x0 + 1.0 && ov.right() >= x1 - 1.0 {
            return None;
        }
    } else if full_h {
        if ov.y <= y0 + 1.0 && ov.bottom() < y1 {
            y0 = ov.bottom();
        } else if ov.bottom() >= y1 - 1.0 && ov.y > y0 {
            y1 = ov.y;
        } else if ov.y <= y0 + 1.0 && ov.bottom() >= y1 - 1.0 {
            return None;
        }
    }
    if x1 > x0 + 0.5 && y1 > y0 + 0.5 {
        Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
    } else {
        None
    }
}

fn clip_rect_instances(rects: &mut Vec<RectInstance>, start: usize, bounds: Rect) {
    let bx0 = bounds.x;
    let by0 = bounds.y;
    let bx1 = bounds.right();
    let by1 = bounds.bottom();
    let mut write = start;
    for read in start..rects.len() {
        let mut r = rects[read];
        let x0 = r.pos[0].max(bx0);
        let y0 = r.pos[1].max(by0);
        let x1 = (r.pos[0] + r.size[0]).min(bx1);
        let y1 = (r.pos[1] + r.size[1]).min(by1);
        if x1 > x0 && y1 > y0 {
            r.pos = [x0, y0];
            r.size = [x1 - x0, y1 - y0];
            rects[write] = r;
            write += 1;
        }
    }
    rects.truncate(write);
}

impl Renderer {
    pub(super) fn update_active_pane_cache(
        &mut self,
        workspace: &mut Workspace,
        active_idx: usize,
        active_pane_rects: &[(PaneId, Rect)],
        scale_factor: f32,
    ) {
        let active_ids: HashSet<PaneId> = active_pane_rects.iter().map(|(id, _)| *id).collect();
        self.pane_cache.retain(|id, _| active_ids.contains(id));

        let collapsed_ids: HashSet<PaneId> = active_pane_rects
            .iter()
            .filter_map(|&(pid, _)| {
                workspace.slots[active_idx]
                    .is_pane_collapsed(pid)
                    .then_some(pid)
            })
            .collect();

        if let Some(root) = workspace.slots[active_idx].root.as_mut() {
            let now = std::time::Instant::now();
            for &(pid, _rect) in active_pane_rects {
                if collapsed_ids.contains(&pid) {
                    continue;
                }
                let (pane_fs_px, pane_cw, pane_ch) = self.pane_font_metrics(pid, scale_factor);
                let metrics = Metrics::new(pane_fs_px, pane_ch);
                if let Some(pane) = root.terminal_pane_mut(pid) {
                    let prev_entry = self.pane_cache.remove(&pid);
                    let font_changed = prev_entry
                        .as_ref()
                        .is_none_or(|c| (c.font_size_px - pane_fs_px).abs() > 0.1);
                    let gen_changed = prev_entry
                        .as_ref()
                        .is_none_or(|c| c.generation != pane.generation);

                    // Synchronized Output (Mode 2026) 中は中間フレームを描画せず前の完成フレームを維持する
                    if !font_changed && pane.is_render_held(now) && prev_entry.is_some() {
                        if let Some(entry) = prev_entry {
                            self.pane_cache.insert(pid, entry);
                        }
                        continue;
                    }

                    if !font_changed && !gen_changed {
                        if let Some(entry) = prev_entry {
                            self.pane_cache.insert(pid, entry);
                        }
                        continue;
                    }

                    let generation = pane.generation;
                    let (prev_snap, mut row_spans) = match prev_entry {
                        Some(entry) if !font_changed => (Some(entry.snapshot), entry.row_spans),
                        _ => (None, Vec::new()),
                    };

                    if let Some((snap, dirty_rows)) =
                        pane.update_main_snapshot(prev_snap, font_changed)
                    {
                        row_spans.truncate(snap.rows.len());
                        row_spans.resize_with(snap.rows.len(), Vec::new);
                        for row_i in dirty_rows {
                            let row_bufs = &mut row_spans[row_i];
                            row_bufs.clear();
                            for s in &snap.rows[row_i].spans {
                                let mut buf = Buffer::new(&mut self.font_system, metrics);
                                buf.set_wrap(Wrap::None);
                                // Wrap::None かつ描画時に pane_bounds でクリップするため、幅非依存にしてリサイズ時の再シェイプを防ぐ
                                buf.set_size(None, Some(pane_ch));

                                let is_ascii = s.text.is_ascii();
                                let family = if is_ascii {
                                    Family::Name(&self.font_family)
                                } else {
                                    Family::Name("Hiragino Sans")
                                };
                                let mut attrs = Attrs::new()
                                    .family(family)
                                    .color(Color::rgb(s.fg[0], s.fg[1], s.fg[2]));
                                if s.bold {
                                    attrs = attrs.weight(Weight::BOLD);
                                }
                                if s.italic {
                                    attrs = attrs.style(Style::Italic);
                                }
                                let shaping = if is_ascii {
                                    Shaping::Basic
                                } else {
                                    Shaping::Advanced
                                };
                                buf.set_text(&s.text, &attrs, shaping, None);
                                buf.shape_until_scroll(&mut self.font_system, false);

                                row_bufs.push(CachedMainSpan {
                                    start_col: s.start_col,
                                    is_wide: s.is_wide,
                                    buffer: buf,
                                });
                            }
                        }

                        self.pane_cache.insert(
                            pid,
                            CachedPaneVisual {
                                generation,
                                font_size_px: pane_fs_px,
                                cell_w: pane_cw,
                                cell_h: pane_ch,
                                snapshot: snap,
                                row_spans,
                            },
                        );
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_main_panes(
        &mut self,
        active_slot: &Slot,
        active_pane_rects: &[(PaneId, Rect)],
        focused_pane_id: Option<PaneId>,
        scale_factor: f32,
        now: Instant,
        overlays: &RenderOverlays<'_>,
        rects: &mut Vec<RectInstance>,
        image_draws: &mut Vec<(ImageDrawKey, ImageInstance)>,
    ) -> MainPaneBuildResult {
        let mut cursor_area: Option<(f32, f32, f32, f32)> = None;
        let mut ime_occlude: Option<(PaneId, usize, f32, f32)> = None;
        let mut ime_pane_rect: Option<Rect> = None;
        let mut ime_cell_w: f32 = self.cell_w;
        let mut ime_wide_pad_x: f32 = 0.0;
        let mut collapsed_ids: HashSet<PaneId> = HashSet::new();
        let mut collapsed_labels: Vec<(f32, f32, Rect, Buffer)> = Vec::new();
        let overlay_id = active_slot.overlay_pane_id();
        let mut overlay_pane: Option<(PaneId, Rect)> = None;
        let multi_pane = active_pane_rects.len() > 1;

        for &(pid, prect) in active_pane_rects {
            let is_focused = focused_pane_id == Some(pid);
            let is_minimized = active_slot.is_pane_minimized(pid);
            if overlay_id == Some(pid) {
                overlay_pane = Some((pid, prect));
                let shadow_pad = 6.0 * scale_factor;
                self.push_rect(
                    rects,
                    Rect::new(
                        prect.x - shadow_pad,
                        prect.y - shadow_pad,
                        prect.w + shadow_pad * 2.0,
                        prect.h + shadow_pad * 2.0,
                    ),
                    [0.02, 0.03, 0.05, 0.65],
                );
            }
            if active_slot.is_pane_collapsed(pid) {
                collapsed_ids.insert(pid);
                self.push_rect(rects, prect, [0.11, 0.13, 0.18, 1.0]);
                self.push_border(rects, prect, 1.0 * scale_factor, [0.24, 0.28, 0.36, 0.90]);

                let (led_color, label) =
                    match active_slot.active_tree_ref().and_then(|t| t.pane(pid)) {
                        Some(Pane::Browser(b)) => ([0.30, 0.78, 0.88, 1.0], b.display_label()),
                        Some(Pane::Terminal(t)) => {
                            let color = if t.is_actively_outputting(now) {
                                [0.30, 0.85, 0.45, 1.0]
                            } else if t.is_waiting_input {
                                [0.95, 0.78, 0.25, 1.0]
                            } else if t.has_notification {
                                [0.95, 0.55, 0.25, 1.0]
                            } else {
                                [0.42, 0.48, 0.58, 0.85]
                            };
                            (color, t.folder_name.clone())
                        }
                        None => ([0.42, 0.48, 0.58, 0.85], String::new()),
                    };

                let is_horizontal_bar = prect.w >= prect.h * 1.5;
                let led_size = (7.0 * scale_factor)
                    .min(prect.w.min(prect.h) * 0.45)
                    .max(4.0);
                if is_horizontal_bar {
                    let pad_x = 8.0 * scale_factor;
                    let led_x = prect.x + pad_x;
                    let led_y = prect.y + (prect.h - led_size) * 0.5;
                    self.push_rect(
                        rects,
                        Rect::new(led_x, led_y, led_size, led_size),
                        led_color,
                    );

                    if !label.is_empty() {
                        let fs = (10.5 * scale_factor).max(9.0);
                        let lh = (fs * 1.35).ceil();
                        let mut buf = Buffer::new(&mut self.font_system, Metrics::new(fs, lh));
                        buf.set_wrap(Wrap::None);
                        let text_x = led_x + led_size + 6.0 * scale_factor;
                        let avail_w = (prect.right() - text_x - 4.0 * scale_factor).max(1.0);
                        buf.set_size(Some(avail_w), Some(prect.h));
                        let attrs = Attrs::new()
                            .family(Family::Name("Hiragino Sans"))
                            .color(Color::rgb(0x9a, 0xa5, 0xba));
                        buf.set_text(&label, &attrs, Shaping::Advanced, None);
                        buf.shape_until_scroll(&mut self.font_system, false);
                        let text_y = prect.y + ((prect.h - lh) * 0.5).max(0.0);
                        collapsed_labels.push((text_x, text_y, prect, buf));
                    }
                } else {
                    let pad_y = 8.0 * scale_factor;
                    let led_x = prect.x + (prect.w - led_size) * 0.5;
                    let led_y = prect.y + pad_y;
                    self.push_rect(
                        rects,
                        Rect::new(led_x, led_y, led_size, led_size),
                        led_color,
                    );

                    if !label.is_empty() {
                        let fs = (10.5 * scale_factor).max(9.0);
                        let text_y = led_y + led_size + 6.0 * scale_factor;
                        let avail_h = (prect.bottom() - text_y - 4.0 * scale_factor).max(0.0);
                        if let Some((rot_w, rot_h)) =
                            self.ensure_vertical_label_texture(pid, &label, fs, avail_h as u32)
                        {
                            let draw_w = (rot_w as f32).min(prect.w - 2.0 * scale_factor).max(1.0);
                            let draw_h = (rot_h as f32).min(avail_h).max(1.0);
                            let text_x = prect.x + ((prect.w - draw_w) * 0.5).max(1.0);
                            image_draws.push((
                                ImageDrawKey::VerticalLabel(pid),
                                ImageInstance {
                                    pos: [text_x, text_y],
                                    size: [draw_w, draw_h],
                                },
                            ));
                        }
                    }
                }
                continue;
            }
            let Some(cached) = self.pane_cache.get(&pid) else {
                // ブラウザペイン（WKWebView が上に重なる）は背景とフォーカス枠線のみ描画
                self.push_rect(rects, prect, [0.09, 0.11, 0.15, 1.0]);
                if multi_pane {
                    let (bcolor, bw) = if is_focused && is_minimized {
                        ([0.65, 0.58, 0.96, 0.95], 2.0 * scale_factor)
                    } else if is_focused {
                        ([0.30, 0.78, 0.88, 0.90], 2.0 * scale_factor)
                    } else {
                        ([0.20, 0.25, 0.32, 0.80], 1.0 * scale_factor)
                    };
                    let outer = Rect::new(
                        prect.x - bw,
                        prect.y - bw,
                        prect.w + bw * 2.0,
                        prect.h + bw * 2.0,
                    );
                    self.push_border(rects, outer, bw, bcolor);
                }
                continue;
            };
            let snap = &cached.snapshot;
            let (cw, ch, fs_px) = (cached.cell_w, cached.cell_h, cached.font_size_px);

            // ペイン背景
            self.push_rect(rects, prect, snap.default_bg);
            let pane_content_start = rects.len();

            // セル背景・ブロック要素・罫線文字
            for row in &snap.rows {
                for bg in &row.cell_bgs {
                    let x = prect.x + (bg.col as f32) * cw;
                    let y = prect.y + (bg.row as f32) * ch;
                    self.push_rect(rects, Rect::new(x, y, cw, ch), bg.color);
                }
            }

            // Cmd ホバー中 URL の下線ハイライト
            if let Some(hover) = overlays.hovered_url
                && hover.pane_id == pid
            {
                let ux = prect.x + (hover.start_col as f32) * cw;
                let uy = prect.y + ((hover.row + 1) as f32) * ch - (1.5 * scale_factor).max(1.5);
                let uw = ((hover.end_col - hover.start_col + 1) as f32) * cw;
                self.push_rect(
                    rects,
                    Rect::new(
                        ux,
                        uy,
                        uw.min((prect.right() - ux).max(0.0)),
                        (1.5 * scale_factor).max(1.5),
                    ),
                    [0.40, 0.76, 0.98, 0.95],
                );
            }

            // ペイン内検索マッチのハイライト
            if let Some(ref sh) = overlays.search_highlights
                && sh.pane_id == pid
            {
                for &(row, c0, c1, is_current) in &sh.matches {
                    if c1 >= c0 {
                        let sx = prect.x + (c0 as f32) * cw;
                        let sy = prect.y + (row as f32) * ch;
                        let sw = ((c1 - c0 + 1) as f32) * cw;
                        let color = if is_current {
                            [0.95, 0.52, 0.16, 0.65]
                        } else {
                            [0.85, 0.72, 0.20, 0.30]
                        };
                        self.push_rect(
                            rects,
                            Rect::new(sx, sy, sw.min((prect.right() - sx).max(0.0)), ch),
                            color,
                        );
                    }
                }
            }

            // マウス選択範囲のハイライト
            if let Some(sel) = overlays.selection
                && sel.pane_id == pid
            {
                let ((sc, sr), (ec, er)) = if (sel.start.1, sel.start.0) <= (sel.end.1, sel.end.0) {
                    (sel.start, sel.end)
                } else {
                    (sel.end, sel.start)
                };
                let max_cols = (prect.w / cw).floor().max(1.0) as u16;
                for row in sr..=er {
                    let c0 = if row == sr { sc } else { 0 };
                    let c1 = if row == er {
                        ec
                    } else {
                        max_cols.saturating_sub(1)
                    };
                    if c1 >= c0 {
                        let sx = prect.x + (c0 as f32) * cw;
                        let sy = prect.y + (row as f32) * ch;
                        let sw = ((c1 - c0 + 1) as f32) * cw;
                        self.push_rect(
                            rects,
                            Rect::new(sx, sy, sw.min(prect.right() - sx), ch),
                            [0.25, 0.48, 0.78, 0.45],
                        );
                    }
                }
            }

            for row in &snap.rows {
                for g in &row.box_glyphs {
                    let x = prect.x + (g.col as f32) * cw;
                    let y = prect.y + (g.row as f32) * ch;
                    self.push_box_or_block(rects, x, y, cw, ch, scale_factor, g.ch, g.color);
                }
            }

            // カーソルと IME（visible == false の TUI でも位置と Preedit は表示する）
            if let Some(cur) = snap.cursor {
                let x = prect.x + (cur.x as f32) * cw;
                let y = prect.y + (cur.y as f32) * ch;

                if is_focused {
                    // IME 候補ウィンドウがペイン外へはみ出さないよう prect 内に収める
                    let cx0 = x.clamp(prect.x, prect.right());
                    let cy0 = y.clamp(prect.y, prect.bottom());
                    let cx1 = (x + cw).clamp(prect.x, prect.right());
                    let cy1 = (y + ch).clamp(prect.y, prect.bottom());
                    cursor_area = Some((cx0, cy0, (cx1 - cx0).max(1.0), (cy1 - cy0).max(1.0)));
                    ime_pane_rect = Some(prect);
                    ime_cell_w = cw;
                    ime_wide_pad_x = ((cw * 2.0 - fs_px) * 0.5).max(0.0);
                    if cur.visible {
                        let cursor_rect = match cur.style {
                            CursorVisualStyle::Bar => {
                                Rect::new(x, y, (2.0 * scale_factor).max(2.0), ch)
                            }
                            CursorVisualStyle::Underline => Rect::new(
                                x,
                                y + ch - (2.5 * scale_factor).max(2.0),
                                cw,
                                (2.5 * scale_factor).max(2.0),
                            ),
                            _ => Rect::new(x, y, cw, ch),
                        };
                        self.push_rect(
                            rects,
                            cursor_rect,
                            [cur.color[0], cur.color[1], cur.color[2], 0.72],
                        );
                    }

                    // IME変換中（Preedit）
                    if !overlays.ime_preedit.is_empty() {
                        if self.cached_ime_preedit != overlays.ime_preedit {
                            let metrics = Metrics::new(fs_px, ch);
                            let ascii_attrs = Attrs::new()
                                .family(Family::Name(&self.font_family))
                                .color(Color::rgb(0xff, 0xff, 0xff));
                            let ja_attrs = Attrs::new()
                                .family(Family::Name("Hiragino Sans"))
                                .color(Color::rgb(0xff, 0xff, 0xff));
                            self.ime_preedit_spans.clear();
                            let mut col_off: u16 = 0;
                            for ch_char in overlays.ime_preedit.chars() {
                                let is_wide = is_wide_char(ch_char);
                                let mut buf = Buffer::new(&mut self.font_system, metrics);
                                buf.set_wrap(Wrap::None);
                                buf.set_size(Some(cw * 3.0), Some(ch));
                                let s = ch_char.to_string();
                                let (attrs, shaping) = if ch_char.is_ascii() {
                                    (&ascii_attrs, Shaping::Basic)
                                } else {
                                    (&ja_attrs, Shaping::Advanced)
                                };
                                buf.set_text(&s, attrs, shaping, None);
                                buf.shape_until_scroll(&mut self.font_system, false);
                                self.ime_preedit_spans.push((col_off, is_wide, buf));
                                col_off = col_off.saturating_add(if is_wide { 2 } else { 1 });
                            }
                            self.cached_ime_preedit = overlays.ime_preedit.to_string();
                        }
                        let total_cols: u16 = self
                            .ime_preedit_spans
                            .last()
                            .map(|(col, is_wide, _)| col + if *is_wide { 2 } else { 1 })
                            .unwrap_or(1);
                        let preedit_w = ((total_cols as f32) * cw).min((prect.right() - x).max(cw));
                        ime_occlude = Some((pid, cur.y as usize, x, x + preedit_w));
                        self.push_rect(
                            rects,
                            Rect::new(x, y, preedit_w, ch),
                            [0.18, 0.24, 0.34, 0.96],
                        );
                        let ul_h = (2.0 * scale_factor).max(2.0);
                        self.push_rect(
                            rects,
                            Rect::new(x, y + ch - ul_h, preedit_w, ul_h),
                            [0.45, 0.78, 0.98, 1.0],
                        );
                    }
                } else if cur.visible {
                    self.push_border(
                        rects,
                        Rect::new(x, y, cw, ch),
                        1.0 * scale_factor,
                        [cur.color[0], cur.color[1], cur.color[2], 0.45],
                    );
                }
            }

            // セル背景・罫線・カーソル等がペイン矩形からはみ出さないようクリップする
            clip_rect_instances(rects, pane_content_start, prect);

            if multi_pane {
                let (bcolor, bw) = if is_focused && is_minimized {
                    ([0.65, 0.58, 0.96, 0.95], 1.5 * scale_factor)
                } else if is_focused {
                    ([0.36, 0.68, 0.96, 0.85], 1.5 * scale_factor)
                } else {
                    ([0.20, 0.23, 0.29, 0.80], 1.0 * scale_factor)
                };
                self.push_border(rects, prect, bw, bcolor);
            }
        }
        self.vertical_label_textures
            .retain(|id, _| collapsed_ids.contains(id));
        MainPaneBuildResult {
            cursor_area,
            ime_occlude,
            ime_pane_rect,
            ime_cell_w,
            ime_wide_pad_x,
            collapsed_ids,
            collapsed_labels,
            overlay_pane,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_main_pane_text_areas<'a>(
    pane_cache: &'a std::collections::HashMap<PaneId, CachedPaneVisual>,
    ime_preedit_spans: &'a [(u16, bool, Buffer)],
    layout: &AppLayout,
    active_pane_rects: &[(PaneId, Rect)],
    overlays: &RenderOverlays<'_>,
    main_res: &'a MainPaneBuildResult,
    text_areas: &mut Vec<TextArea<'a>>,
) {
    let cursor_area = main_res.cursor_area;
    let ime_occlude = main_res.ime_occlude;

    for &(pid, prect) in active_pane_rects {
        if main_res.collapsed_ids.contains(&pid) {
            continue;
        }
        let Some(cached) = pane_cache.get(&pid) else {
            continue;
        };
        let visible_rect = match main_res.overlay_pane {
            Some((ov_id, ov_rect)) if ov_id != pid => {
                let Some(clipped) = subtract_overlay_from_rect(prect, ov_rect) else {
                    continue;
                };
                clipped
            }
            _ => prect,
        };
        let (cell_w, cell_h) = (cached.cell_w, cached.cell_h);
        let wide_pad_x = ((cell_w * 2.0 - cached.font_size_px) * 0.5).max(0.0);
        let pane_bounds = safe_bounds(
            visible_rect.x,
            visible_rect.y,
            visible_rect.right(),
            visible_rect.bottom(),
        );

        for (row_i, row_spans) in cached.row_spans.iter().enumerate() {
            let top = prect.y + (row_i as f32) * cell_h;
            for span in row_spans {
                let left = prect.x
                    + (span.start_col as f32) * cell_w
                    + if span.is_wide { wide_pad_x } else { 0.0 };

                if let Some((ime_pid, ime_row, occ_left, occ_right)) = ime_occlude
                    && ime_pid == pid
                    && row_i == ime_row
                {
                    let left_clip = safe_bounds(
                        prect.x,
                        prect.y,
                        occ_left.min(prect.right()),
                        prect.bottom(),
                    );
                    if left_clip.right > left_clip.left && left < occ_left {
                        text_areas.push(TextArea {
                            buffer: &span.buffer,
                            left,
                            top,
                            scale: 1.0,
                            bounds: left_clip,
                            default_color: Color::rgb(0xd8, 0xde, 0xe9),
                            custom_glyphs: &[],
                        });
                    }
                    let right_clip = safe_bounds(
                        occ_right.max(prect.x),
                        prect.y,
                        prect.right(),
                        prect.bottom(),
                    );
                    if right_clip.right > right_clip.left {
                        text_areas.push(TextArea {
                            buffer: &span.buffer,
                            left,
                            top,
                            scale: 1.0,
                            bounds: right_clip,
                            default_color: Color::rgb(0xd8, 0xde, 0xe9),
                            custom_glyphs: &[],
                        });
                    }
                    continue;
                }

                text_areas.push(TextArea {
                    buffer: &span.buffer,
                    left,
                    top,
                    scale: 1.0,
                    bounds: pane_bounds,
                    default_color: Color::rgb(0xd8, 0xde, 0xe9),
                    custom_glyphs: &[],
                });
            }
        }
    }

    // 折りたたみペインバーのラベル
    for (left, top, bar_rect, buf) in &main_res.collapsed_labels {
        let bounds = safe_bounds(bar_rect.x, bar_rect.y, bar_rect.right(), bar_rect.bottom());
        text_areas.push(TextArea {
            buffer: buf,
            left: *left,
            top: *top,
            scale: 1.0,
            bounds,
            default_color: Color::rgb(0x9a, 0xa5, 0xba),
            custom_glyphs: &[],
        });
    }

    // IME変換中テキスト（Preedit）
    if !overlays.ime_preedit.is_empty()
        && let Some((cx, cy, _, _)) = cursor_area
    {
        let ime_rect = main_res.ime_pane_rect.unwrap_or(layout.main_inner_rect);
        let ime_bounds = safe_bounds(ime_rect.x, ime_rect.y, ime_rect.right(), ime_rect.bottom());
        let cell_w = main_res.ime_cell_w;
        for (col_off, is_wide, buf) in ime_preedit_spans {
            let left = cx
                + (*col_off as f32) * cell_w
                + if *is_wide {
                    main_res.ime_wide_pad_x
                } else {
                    0.0
                };
            text_areas.push(TextArea {
                buffer: buf,
                left,
                top: cy,
                scale: 1.0,
                bounds: ime_bounds,
                default_color: Color::rgb(0xff, 0xff, 0xff),
                custom_glyphs: &[],
            });
        }
    }
}
