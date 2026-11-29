use glyphon::{Attrs, Buffer, Color, Family, Metrics, Shaping, Wrap};

use super::{CachedVerticalLabel, Renderer};
use crate::terminal_pane::PaneId;

impl Renderer {
    /// ブラウザサムネイルの RGBA 画像を GPU テクスチャへアップロードする
    pub fn update_browser_snapshot(
        &mut self,
        pane_id: PaneId,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        if width == 0 || height == 0 || rgba.len() < (width as usize * height as usize * 4) {
            return;
        }
        let write_pixels = |texture: &wgpu::Texture| {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        };

        // 同じ解像度の既存テクスチャがあれば再利用し、不要な GPU テクスチャ再確保を避ける
        if let Some((texture, _, cur_w, cur_h)) = self.browser_textures.get(&pane_id)
            && *cur_w == width
            && *cur_h == height
        {
            write_pixels(texture);
            return;
        }

        let tex_format = if self.is_srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("browser_thumb"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tex_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_pixels(&texture);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("browser_thumb_bg"),
            layout: &self.image_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });
        self.browser_textures
            .insert(pane_id, (texture, bind_group, width, height));
    }

    pub fn retain_browser_textures(&mut self, live_ids: &[PaneId]) {
        self.browser_textures.retain(|id, _| live_ids.contains(id));
    }

    /// 縦バー用の 90 度時計回り回転テキストを RGBA テクスチャへキャッシュ生成し `(width, height)` を返す
    pub(super) fn ensure_vertical_label_texture(
        &mut self,
        pane_id: PaneId,
        label: &str,
        font_size_px: f32,
        max_len_px: u32,
    ) -> Option<(u32, u32)> {
        if label.is_empty() || max_len_px < 4 {
            return None;
        }
        let fs_key = (font_size_px * 10.0).round() as u32;
        if let Some(cached) = self.vertical_label_textures.get(&pane_id)
            && cached.label == label
            && cached.font_size_key == fs_key
            && cached.max_len_px == max_len_px
        {
            return Some((cached.width, cached.height));
        }

        let lh = (font_size_px * 1.35).ceil().max(1.0);
        let mut buf = Buffer::new(&mut self.font_system, Metrics::new(font_size_px, lh));
        buf.set_wrap(Wrap::None);
        buf.set_size(Some(max_len_px as f32), Some(lh));
        let text_color = Color::rgb(0x9a, 0xa5, 0xba);
        let attrs = Attrs::new()
            .family(Family::Name("Hiragino Sans"))
            .color(text_color);
        buf.set_text(label, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut self.font_system, false);

        let text_w = buf
            .layout_runs()
            .next()
            .map(|r| r.line_w.ceil())
            .unwrap_or(0.0);
        let src_w = (text_w as u32).clamp(1, max_len_px);
        let src_h = (lh as u32).max(1);
        // 90度時計回り回転: (x, y) -> (src_h - 1 - y, x)
        let rot_w = src_h;
        let rot_h = src_w;
        let mut rgba = vec![0u8; (rot_w as usize) * (rot_h as usize) * 4];

        buf.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            text_color,
            |x, y, w, h, color| {
                let a = color.a();
                if a == 0 {
                    return;
                }
                for dy in 0..h as i32 {
                    let py = y + dy;
                    if py < 0 || py >= src_h as i32 {
                        continue;
                    }
                    for dx in 0..w as i32 {
                        let px = x + dx;
                        if px < 0 || px >= src_w as i32 {
                            continue;
                        }
                        let rx = (src_h - 1 - py as u32) as usize;
                        let ry = px as usize;
                        let idx = (ry * rot_w as usize + rx) * 4;
                        if a >= rgba[idx + 3] {
                            rgba[idx] = color.r();
                            rgba[idx + 1] = color.g();
                            rgba[idx + 2] = color.b();
                            rgba[idx + 3] = a;
                        }
                    }
                }
            },
        );

        let write_pixels = |texture: &wgpu::Texture| {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(rot_w * 4),
                    rows_per_image: Some(rot_h),
                },
                wgpu::Extent3d {
                    width: rot_w,
                    height: rot_h,
                    depth_or_array_layers: 1,
                },
            );
        };

        if let Some(cached) = self.vertical_label_textures.get_mut(&pane_id)
            && cached.width == rot_w
            && cached.height == rot_h
        {
            write_pixels(&cached.texture);
            cached.label = label.to_string();
            cached.font_size_key = fs_key;
            cached.max_len_px = max_len_px;
            return Some((rot_w, rot_h));
        }

        let tex_format = if self.is_srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vertical_pane_label"),
            size: wgpu::Extent3d {
                width: rot_w,
                height: rot_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: tex_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        write_pixels(&texture);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vertical_pane_label_bg"),
            layout: &self.image_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });
        self.vertical_label_textures.insert(
            pane_id,
            CachedVerticalLabel {
                label: label.to_string(),
                font_size_key: fs_key,
                max_len_px,
                texture,
                bind_group,
                width: rot_w,
                height: rot_h,
            },
        );
        Some((rot_w, rot_h))
    }
}
