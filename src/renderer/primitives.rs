use bytemuck::{Pod, Zeroable};
use glyphon::{Attrs, Buffer, Color, Family, FontSystem, Metrics, Shaping, TextBounds, Weight};

use crate::layout::Rect;

use super::Renderer;

pub(super) const RECT_SHADER: &str = r#"
struct Uniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

struct VertexInput {
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect_pos: vec2<f32>,
    @location(1) rect_size: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let corner = corners[in.vertex_index];
    let px = in.rect_pos + corner * in.rect_size;
    let ndc_x = (px.x / uniforms.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / uniforms.screen_size.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}
"#;

pub(super) const IMAGE_SHADER: &str = r#"
struct Uniforms {
    screen_size: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> uniforms: Uniforms;

@group(1) @binding(0)
var img_tex: texture_2d<f32>;

@group(1) @binding(1)
var img_sampler: sampler;

struct VertexInput {
    @builtin(vertex_index) vertex_index: u32,
    @location(0) rect_pos: vec2<f32>,
    @location(1) rect_size: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let corner = corners[in.vertex_index];
    let px = in.rect_pos + corner * in.rect_size;
    let ndc_x = (px.x / uniforms.screen_size.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / uniforms.screen_size.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(img_tex, img_sampler, in.uv);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ScreenUniforms {
    pub(super) screen_size: [f32; 2],
    pub(super) _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct RectInstance {
    pub(super) pos: [f32; 2],
    pub(super) size: [f32; 2],
    pub(super) color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ImageInstance {
    pub(super) pos: [f32; 2],
    pub(super) size: [f32; 2],
}

impl Renderer {
    pub(super) fn push_rect(&self, rects: &mut Vec<RectInstance>, rect: Rect, color: [f32; 4]) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let color = if self.is_srgb {
            [
                srgb_to_linear(color[0]),
                srgb_to_linear(color[1]),
                srgb_to_linear(color[2]),
                color[3],
            ]
        } else {
            color
        };
        rects.push(RectInstance {
            pos: [rect.x, rect.y],
            size: [rect.w, rect.h],
            color,
        });
    }

    /// ステータスバー右端付近に Wi-Fi 4本電波バーを描画する
    pub(super) fn push_wifi_icon(
        &self,
        rects: &mut Vec<RectInstance>,
        x: f32,
        y: f32,
        h: f32,
        scale: f32,
        wifi: crate::macos::WifiStatus,
    ) {
        let s = scale.max(1.0);
        let bar_w = (2.2 * s).max(2.0);
        let bar_gap = (1.5 * s).max(1.0);
        let bottom = y + h - 4.0 * s;
        let heights = [3.0 * s, 5.5 * s, 8.0 * s, 10.5 * s];

        let (active_bars, lit_color, dim_color) = match wifi {
            crate::macos::WifiStatus::Connected { bars, .. } => {
                let lit = if bars <= 1 {
                    [0.94, 0.72, 0.25, 1.0]
                } else {
                    [0.42, 0.84, 0.68, 1.0]
                };
                (bars, lit, [0.24, 0.27, 0.34, 1.0])
            }
            crate::macos::WifiStatus::Disconnected => {
                (0, [0.85, 0.35, 0.35, 1.0], [0.55, 0.25, 0.27, 0.85])
            }
        };

        for (i, bh) in heights.iter().enumerate() {
            let bx = x + (i as f32) * (bar_w + bar_gap);
            let color = if (i as u8) < active_bars {
                lit_color
            } else {
                dim_color
            };
            self.push_rect(rects, Rect::new(bx, bottom - *bh, bar_w, *bh), color);
        }
    }

    /// ブラウザヘッダ右端に音声再生中のスピーカーマークを描画する
    pub(super) fn push_speaker_icon(
        &self,
        rects: &mut Vec<RectInstance>,
        header: Rect,
        scale: f32,
    ) {
        let s = scale.max(1.0);
        let cy = header.y + header.h * 0.5;
        let rx = header.right() - 18.0 * s;
        self.push_speaker_icon_at(rects, rx, cy, scale);
    }

    pub(super) fn push_speaker_icon_at(
        &self,
        rects: &mut Vec<RectInstance>,
        rx: f32,
        cy: f32,
        scale: f32,
    ) {
        let color = [0.34, 0.88, 0.94, 1.0];
        let s = scale.max(1.0);

        // スピーカー本体（左の小さな箱＋広がるコーン）
        self.push_rect(rects, Rect::new(rx, cy - 2.0 * s, 2.5 * s, 4.0 * s), color);
        self.push_rect(
            rects,
            Rect::new(rx + 2.5 * s, cy - 3.5 * s, 2.0 * s, 7.0 * s),
            color,
        );
        self.push_rect(
            rects,
            Rect::new(rx + 4.5 * s, cy - 5.0 * s, 2.0 * s, 10.0 * s),
            color,
        );

        // 音波バー（内・外）
        let wave_w = (1.5 * s).max(1.5);
        self.push_rect(
            rects,
            Rect::new(rx + 8.5 * s, cy - 2.5 * s, wave_w, 5.0 * s),
            color,
        );
        self.push_rect(
            rects,
            Rect::new(rx + 11.5 * s, cy - 4.5 * s, wave_w, 9.0 * s),
            color,
        );
    }

    /// タイマー左隣の砂時計アイコン（稼働中は中央から砂粒がさらさら落ちるアニメーション）
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_hourglass_icon(
        &self,
        rects: &mut Vec<RectInstance>,
        rect: Rect,
        scale: f32,
        progress: f32,
        is_running: bool,
        is_finished: bool,
        anim_tick: u32,
    ) {
        let s = scale.max(1.0);
        let w = 10.0 * s;
        let h = 13.0 * s;
        let x0 = rect.x + (rect.w - w) * 0.5;
        let y0 = rect.y + (rect.h - h) * 0.5;
        let cx = x0 + w * 0.5;

        let frame_color = if is_finished {
            [0.95, 0.42, 0.30, 1.0]
        } else if is_running {
            [0.72, 0.80, 0.92, 1.0]
        } else {
            [0.44, 0.50, 0.62, 0.9]
        };
        let sand_color = if is_finished {
            [0.95, 0.42, 0.30, 1.0]
        } else if is_running {
            [0.95, 0.80, 0.38, 1.0]
        } else {
            [0.48, 0.54, 0.66, 0.7]
        };

        let cap_h = (1.5 * s).max(1.0);
        let wall = (1.1 * s).max(1.0);
        // 上下のフタ
        self.push_rect(rects, Rect::new(x0, y0, w, cap_h), frame_color);
        self.push_rect(rects, Rect::new(x0, y0 + h - cap_h, w, cap_h), frame_color);

        // ガラス側壁（上・下をくびれへ絞る4段のドット）
        let top_y = y0 + cap_h;
        let bot_y = y0 + h - cap_h;
        let mid_y = y0 + h * 0.5;
        let half_h = (mid_y - top_y).max(1.0);
        for step in 0..4 {
            let t = (step as f32) / 4.0;
            let seg_h = (half_h / 4.0).ceil();
            let inset = t * (w * 0.34);
            // 上半分（上からくびれへ）
            let uy = top_y + t * half_h;
            self.push_rect(rects, Rect::new(x0 + inset, uy, wall, seg_h), frame_color);
            self.push_rect(
                rects,
                Rect::new(x0 + w - inset - wall, uy, wall, seg_h),
                frame_color,
            );
            // 下半分（くびれから下へ）
            let ly = mid_y + (1.0 - t - 0.25) * half_h;
            self.push_rect(rects, Rect::new(x0 + inset, ly, wall, seg_h), frame_color);
            self.push_rect(
                rects,
                Rect::new(x0 + w - inset - wall, ly, wall, seg_h),
                frame_color,
            );
        }

        // 上の砂（残り割合 progress に応じて減る）
        let p = if is_finished {
            0.0
        } else if is_running {
            progress.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let top_sand_h = (half_h - 1.0 * s) * p;
        if top_sand_h >= 1.0 {
            let layers = 3;
            for l in 0..layers {
                let frac = (l as f32 + 0.5) / (layers as f32);
                let y = mid_y - top_sand_h * frac;
                let lw = ((w - wall * 2.4) * (0.25 + 0.65 * (mid_y - y) / half_h)).max(1.5 * s);
                self.push_rect(
                    rects,
                    Rect::new(cx - lw * 0.5, y, lw, (top_sand_h / layers as f32).ceil()),
                    sand_color,
                );
            }
        }

        // 下の砂（経過割合 1.0 - p に応じて積もる）
        let bot_fill = if is_finished {
            1.0
        } else if is_running {
            (1.0 - p).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let bot_sand_h = (half_h - 1.0 * s) * bot_fill;
        if bot_sand_h >= 1.0 {
            let layers = 3;
            for l in 0..layers {
                let frac = (l as f32 + 1.0) / (layers as f32);
                let y = bot_y - bot_sand_h * frac;
                let lw = ((w - wall * 2.4) * (0.25 + 0.65 * (y - mid_y) / half_h)).max(1.5 * s);
                self.push_rect(
                    rects,
                    Rect::new(cx - lw * 0.5, y, lw, (bot_sand_h / layers as f32).ceil()),
                    sand_color,
                );
            }
        }

        // 稼働中のみ：くびれから下の砂山へさらさら落ちる砂粒アニメーション
        if is_running && !is_finished {
            let grain = (1.3 * s).max(1.0);
            let stream_top = mid_y - 0.5 * s;
            let stream_bot = (bot_y - bot_sand_h).max(mid_y + 1.0 * s);
            let span = (stream_bot - stream_top).max(1.0);
            let phase = (anim_tick % 4) as f32 / 4.0;
            for k in 0..2 {
                let pos = (phase + (k as f32) * 0.5) % 1.0;
                let gy = stream_top + pos * span;
                self.push_rect(
                    rects,
                    Rect::new(cx - grain * 0.5, gy, grain, grain),
                    sand_color,
                );
            }
        }
    }

    pub(super) fn push_border(
        &self,
        rects: &mut Vec<RectInstance>,
        rect: Rect,
        w: f32,
        color: [f32; 4],
    ) {
        self.push_rect(rects, Rect::new(rect.x, rect.y, rect.w, w), color);
        self.push_rect(
            rects,
            Rect::new(rect.x, rect.bottom() - w, rect.w, w),
            color,
        );
        self.push_rect(rects, Rect::new(rect.x, rect.y, w, rect.h), color);
        self.push_rect(rects, Rect::new(rect.right() - w, rect.y, w, rect.h), color);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_box_or_block(
        &self,
        rects: &mut Vec<RectInstance>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        scale: f32,
        ch: char,
        color: [f32; 4],
    ) {
        let thin = (1.0 * scale).round().max(1.0);
        let thick = (2.0 * scale).round().max(2.0);
        let cx = x + (w - thin) * 0.5;
        let cy = y + (h - thin) * 0.5;

        match ch {
            '\u{2588}' => self.push_rect(rects, Rect::new(x, y, w, h), color),
            '\u{2580}' => self.push_rect(rects, Rect::new(x, y, w, h * 0.5), color),
            '\u{2581}'..='\u{2587}' => {
                let frac = ((ch as u32) - 0x2580) as f32 / 8.0;
                let bh = h * frac;
                self.push_rect(rects, Rect::new(x, y + h - bh, w, bh), color);
            }
            '\u{2589}'..='\u{258F}' => {
                let frac = (0x2590 - (ch as u32)) as f32 / 8.0;
                self.push_rect(rects, Rect::new(x, y, w * frac, h), color);
            }
            '\u{2590}' => self.push_rect(rects, Rect::new(x + w * 0.5, y, w * 0.5, h), color),
            '\u{2591}' => self.push_rect(
                rects,
                Rect::new(x, y, w, h),
                [color[0], color[1], color[2], color[3] * 0.25],
            ),
            '\u{2592}' => self.push_rect(
                rects,
                Rect::new(x, y, w, h),
                [color[0], color[1], color[2], color[3] * 0.50],
            ),
            '\u{2593}' => self.push_rect(
                rects,
                Rect::new(x, y, w, h),
                [color[0], color[1], color[2], color[3] * 0.75],
            ),
            '\u{2594}' => self.push_rect(rects, Rect::new(x, y, w, h / 8.0), color),
            '\u{2595}' => {
                let bw = w / 8.0;
                self.push_rect(rects, Rect::new(x + w - bw, y, bw, h), color);
            }

            '\u{2504}' | '\u{2505}' | '\u{2508}' | '\u{2509}' | '\u{254C}' | '\u{254D}' => {
                let (count, stroke) = match ch {
                    '\u{2504}' => (3usize, thin),
                    '\u{2505}' => (3usize, thick),
                    '\u{2508}' => (4usize, thin),
                    '\u{2509}' => (4usize, thick),
                    '\u{254C}' => (2usize, thin),
                    _ => (2usize, thick),
                };
                let step = w / count as f32;
                let seg = (step * 0.6).max(1.0);
                let py = y + (h - stroke) * 0.5;
                for i in 0..count {
                    let px = x + step * i as f32;
                    self.push_rect(rects, Rect::new(px, py, seg.min(x + w - px), stroke), color);
                }
            }
            '\u{2506}' | '\u{2507}' | '\u{250A}' | '\u{250B}' | '\u{254E}' | '\u{254F}' => {
                let (count, stroke) = match ch {
                    '\u{2506}' => (3usize, thin),
                    '\u{2507}' => (3usize, thick),
                    '\u{250A}' => (4usize, thin),
                    '\u{250B}' => (4usize, thick),
                    '\u{254E}' => (2usize, thin),
                    _ => (2usize, thick),
                };
                let step = h / count as f32;
                let seg = (step * 0.6).max(1.0);
                let px = x + (w - stroke) * 0.5;
                for i in 0..count {
                    let py = y + step * i as f32;
                    self.push_rect(rects, Rect::new(px, py, stroke, seg.min(y + h - py)), color);
                }
            }

            _ => {
                if let Some((left, right, up, down)) = box_drawing_arms(ch) {
                    self.push_box_drawing_arms(
                        rects, x, y, w, h, thin, thick, cx, cy, left, right, up, down, color,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_box_drawing_arms(
        &self,
        rects: &mut Vec<RectInstance>,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thin: f32,
        thick: f32,
        cx: f32,
        cy: f32,
        left: BoxLine,
        right: BoxLine,
        up: BoxLine,
        down: BoxLine,
        color: [f32; 4],
    ) {
        use BoxLine::{Double, Heavy, Light, None as NoLine};

        let dx = thin.min((w - thin) * 0.5).max(0.0);
        let dy = thin.min((h - thin) * 0.5).max(0.0);
        let x_l = cx - dx;
        let x_r = cx + dx;
        let y_t = cy - dy;
        let y_b = cy + dy;

        let v_w = if up == Heavy || down == Heavy {
            thick
        } else {
            thin
        };
        let v_x = x + (w - v_w) * 0.5;
        let h_h = if left == Heavy || right == Heavy {
            thick
        } else {
            thin
        };
        let h_y = y + (h - h_h) * 0.5;

        let push_h = |rects: &mut Vec<RectInstance>, x0: f32, x1: f32, yy: f32, hh: f32| {
            if x1 > x0 {
                self.push_rect(rects, Rect::new(x0, yy, x1 - x0, hh), color);
            }
        };
        let push_v = |rects: &mut Vec<RectInstance>, xx: f32, ww: f32, y0: f32, y1: f32| {
            if y1 > y0 {
                self.push_rect(rects, Rect::new(xx, y0, ww, y1 - y0), color);
            }
        };

        // 左腕
        match left {
            NoLine => {}
            Light | Heavy => {
                let hh = if left == Heavy { thick } else { thin };
                let yy = y + (h - hh) * 0.5;
                let end = if (up == Double || down == Double) && right == NoLine {
                    x_l + thin
                } else {
                    v_x + v_w
                };
                push_h(rects, x, end, yy, hh);
            }
            Double => {
                let end_t = if up == Double {
                    x_l + thin
                } else if down == Double && right == NoLine {
                    x_r + thin
                } else if right == Double {
                    cx + thin * 0.5
                } else {
                    v_x + v_w
                };
                let end_b = if down == Double {
                    x_l + thin
                } else if up == Double && right == NoLine {
                    x_r + thin
                } else if right == Double {
                    cx + thin * 0.5
                } else {
                    v_x + v_w
                };
                push_h(rects, x, end_t, y_t, thin);
                push_h(rects, x, end_b, y_b, thin);
            }
        }

        // 右腕
        match right {
            NoLine => {}
            Light | Heavy => {
                let hh = if right == Heavy { thick } else { thin };
                let yy = y + (h - hh) * 0.5;
                let start = if (up == Double || down == Double) && left == NoLine {
                    x_r
                } else {
                    v_x
                };
                push_h(rects, start, x + w, yy, hh);
            }
            Double => {
                let start_t = if up == Double {
                    x_r
                } else if down == Double && left == NoLine {
                    x_l
                } else if left == Double {
                    cx
                } else {
                    v_x
                };
                let start_b = if down == Double {
                    x_r
                } else if up == Double && left == NoLine {
                    x_l
                } else if left == Double {
                    cx
                } else {
                    v_x
                };
                push_h(rects, start_t, x + w, y_t, thin);
                push_h(rects, start_b, x + w, y_b, thin);
            }
        }

        // 上腕
        match up {
            NoLine => {}
            Light | Heavy => {
                let ww = if up == Heavy { thick } else { thin };
                let xx = x + (w - ww) * 0.5;
                let end = if (left == Double || right == Double) && down == NoLine {
                    y_t + thin
                } else {
                    h_y + h_h
                };
                push_v(rects, xx, ww, y, end);
            }
            Double => {
                let end_l = if left == Double {
                    y_t + thin
                } else if right == Double && down == NoLine {
                    y_b + thin
                } else if down == Double {
                    cy + thin * 0.5
                } else {
                    h_y + h_h
                };
                let end_r = if right == Double {
                    y_t + thin
                } else if left == Double && down == NoLine {
                    y_b + thin
                } else if down == Double {
                    cy + thin * 0.5
                } else {
                    h_y + h_h
                };
                push_v(rects, x_l, thin, y, end_l);
                push_v(rects, x_r, thin, y, end_r);
            }
        }

        // 下腕
        match down {
            NoLine => {}
            Light | Heavy => {
                let ww = if down == Heavy { thick } else { thin };
                let xx = x + (w - ww) * 0.5;
                let start = if (left == Double || right == Double) && up == NoLine {
                    y_b
                } else {
                    h_y
                };
                push_v(rects, xx, ww, start, y + h);
            }
            Double => {
                let start_l = if left == Double {
                    y_b
                } else if right == Double && up == NoLine {
                    y_t
                } else if up == Double {
                    cy
                } else {
                    h_y
                };
                let start_r = if right == Double {
                    y_b
                } else if left == Double && up == NoLine {
                    y_t
                } else if up == Double {
                    cy
                } else {
                    h_y
                };
                push_v(rects, x_l, thin, start_l, y + h);
                push_v(rects, x_r, thin, start_r, y + h);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BoxLine {
    None,
    Light,
    Heavy,
    Double,
}

/// Unicode Box Drawing（直交罫線）を `(left, right, up, down)` の線種へ変換する
fn box_drawing_arms(ch: char) -> Option<(BoxLine, BoxLine, BoxLine, BoxLine)> {
    use BoxLine::{Double as D, Heavy as H, Light as L, None as N};
    let arms = match ch {
        '\u{2500}' => (L, L, N, N),
        '\u{2501}' => (H, H, N, N),
        '\u{2502}' => (N, N, L, L),
        '\u{2503}' => (N, N, H, H),
        '\u{250C}' | '\u{256D}' => (N, L, N, L),
        '\u{250D}' => (N, H, N, L),
        '\u{250E}' => (N, L, N, H),
        '\u{250F}' => (N, H, N, H),
        '\u{2510}' | '\u{256E}' => (L, N, N, L),
        '\u{2511}' => (H, N, N, L),
        '\u{2512}' => (L, N, N, H),
        '\u{2513}' => (H, N, N, H),
        '\u{2514}' | '\u{2570}' => (N, L, L, N),
        '\u{2515}' => (N, H, L, N),
        '\u{2516}' => (N, L, H, N),
        '\u{2517}' => (N, H, H, N),
        '\u{2518}' | '\u{256F}' => (L, N, L, N),
        '\u{2519}' => (H, N, L, N),
        '\u{251A}' => (L, N, H, N),
        '\u{251B}' => (H, N, H, N),
        '\u{251C}' => (N, L, L, L),
        '\u{251D}' => (N, H, L, L),
        '\u{251E}' => (N, L, H, L),
        '\u{251F}' => (N, L, L, H),
        '\u{2520}' => (N, L, H, H),
        '\u{2521}' => (N, H, H, L),
        '\u{2522}' => (N, H, L, H),
        '\u{2523}' => (N, H, H, H),
        '\u{2524}' => (L, N, L, L),
        '\u{2525}' => (H, N, L, L),
        '\u{2526}' => (L, N, H, L),
        '\u{2527}' => (L, N, L, H),
        '\u{2528}' => (L, N, H, H),
        '\u{2529}' => (H, N, H, L),
        '\u{252A}' => (H, N, L, H),
        '\u{252B}' => (H, N, H, H),
        '\u{252C}' => (L, L, N, L),
        '\u{252D}' => (H, L, N, L),
        '\u{252E}' => (L, H, N, L),
        '\u{252F}' => (H, H, N, L),
        '\u{2530}' => (L, L, N, H),
        '\u{2531}' => (H, L, N, H),
        '\u{2532}' => (L, H, N, H),
        '\u{2533}' => (H, H, N, H),
        '\u{2534}' => (L, L, L, N),
        '\u{2535}' => (H, L, L, N),
        '\u{2536}' => (L, H, L, N),
        '\u{2537}' => (H, H, L, N),
        '\u{2538}' => (L, L, H, N),
        '\u{2539}' => (H, L, H, N),
        '\u{253A}' => (L, H, H, N),
        '\u{253B}' => (H, H, H, N),
        '\u{253C}' => (L, L, L, L),
        '\u{253D}' => (H, L, L, L),
        '\u{253E}' => (L, H, L, L),
        '\u{253F}' => (H, H, L, L),
        '\u{2540}' => (L, L, H, L),
        '\u{2541}' => (L, L, L, H),
        '\u{2542}' => (L, L, H, H),
        '\u{2543}' => (H, L, H, L),
        '\u{2544}' => (L, H, H, L),
        '\u{2545}' => (H, L, L, H),
        '\u{2546}' => (L, H, L, H),
        '\u{2547}' => (H, H, H, L),
        '\u{2548}' => (H, H, L, H),
        '\u{2549}' => (H, L, H, H),
        '\u{254A}' => (L, H, H, H),
        '\u{254B}' => (H, H, H, H),
        '\u{2550}' => (D, D, N, N),
        '\u{2551}' => (N, N, D, D),
        '\u{2552}' => (N, D, N, L),
        '\u{2553}' => (N, L, N, D),
        '\u{2554}' => (N, D, N, D),
        '\u{2555}' => (D, N, N, L),
        '\u{2556}' => (L, N, N, D),
        '\u{2557}' => (D, N, N, D),
        '\u{2558}' => (N, D, L, N),
        '\u{2559}' => (N, L, D, N),
        '\u{255A}' => (N, D, D, N),
        '\u{255B}' => (D, N, L, N),
        '\u{255C}' => (L, N, D, N),
        '\u{255D}' => (D, N, D, N),
        '\u{255E}' => (N, D, L, L),
        '\u{255F}' => (N, L, D, D),
        '\u{2560}' => (N, D, D, D),
        '\u{2561}' => (D, N, L, L),
        '\u{2562}' => (L, N, D, D),
        '\u{2563}' => (D, N, D, D),
        '\u{2564}' => (D, D, N, L),
        '\u{2565}' => (L, L, N, D),
        '\u{2566}' => (D, D, N, D),
        '\u{2567}' => (D, D, L, N),
        '\u{2568}' => (L, L, D, N),
        '\u{2569}' => (D, D, D, N),
        '\u{256A}' => (D, D, L, L),
        '\u{256B}' => (L, L, D, D),
        '\u{256C}' => (D, D, D, D),
        '\u{2574}' => (L, N, N, N),
        '\u{2575}' => (N, N, L, N),
        '\u{2576}' => (N, L, N, N),
        '\u{2577}' => (N, N, N, L),
        '\u{2578}' => (H, N, N, N),
        '\u{2579}' => (N, N, H, N),
        '\u{257A}' => (N, H, N, N),
        '\u{257B}' => (N, N, N, H),
        '\u{257C}' => (L, H, N, N),
        '\u{257D}' => (N, N, L, H),
        '\u{257E}' => (H, L, N, N),
        '\u{257F}' => (N, N, H, L),
        _ => return None,
    };
    Some(arms)
}

pub(super) fn shorten_home_path(path: &std::path::Path) -> String {
    if let Some(home) = std::env::var_os("HOME") {
        let home_path = std::path::Path::new(&home);
        if let Ok(rel) = path.strip_prefix(home_path) {
            if rel.as_os_str().is_empty() {
                return "~".to_string();
            }
            return format!("~/{}", rel.display());
        }
    }
    path.display().to_string()
}

pub(super) fn is_wide_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3040..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x2FFFD
            | 0x30000..=0x3FFFD
    )
}

pub(super) fn safe_bounds(left: f32, top: f32, right: f32, bottom: f32) -> TextBounds {
    let l = left.round() as i32;
    let t = top.round() as i32;
    let r = (right.round() as i32).max(l);
    let b = (bottom.round() as i32).max(t);
    TextBounds {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

pub(super) fn build_help_spans(text: &str) -> Vec<(String, Attrs<'static>)> {
    let mut spans = Vec::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with('[') {
            spans.push((
                line.to_string(),
                Attrs::new()
                    .family(Family::Name("Menlo"))
                    .color(Color::rgb(0x5c, 0xad, 0xf5))
                    .weight(Weight::BOLD),
            ));
        } else if line.starts_with("  ") && line.len() > 19 {
            let split_at = line
                .char_indices()
                .nth(19)
                .map(|(idx, _)| idx)
                .unwrap_or(line.len());
            spans.push((
                line[..split_at].to_string(),
                Attrs::new()
                    .family(Family::Name("Menlo"))
                    .color(Color::rgb(0xf2, 0xd4, 0x6b))
                    .weight(Weight::BOLD),
            ));
            spans.push((
                line[split_at..].to_string(),
                Attrs::new()
                    .family(Family::Name("Menlo"))
                    .color(Color::rgb(0xd4, 0xdc, 0xea)),
            ));
        } else {
            spans.push((
                line.to_string(),
                Attrs::new()
                    .family(Family::Name("Menlo"))
                    .color(Color::rgb(0xd4, 0xdc, 0xea)),
            ));
        }
    }
    spans
}

pub(super) fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn measure_mono_cell(
    font_system: &mut FontSystem,
    font_family: &str,
    font_size: f32,
) -> (f32, f32) {
    let line_h = (font_size * 1.32).ceil();
    let metrics = Metrics::new(font_size, line_h);
    let mut buf = Buffer::new(font_system, metrics);
    buf.set_text(
        "MMMMMMMMMM",
        &Attrs::new().family(Family::Name(font_family)),
        Shaping::Basic,
        None,
    );
    buf.shape_until_scroll(font_system, false);

    let measured_w = buf
        .layout_runs()
        .next()
        .and_then(|run| run.glyphs.first().map(|g| g.w))
        .unwrap_or(font_size * 0.6);

    (measured_w.max(4.0), line_h)
}

#[cfg(test)]
mod tests {
    use super::{BoxLine, box_drawing_arms};
    use crate::terminal_pane::is_custom_box_or_block;

    #[test]
    fn test_box_drawing_coverage_and_double_lines() {
        let dashed = [
            '\u{2504}', '\u{2505}', '\u{2506}', '\u{2507}', '\u{2508}', '\u{2509}', '\u{250A}',
            '\u{250B}', '\u{254C}', '\u{254D}', '\u{254E}', '\u{254F}',
        ];
        for cp in 0x2500u32..=0x257Fu32 {
            let ch = char::from_u32(cp).unwrap();
            if matches!(ch, '\u{2571}' | '\u{2572}' | '\u{2573}') {
                assert!(
                    !is_custom_box_or_block(ch),
                    "diagonal {ch:?} should fall back to text"
                );
                continue;
            }
            assert!(
                is_custom_box_or_block(ch),
                "U+{cp:04X} ({ch}) must be custom-rendered"
            );
            if !dashed.contains(&ch) {
                assert!(
                    box_drawing_arms(ch).is_some(),
                    "U+{cp:04X} ({ch}) must have box_drawing_arms entry"
                );
            }
        }
        assert_eq!(
            box_drawing_arms('═'),
            Some((
                BoxLine::Double,
                BoxLine::Double,
                BoxLine::None,
                BoxLine::None
            ))
        );
        assert_eq!(
            box_drawing_arms('╞'),
            Some((
                BoxLine::None,
                BoxLine::Double,
                BoxLine::Light,
                BoxLine::Light
            ))
        );
        assert_eq!(
            box_drawing_arms('╪'),
            Some((
                BoxLine::Double,
                BoxLine::Double,
                BoxLine::Light,
                BoxLine::Light
            ))
        );
        assert_eq!(
            box_drawing_arms('╡'),
            Some((
                BoxLine::Double,
                BoxLine::None,
                BoxLine::Light,
                BoxLine::Light
            ))
        );
    }
}
