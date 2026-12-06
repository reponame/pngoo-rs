use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;
use rayon::prelude::*;

use pngoo_rs::compressor::{self, CompressionMode, CompressionSettings, FileCompressionResult};
use pngoo_rs::files::{
    SUPPORTED_EXTENSIONS, canonical_key, format_delta, format_size, is_supported_image,
    plan_batch_outputs,
};
use pngoo_rs::i18n::{LangPref, Texts};

use crate::preview_modal::{ColourSettingsModal, ModalOutcome};

#[derive(Debug, Clone)]
struct BatchRow {
    display_path: String,
    real_path: PathBuf,
    canonical_path: PathBuf,
    original_size: Option<u64>,
    optimised_size: Option<u64>,
    status: String,
    is_error: bool,
}

enum WorkerMsg {
    ItemDone {
        index: usize,
        result: Result<FileCompressionResult, String>,
    },
    BatchFinished,
}

#[derive(Default)]
pub struct PngooApp {
    rows: Vec<BatchRow>,
    seen_paths: HashSet<PathBuf>,
    selected_row: Option<usize>,

    lang_pref: LangPref,
    overwrite_source: bool,
    output_if_larger: bool,
    output_dir: String,
    compression_settings: CompressionSettings,

    running: bool,
    total_jobs: usize,
    done_jobs: usize,
    worker_rx: Option<Receiver<WorkerMsg>>,

    modal: Option<ColourSettingsModal>,
    alert_message: Option<String>,
}

impl PngooApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::default()
    }

    fn texts(&self) -> &'static Texts {
        Texts::for_pref(self.lang_pref)
    }

    fn mode_label(mode: CompressionMode, t: &Texts) -> &'static str {
        match mode {
            CompressionMode::Indexed => t.mode_indexed,
            CompressionMode::Lossless => t.mode_lossless,
        }
    }

    fn add_path(&mut self, path: &Path) {
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(path) {
                for entry in entries.flatten() {
                    self.add_path(&entry.path());
                }
            }
            return;
        }
        if !path.is_file() || !is_supported_image(path) {
            return;
        }

        let canonical = canonical_key(path);
        if !self.seen_paths.insert(canonical.clone()) {
            return;
        }

        let orig_size = fs::metadata(path).map(|m| m.len()).ok();
        let status = self.texts().status_uncompressed.to_string();
        self.rows.push(BatchRow {
            display_path: path.display().to_string(),
            real_path: path.to_path_buf(),
            canonical_path: canonical,
            original_size: orig_size,
            optimised_size: None,
            status,
            is_error: false,
        });
    }

    fn remove_row(&mut self, idx: usize) {
        if idx < self.rows.len() {
            let removed = self.rows.remove(idx);
            self.seen_paths.remove(&removed.canonical_path);
        }
        self.selected_row = None;
    }

    fn clear_rows(&mut self) {
        self.rows.clear();
        self.seen_paths.clear();
        self.selected_row = None;
    }

    fn paste_from_clipboard(&mut self) {
        let Ok(mut cb) = arboard::Clipboard::new() else {
            self.alert_message = Some(self.texts().err_clipboard.to_string());
            return;
        };
        if let Ok(paths) = cb.get().file_list() {
            for p in paths {
                self.add_path(&p);
            }
            return;
        }
        if let Ok(text) = cb.get().text() {
            for line in text.lines() {
                let cleaned = line.trim().trim_matches('"');
                if !cleaned.is_empty() {
                    let p = PathBuf::from(cleaned);
                    if p.exists() {
                        self.add_path(&p);
                    }
                }
            }
        }
    }

    fn open_colour_settings(&mut self, row_idx: usize) {
        let Some(row) = self.rows.get(row_idx) else {
            return;
        };
        match ColourSettingsModal::open(
            &row.real_path,
            self.compression_settings.indexed,
            self.compression_settings.oxipng_preset,
        ) {
            Ok(modal) => {
                self.modal = Some(modal);
            }
            Err(err) => {
                self.alert_message = Some(self.texts().load_image_error(&err));
            }
        }
    }

    fn start_batch(&mut self, ctx: &egui::Context) {
        let t = self.texts();
        if self.rows.is_empty() {
            self.alert_message = Some(t.err_add_files_first.to_string());
            return;
        }

        let out_dir: Option<PathBuf> = if self.overwrite_source {
            None
        } else {
            if self.output_dir.trim().is_empty() {
                self.alert_message = Some(t.err_select_output_dir.to_string());
                return;
            }
            let p = PathBuf::from(self.output_dir.trim());
            if !p.is_dir() {
                self.alert_message = Some(t.err_output_dir_missing.to_string());
                return;
            }
            Some(p)
        };

        for row in &mut self.rows {
            if let Some(opt) = row.optimised_size.take() {
                row.display_path = row.real_path.display().to_string();
                row.original_size = Some(opt);
            }
            row.status = t.status_queued.to_string();
            row.is_error = false;
        }

        let src_paths: Vec<PathBuf> = self.rows.iter().map(|r| r.real_path.clone()).collect();
        let out_paths = plan_batch_outputs(&src_paths, out_dir.as_deref());
        let jobs: Vec<(usize, PathBuf, PathBuf)> = src_paths
            .into_iter()
            .zip(out_paths)
            .enumerate()
            .map(|(i, (src, dst))| (i, src, dst))
            .collect();

        self.total_jobs = jobs.len();
        self.done_jobs = 0;
        self.running = true;

        let settings = self.compression_settings;
        let output_if_larger = self.output_if_larger;
        let (tx, rx) = mpsc::channel();
        self.worker_rx = Some(rx);
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            jobs.into_par_iter()
                .for_each(|(index, src_path, dst_path)| {
                    let result = compressor::compress_file_to(
                        &src_path,
                        &dst_path,
                        output_if_larger,
                        &settings,
                    );
                    let _ = tx.send(WorkerMsg::ItemDone { index, result });
                    ctx_clone.request_repaint();
                });
            let _ = tx.send(WorkerMsg::BatchFinished);
            ctx_clone.request_repaint();
        });
    }

    fn poll_worker(&mut self) {
        let Some(rx) = &self.worker_rx else { return };
        let t = self.texts();
        let mut finished = false;

        while let Ok(msg) = rx.try_recv() {
            match msg {
                WorkerMsg::ItemDone { index, result } => {
                    self.done_jobs += 1;
                    if let Some(row) = self.rows.get_mut(index) {
                        match result {
                            Ok(res) => {
                                row.optimised_size = Some(res.final_size as u64);
                                row.real_path = res.output_path;
                                row.canonical_path = canonical_key(&row.real_path);
                                row.is_error = false;
                                row.status = match res.used_compressor {
                                    Some(name) => t.status_complete(name),
                                    None => t.status_kept_original.to_string(),
                                };
                            }
                            Err(err) => {
                                row.is_error = true;
                                row.status = t.status_error(&err);
                            }
                        }
                    }
                }
                WorkerMsg::BatchFinished => finished = true,
            }
        }

        if finished {
            self.running = false;
            self.worker_rx = None;
            self.seen_paths = self.rows.iter().map(|r| r.canonical_path.clone()).collect();
        }
    }

    fn handle_inputs(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for df in dropped {
            self.add_path(df.path());
        }

        if self.modal.is_none() && !ctx.egui_wants_keyboard_input() {
            let (paste_pressed, del_pressed) = ctx.input(|i| {
                let paste = i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))
                    || (i.modifiers.command && i.key_pressed(egui::Key::V));
                let del = i.key_pressed(egui::Key::Delete);
                (paste, del)
            });

            if paste_pressed && !self.running {
                self.paste_from_clipboard();
            }
            if del_pressed
                && !self.running
                && let Some(idx) = self.selected_row
            {
                self.remove_row(idx);
            }
        }
    }

    fn draw_top_panel(&mut self, ui: &mut egui::Ui) {
        let t = self.texts();

        egui::Panel::top("top_panel").show(ui, |ui| {
            ui.add_space(4.0);
            ui.columns(2, |cols| {
                cols[0].group(|ui| {
                    ui.set_min_height(108.0);
                    ui.horizontal(|ui| {
                        ui.strong(t.output_group);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            egui::ComboBox::from_id_salt("lang_select")
                                .width(105.0)
                                .selected_text(t.pref_label(self.lang_pref))
                                .show_ui(ui, |ui| {
                                    for pref in [LangPref::Auto, LangPref::En, LangPref::Ru] {
                                        ui.selectable_value(
                                            &mut self.lang_pref,
                                            pref,
                                            t.pref_label(pref),
                                        );
                                    }
                                });
                            ui.label(t.lang_label);
                        });
                    });
                    ui.checkbox(&mut self.overwrite_source, t.overwrite_source);
                    ui.checkbox(&mut self.output_if_larger, t.output_if_larger);
                    ui.add_space(2.0);
                    ui.label(t.output_dir);
                    ui.add_enabled_ui(!self.overwrite_source, |ui| {
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 82.0).max(80.0);
                            ui.add_sized(
                                [w, 22.0],
                                egui::TextEdit::singleline(&mut self.output_dir),
                            );
                            if ui.button(t.browse).clicked()
                                && let Some(dir) = rfd::FileDialog::new().pick_folder()
                            {
                                self.output_dir = dir.display().to_string();
                            }
                        });
                    });
                });

                cols[1].group(|ui| {
                    ui.set_min_height(108.0);
                    ui.strong(t.options_group);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(t.png_type);
                        egui::ComboBox::from_id_salt("png_type")
                            .width(215.0)
                            .selected_text(Self::mode_label(self.compression_settings.mode, t))
                            .show_ui(ui, |ui| {
                                for mode in [CompressionMode::Indexed, CompressionMode::Lossless] {
                                    ui.selectable_value(
                                        &mut self.compression_settings.mode,
                                        mode,
                                        Self::mode_label(mode, t),
                                    );
                                }
                            });
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(t.oxipng_preset);
                        egui::ComboBox::from_id_salt("oxipng_preset")
                            .width(155.0)
                            .selected_text(t.preset_label(self.compression_settings.oxipng_preset))
                            .show_ui(ui, |ui| {
                                for lvl in [1u8, 2, 3, 4, 6] {
                                    ui.selectable_value(
                                        &mut self.compression_settings.oxipng_preset,
                                        lvl,
                                        t.preset_short(lvl),
                                    );
                                }
                            });

                        if ui
                            .add_enabled(
                                self.compression_settings.mode == CompressionMode::Indexed,
                                egui::Button::new(t.colour_settings_btn),
                            )
                            .clicked()
                        {
                            if let Some(idx) = self.selected_row {
                                self.open_colour_settings(idx);
                            } else {
                                self.alert_message = Some(t.err_select_row_for_modal.to_string());
                            }
                        }
                    });

                    ui.add_space(4.0);
                    if self.compression_settings.mode == CompressionMode::Indexed {
                        let idx_cfg = self.compression_settings.indexed;
                        ui.small(t.active_summary(idx_cfg.colours, idx_cfg.dither, idx_cfg.speed));
                    } else {
                        ui.small(t.lossless_hint);
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn draw_bottom_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.texts();

        egui::Panel::bottom("bottom_panel").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let can_remove = self.selected_row.is_some() && !self.running;
                if ui
                    .add_enabled(can_remove, egui::Button::new(t.remove_item))
                    .clicked()
                    && let Some(idx) = self.selected_row
                {
                    self.remove_row(idx);
                }
                if ui
                    .add_enabled(
                        !self.rows.is_empty() && !self.running,
                        egui::Button::new(t.clear),
                    )
                    .clicked()
                {
                    self.clear_rows();
                }

                let total_orig: u64 = self.rows.iter().filter_map(|r| r.original_size).sum();
                let total_opt: u64 = self.rows.iter().filter_map(|r| r.optimised_size).sum();
                if total_opt > 0 && total_orig > 0 {
                    ui.label(t.total_summary(
                        &format_size(total_orig),
                        &format_size(total_opt),
                        &format_delta(total_orig, total_opt),
                    ));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!self.running, egui::Button::new(t.go))
                        .clicked()
                    {
                        self.start_batch(ctx);
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new(t.add_files))
                        .clicked()
                        && let Some(files) = rfd::FileDialog::new()
                            .add_filter(t.filter_images, SUPPORTED_EXTENSIONS)
                            .pick_files()
                    {
                        for f in files {
                            self.add_path(&f);
                        }
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new(t.add_folder))
                        .clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        self.add_path(&folder);
                    }
                    if ui
                        .add_enabled(!self.running, egui::Button::new(t.paste))
                        .clicked()
                    {
                        self.paste_from_clipboard();
                    }
                });
            });

            if self.running && self.total_jobs > 0 {
                ui.add_space(4.0);
                let frac = self.done_jobs as f32 / self.total_jobs as f32;
                ui.add(
                    egui::ProgressBar::new(frac)
                        .text(t.progress_text(self.done_jobs, self.total_jobs)),
                );
            }
            ui.add_space(4.0);
        });
    }

    fn draw_central_list(&mut self, ui: &mut egui::Ui) {
        let t = self.texts();

        egui::CentralPanel::default().show(ui, |ui| {
            let mut open_modal_idx: Option<usize> = None;

            if self.rows.is_empty() {
                ui.centered_and_justified(|ui| {
                    ui.label(t.empty_hint);
                });
            } else {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("batch_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                ui.strong(t.col_file);
                                ui.strong(t.col_original);
                                ui.strong(t.col_optimised);
                                ui.strong(t.col_status);
                                ui.end_row();

                                for (idx, row) in self.rows.iter().enumerate() {
                                    let selected = self.selected_row == Some(idx);
                                    let resp = ui.selectable_label(selected, &row.display_path);
                                    if resp.clicked() {
                                        self.selected_row = Some(idx);
                                    }
                                    if resp.double_clicked() {
                                        self.selected_row = Some(idx);
                                        open_modal_idx = Some(idx);
                                    }

                                    ui.label(
                                        row.original_size
                                            .map(format_size)
                                            .unwrap_or_else(|| "---".to_string()),
                                    );

                                    let opt_str = match (row.original_size, row.optimised_size) {
                                        (Some(o), Some(n)) if o > 0 => {
                                            format!("{} ({})", format_size(n), format_delta(o, n))
                                        }
                                        (_, Some(n)) => format_size(n),
                                        _ => String::new(),
                                    };
                                    ui.label(opt_str);

                                    if row.is_error {
                                        ui.colored_label(egui::Color32::RED, &row.status);
                                    } else {
                                        ui.label(&row.status);
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            }

            if let Some(idx) = open_modal_idx {
                self.open_colour_settings(idx);
            }
        });
    }
}

impl eframe::App for PngooApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker();
        self.handle_inputs(&ctx);

        self.draw_top_panel(ui);
        self.draw_bottom_panel(ui, &ctx);
        self.draw_central_list(ui);

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let screen_rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::unique("drop_overlay"),
            ));
            painter.rect_filled(
                screen_rect,
                egui::CornerRadius::ZERO,
                egui::Color32::from_rgba_unmultiplied(37, 99, 235, 70),
            );
            painter.text(
                screen_rect.center(),
                egui::Align2::CENTER_CENTER,
                self.texts().drop_overlay,
                egui::FontId::proportional(24.0),
                egui::Color32::WHITE,
            );
        }

        if let Some(mut modal) = self.modal.take() {
            let t = self.texts();
            match modal.draw(&ctx, t, self.compression_settings.oxipng_preset) {
                ModalOutcome::KeepOpen => self.modal = Some(modal),
                ModalOutcome::Apply(new_indexed) => {
                    self.compression_settings.indexed = new_indexed;
                }
                ModalOutcome::Cancel => {}
            }
        }

        if let Some(msg) = self.alert_message.clone() {
            let t = self.texts();
            let mut open = true;
            let mut close_clicked = false;
            egui::Window::new(t.app_title)
                .id(egui::Id::unique("alert_modal"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    ui.label(&msg);
                    ui.add_space(8.0);
                    if ui.button(t.ok).clicked() {
                        close_clicked = true;
                    }
                });
            if !open || close_clicked {
                self.alert_message = None;
            }
        }
    }
}
