use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use pngoo_rs::compressor::{self, DecodedImage, IndexedSettings, PreviewOutput};
use pngoo_rs::files::{format_delta, format_size};
use pngoo_rs::i18n::Texts;

const PREVIEW_DEBOUNCE: Duration = Duration::from_millis(80);

enum PreviewMsg {
    Ready {
        request_id: u64,
        result: Result<PreviewOutput, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewType {
    Original,
    Compressed,
    Ie6,
}

impl PreviewType {
    fn label(self, t: &Texts) -> &'static str {
        match self {
            Self::Original => t.preview_original,
            Self::Compressed => t.preview_compressed,
            Self::Ie6 => t.preview_ie6,
        }
    }
}

pub enum ModalOutcome {
    KeepOpen,
    Apply(IndexedSettings),
    Cancel,
}

pub struct ColourSettingsModal {
    file_name: String,
    settings: IndexedSettings,
    zoom: f64,
    preview_type: PreviewType,
    pan_offset: egui::Vec2,

    decoded: Arc<DecodedImage>,
    compressed_rgba: Option<Vec<u8>>,
    compressed_size: Option<usize>,
    preview_error: Option<String>,
    computing: bool,

    pending_quant: bool,
    last_quant_edit: Option<Instant>,

    request_id: u64,
    texture: Option<egui::TextureHandle>,
    texture_dirty: bool,
    preview_rx: Option<Receiver<PreviewMsg>>,
}

impl ColourSettingsModal {
    pub fn open(path: &Path, settings: IndexedSettings, oxipng_preset: u8) -> Result<Self, String> {
        let decoded = Arc::new(compressor::decode_image_file(path)?);
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();

        let mut modal = Self {
            file_name,
            settings,
            zoom: 1.0,
            preview_type: PreviewType::Compressed,
            pan_offset: egui::Vec2::ZERO,
            decoded,
            compressed_rgba: None,
            compressed_size: None,
            preview_error: None,
            computing: false,
            pending_quant: false,
            last_quant_edit: None,
            request_id: 0,
            texture: None,
            texture_dirty: true,
            preview_rx: None,
        };
        modal.trigger_preview(None, oxipng_preset);
        Ok(modal)
    }

    fn schedule_preview(&mut self) {
        self.pending_quant = true;
        self.last_quant_edit = Some(Instant::now());
    }

    fn trigger_preview(&mut self, ctx: Option<&egui::Context>, oxipng_preset: u8) {
        self.request_id += 1;
        let req_id = self.request_id;
        let decoded = Arc::clone(&self.decoded);
        let settings = self.settings;
        let (tx, rx) = mpsc::channel();
        self.preview_rx = Some(rx);
        self.computing = true;
        self.preview_error = None;
        let ctx_opt = ctx.cloned();

        thread::spawn(move || {
            let result = compressor::quantize_rgba_for_preview(
                &decoded.rgba,
                decoded.width,
                decoded.height,
                &settings,
                oxipng_preset,
            );
            let _ = tx.send(PreviewMsg::Ready {
                request_id: req_id,
                result,
            });
            if let Some(c) = ctx_opt {
                c.request_repaint();
            }
        });
    }

    fn poll_and_debounce(&mut self, ctx: &egui::Context, oxipng_preset: u8) {
        if self.pending_quant
            && let Some(t0) = self.last_quant_edit
        {
            if t0.elapsed() >= PREVIEW_DEBOUNCE {
                self.pending_quant = false;
                self.last_quant_edit = None;
                self.trigger_preview(Some(ctx), oxipng_preset);
            } else {
                ctx.request_repaint_after(PREVIEW_DEBOUNCE);
            }
        }

        let Some(rx) = &self.preview_rx else {
            return;
        };
        while let Ok(PreviewMsg::Ready { request_id, result }) = rx.try_recv() {
            if request_id == self.request_id {
                self.computing = false;
                match result {
                    Ok(out) => {
                        self.compressed_size = Some(out.compressed_png.len());
                        self.compressed_rgba = Some(out.compressed_rgba);
                        self.preview_error = None;
                        self.texture_dirty = true;
                    }
                    Err(err) => {
                        self.preview_error = Some(err);
                    }
                }
            }
        }
    }

    fn sync_texture(&mut self, ctx: &egui::Context) {
        if !self.texture_dirty {
            return;
        }
        let rgba: Cow<'_, [u8]> = match self.preview_type {
            PreviewType::Original => Cow::Borrowed(&self.decoded.rgba),
            PreviewType::Compressed => Cow::Borrowed(
                self.compressed_rgba
                    .as_deref()
                    .unwrap_or(&self.decoded.rgba),
            ),
            PreviewType::Ie6 => {
                let base = self
                    .compressed_rgba
                    .as_deref()
                    .unwrap_or(&self.decoded.rgba);
                Cow::Owned(compressor::make_ie6_rgba(base))
            }
        };

        let img = egui::ColorImage::from_rgba_unmultiplied(
            [self.decoded.width, self.decoded.height],
            &rgba,
        );
        self.texture =
            Some(ctx.load_texture("pngoo_preview_tex", img, egui::TextureOptions::NEAREST));
        self.texture_dirty = false;
    }

    fn paint_checkerboard(painter: &egui::Painter, rect: egui::Rect, pan: egui::Vec2) {
        painter.rect_filled(
            rect,
            egui::CornerRadius::ZERO,
            egui::Color32::from_gray(240),
        );

        let tile = 16.0_f32;
        let period = tile * 2.0;
        let px_off = (pan.x / 4.0).rem_euclid(period) - period;
        let py_off = (pan.y / 4.0).rem_euclid(period) - period;
        let checker_dark = egui::Color32::from_gray(208);

        let mut y = rect.top() + py_off;
        let mut row_idx = 0usize;
        while y < rect.bottom() {
            let mut x = rect.left() + px_off;
            let mut col_idx = 0usize;
            while x < rect.right() {
                if (row_idx + col_idx) % 2 == 1 {
                    let tile_rect =
                        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(tile, tile));
                    painter.rect_filled(tile_rect, egui::CornerRadius::ZERO, checker_dark);
                }
                x += tile;
                col_idx += 1;
            }
            y += tile;
            row_idx += 1;
        }
    }

    pub fn draw(&mut self, ctx: &egui::Context, t: &Texts, oxipng_preset: u8) -> ModalOutcome {
        self.poll_and_debounce(ctx, oxipng_preset);
        self.sync_texture(ctx);

        let mut keep_open = true;
        let mut apply_and_close = false;
        let mut cancel_and_close = false;

        egui::Window::new(format!("{} — {}", t.modal_title_prefix, self.file_name))
            .id(egui::Id::unique("colour_settings_modal"))
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(true)
            .default_size([790.0, 510.0])
            .min_size([560.0, 390.0])
            .show(ctx, |ui| {
                let avail = ui.available_size();
                let side_w = 225.0_f32;
                let canvas_w = (avail.x - side_w - 14.0).max(240.0);
                let canvas_h = (avail.y - 42.0).max(220.0);

                ui.horizontal_top(|ui| {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(canvas_w, canvas_h),
                        egui::Sense::click_and_drag(),
                    );

                    if response.dragged() {
                        self.pan_offset += response.drag_delta();
                    }

                    if response.hovered() {
                        let scroll_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
                        if scroll_y.abs() > 0.1 {
                            let factor = if scroll_y > 0.0 { 1.25 } else { 0.8 };
                            self.zoom = (self.zoom * factor).clamp(0.25, 16.0);
                        }
                    }

                    let painter = ui.painter_at(rect);
                    Self::paint_checkerboard(&painter, rect, self.pan_offset);

                    if let Some(tex) = &self.texture {
                        let scaled = tex.resolution_vec2() * self.zoom as f32;
                        let img_rect =
                            egui::Rect::from_center_size(rect.center() + self.pan_offset, scaled);
                        painter.image(
                            tex.id(),
                            img_rect,
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }

                    painter.rect_stroke(
                        rect,
                        egui::CornerRadius::ZERO,
                        egui::Stroke::new(1.0, egui::Color32::GRAY),
                        egui::StrokeKind::Inside,
                    );

                    ui.vertical(|ui| {
                        ui.set_width(side_w);
                        let mut quant_changed = false;

                        ui.group(|ui| {
                            ui.set_width(side_w - 8.0);
                            ui.strong(t.modal_colour_settings);
                            ui.add_space(4.0);

                            ui.horizontal(|ui| {
                                ui.label(t.modal_colours);
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut self.settings.colours)
                                            .range(2..=256),
                                    )
                                    .changed()
                                {
                                    quant_changed = true;
                                }
                            });
                            if ui
                                .add(egui::Slider::new(&mut self.settings.colours, 2..=256))
                                .changed()
                            {
                                quant_changed = true;
                            }

                            ui.horizontal_wrapped(|ui| {
                                for c in [8u32, 16, 32, 64, 128, 256] {
                                    if ui
                                        .selectable_label(self.settings.colours == c, c.to_string())
                                        .clicked()
                                    {
                                        self.settings.colours = c;
                                        quant_changed = true;
                                    }
                                }
                            });

                            ui.add_space(4.0);
                            if ui
                                .checkbox(&mut self.settings.dither, t.modal_dither)
                                .changed()
                            {
                                quant_changed = true;
                            }

                            ui.horizontal(|ui| {
                                ui.label(t.modal_speed);
                                if ui
                                    .add(egui::Slider::new(&mut self.settings.speed, 1..=10))
                                    .changed()
                                {
                                    quant_changed = true;
                                }
                            });
                        });

                        ui.add_space(6.0);
                        ui.group(|ui| {
                            ui.set_width(side_w - 8.0);
                            ui.strong(t.modal_preview);
                            ui.add_space(4.0);

                            ui.horizontal(|ui| {
                                ui.label(t.modal_zoom);
                                egui::ComboBox::from_id_salt("modal_zoom")
                                    .width(120.0)
                                    .selected_text(format!(
                                        "{}%",
                                        (self.zoom * 100.0).round() as i32
                                    ))
                                    .show_ui(ui, |ui| {
                                        for z in [0.5, 1.0, 2.0, 4.0, 8.0, 16.0] {
                                            ui.selectable_value(
                                                &mut self.zoom,
                                                z,
                                                format!("{}%", (z * 100.0) as i32),
                                            );
                                        }
                                    });
                            });

                            ui.horizontal(|ui| {
                                ui.label(t.modal_show);
                                let prev = self.preview_type;
                                egui::ComboBox::from_id_salt("modal_show")
                                    .width(120.0)
                                    .selected_text(self.preview_type.label(t))
                                    .show_ui(ui, |ui| {
                                        for pt in [
                                            PreviewType::Original,
                                            PreviewType::Compressed,
                                            PreviewType::Ie6,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.preview_type,
                                                pt,
                                                pt.label(t),
                                            );
                                        }
                                    });
                                if self.preview_type != prev {
                                    self.texture_dirty = true;
                                }
                            });

                            if ui.small_button(t.modal_reset_pan).clicked() {
                                self.pan_offset = egui::Vec2::ZERO;
                            }
                        });

                        ui.add_space(6.0);
                        ui.group(|ui| {
                            ui.set_width(side_w - 8.0);
                            ui.strong(t.modal_info);
                            ui.add_space(4.0);
                            ui.label(format!(
                                "{}: {}×{}",
                                t.modal_dimensions, self.decoded.width, self.decoded.height
                            ));
                            ui.label(format!(
                                "{}: {}",
                                t.modal_original,
                                format_size(self.decoded.original_size as u64)
                            ));
                            if self.computing || self.pending_quant {
                                ui.label(format!("{}: {}", t.modal_compressed, t.modal_computing));
                            } else if let Some(sz) = self.compressed_size {
                                let delta =
                                    format_delta(self.decoded.original_size as u64, sz as u64);
                                ui.label(format!(
                                    "{}: {} ({delta})",
                                    t.modal_compressed,
                                    format_size(sz as u64),
                                ));
                            }
                            if let Some(err) = &self.preview_error {
                                ui.colored_label(egui::Color32::RED, err);
                            }
                        });

                        if quant_changed {
                            self.schedule_preview();
                        }
                    });
                });

                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t.cancel).clicked() {
                        cancel_and_close = true;
                    }
                    if ui.button(t.ok).clicked() {
                        apply_and_close = true;
                    }
                });
            });

        if apply_and_close {
            ModalOutcome::Apply(self.settings)
        } else if !keep_open || cancel_and_close {
            ModalOutcome::Cancel
        } else {
            ModalOutcome::KeepOpen
        }
    }
}
