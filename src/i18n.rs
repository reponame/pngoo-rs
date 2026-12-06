#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LangPref {
    #[default]
    Auto,
    En,
    Ru,
}

impl LangPref {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "en" | "eng" | "english" => Some(Self::En),
            "ru" | "rus" | "russian" => Some(Self::Ru),
            _ => None,
        }
    }

    pub fn resolve(self) -> Lang {
        match self {
            Self::Auto => detect_os_lang(),
            Self::En => Lang::En,
            Self::Ru => Lang::Ru,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

pub fn detect_os_lang() -> Lang {
    sys_locale::get_locale()
        .map(|tag| parse_locale_tag(&tag))
        .unwrap_or(Lang::En)
}

fn parse_locale_tag(tag: &str) -> Lang {
    let primary = tag
        .split(['-', '_', '.'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match primary.as_str() {
        "ru" => Lang::Ru,
        _ => Lang::En,
    }
}

pub struct Texts {
    pub app_title: &'static str,
    pub lang_label: &'static str,
    pub lang_auto: &'static str,
    pub lang_en: &'static str,
    pub lang_ru: &'static str,

    pub output_group: &'static str,
    pub overwrite_source: &'static str,
    pub output_if_larger: &'static str,
    pub output_dir: &'static str,
    pub browse: &'static str,

    pub options_group: &'static str,
    pub png_type: &'static str,
    pub mode_indexed: &'static str,
    pub mode_lossless: &'static str,
    pub oxipng_preset: &'static str,
    pub colour_settings_btn: &'static str,
    pub lossless_hint: &'static str,

    pub remove_item: &'static str,
    pub clear: &'static str,
    pub go: &'static str,
    pub add_files: &'static str,
    pub add_folder: &'static str,
    pub paste: &'static str,

    pub col_file: &'static str,
    pub col_original: &'static str,
    pub col_optimised: &'static str,
    pub col_status: &'static str,
    pub empty_hint: &'static str,
    pub drop_overlay: &'static str,

    pub status_uncompressed: &'static str,
    pub status_queued: &'static str,
    pub status_kept_original: &'static str,

    pub err_clipboard: &'static str,
    pub err_select_row_for_modal: &'static str,
    pub err_add_files_first: &'static str,
    pub err_select_output_dir: &'static str,
    pub err_output_dir_missing: &'static str,
    pub ok: &'static str,
    pub cancel: &'static str,

    pub modal_title_prefix: &'static str,
    pub modal_colour_settings: &'static str,
    pub modal_colours: &'static str,
    pub modal_dither: &'static str,
    pub modal_speed: &'static str,
    pub modal_preview: &'static str,
    pub modal_zoom: &'static str,
    pub modal_show: &'static str,
    pub modal_reset_pan: &'static str,
    pub modal_info: &'static str,
    pub modal_dimensions: &'static str,
    pub modal_original: &'static str,
    pub modal_compressed: &'static str,
    pub modal_computing: &'static str,
    pub preview_original: &'static str,
    pub preview_compressed: &'static str,
    pub preview_ie6: &'static str,

    pub filter_images: &'static str,
}

impl Texts {
    pub fn for_lang(lang: Lang) -> &'static Self {
        match lang {
            Lang::En => &EN,
            Lang::Ru => &RU,
        }
    }

    pub fn for_pref(pref: LangPref) -> &'static Self {
        Self::for_lang(pref.resolve())
    }

    pub fn pref_label(&self, pref: LangPref) -> String {
        match pref {
            LangPref::Auto => {
                let resolved = match pref.resolve() {
                    Lang::En => "EN",
                    Lang::Ru => "RU",
                };
                format!("{} ({resolved})", self.lang_auto)
            }
            LangPref::En => self.lang_en.to_string(),
            LangPref::Ru => self.lang_ru.to_string(),
        }
    }

    pub fn preset_label(&self, level: u8) -> String {
        match self.lang_en {
            // Simple dispatch based on static EN/RU identity
            _ if std::ptr::eq(self, &RU) => {
                let tag = match level {
                    0..=1 => "(Очень быстро)",
                    2 => "(Стандарт)",
                    3..=4 => "(Тщательно)",
                    _ => "(Максимум)",
                };
                format!("Уровень {level} {tag}")
            }
            _ => {
                let tag = match level {
                    0..=1 => "(Ultra Fast)",
                    2 => "(Default)",
                    3..=4 => "(Thorough)",
                    _ => "(Max)",
                };
                format!("Level {level} {tag}")
            }
        }
    }

    pub fn preset_short(&self, level: u8) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Уровень {level}")
        } else {
            format!("Level {level}")
        }
    }

    pub fn active_summary(&self, colours: u32, dither: bool, speed: i32) -> String {
        if std::ptr::eq(self, &RU) {
            let d = if dither { "Вкл" } else { "Выкл" };
            format!("Активно: {colours} цв., Дизеринг: {d}, Скорость: {speed}")
        } else {
            let d = if dither { "On" } else { "Off" };
            format!("Active: {colours} colours, Dither: {d}, Speed: {speed}")
        }
    }

    pub fn status_complete(&self, compressor_name: &str) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Готово: {compressor_name}")
        } else {
            format!("Complete: {compressor_name}")
        }
    }

    pub fn status_error(&self, err: &str) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Ошибка: {err}")
        } else {
            format!("Error: {err}")
        }
    }

    pub fn load_image_error(&self, err: &str) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Не удалось открыть изображение:\n{err}")
        } else {
            format!("The selected image could not be loaded:\n{err}")
        }
    }

    pub fn total_summary(&self, orig: &str, opt: &str, delta: &str) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Итого: {orig} → {opt} ({delta})")
        } else {
            format!("Total: {orig} → {opt} ({delta})")
        }
    }

    pub fn progress_text(&self, done: usize, total: usize) -> String {
        if std::ptr::eq(self, &RU) {
            format!("Сжатие {done}/{total}...")
        } else {
            format!("Compressing {done}/{total}...")
        }
    }
}

pub const EN: Texts = Texts {
    app_title: "PNGoo RS",
    lang_label: "Lang:",
    lang_auto: "Auto",
    lang_en: "English",
    lang_ru: "Русский",

    output_group: "Output",
    overwrite_source: "Output to Same Directory (Overwrite PNGs)",
    output_if_larger: "Output / Overwrite Even if Larger Than Original",
    output_dir: "Output Directory:",
    browse: "Browse...",

    options_group: "Compression Options",
    png_type: "PNG Type:",
    mode_indexed: "Indexed (PNGQuant + Oxipng)",
    mode_lossless: "Lossless (Oxipng only)",
    oxipng_preset: "Oxipng Preset:",
    colour_settings_btn: "Colour Settings...",
    lossless_hint: "Lossless mode preserves 100% original pixels.",

    remove_item: "Remove Item",
    clear: "Clear",
    go: "Go!",
    add_files: "Add Files...",
    add_folder: "Add Folder...",
    paste: "Paste",

    col_file: "File",
    col_original: "Original",
    col_optimised: "Optimised",
    col_status: "Status",
    empty_hint: "Drag & drop PNG/JPG/WebP files or folders here\nor click Add Files / Paste (Ctrl+V)\n\nTip: double-click any row for live Colour Settings preview",
    drop_overlay: "Drop images or folders to add",

    status_uncompressed: "Uncompressed",
    status_queued: "Queued...",
    status_kept_original: "Complete: Original kept",

    err_clipboard: "Could not access OS clipboard.",
    err_select_row_for_modal: "To preview colour settings, first select an image from the list below.",
    err_add_files_first: "Please add some files to be processed first.",
    err_select_output_dir: "Please select an output directory to continue.",
    err_output_dir_missing: "Output directory does not exist.",
    ok: "OK",
    cancel: "Cancel",

    modal_title_prefix: "Colour Settings",
    modal_colour_settings: "Colour Settings",
    modal_colours: "Colours:",
    modal_dither: "Dither (Floyd-Steinberg)",
    modal_speed: "Speed:",
    modal_preview: "Preview",
    modal_zoom: "Zoom:",
    modal_show: "Show:",
    modal_reset_pan: "Reset Pan",
    modal_info: "Info",
    modal_dimensions: "Dimensions",
    modal_original: "Original",
    modal_compressed: "Compressed",
    modal_computing: "computing...",
    preview_original: "Original",
    preview_compressed: "Compressed",
    preview_ie6: "IE6 Display",

    filter_images: "Images",
};

pub const RU: Texts = Texts {
    app_title: "PNGoo RS",
    lang_label: "Язык:",
    lang_auto: "Авто",
    lang_en: "English",
    lang_ru: "Русский",

    output_group: "Вывод",
    overwrite_source: "Сохранять в ту же папку (перезапись PNG)",
    output_if_larger: "Сохранять, даже если файл стал больше оригинала",
    output_dir: "Папка вывода:",
    browse: "Обзор...",

    options_group: "Настройки сжатия",
    png_type: "Тип PNG:",
    mode_indexed: "Индексированный (PNGQuant + Oxipng)",
    mode_lossless: "Без потерь (только Oxipng)",
    oxipng_preset: "Пресет Oxipng:",
    colour_settings_btn: "Палитра и цвета...",
    lossless_hint: "Режим без потерь сохраняет 100% исходных пикселей.",

    remove_item: "Удалить",
    clear: "Очистить",
    go: "Погнали!",
    add_files: "Файлы...",
    add_folder: "Папка...",
    paste: "Вставить",

    col_file: "Файл",
    col_original: "Исходный",
    col_optimised: "Сжатый",
    col_status: "Статус",
    empty_hint: "Перетащи сюда PNG/JPG/WebP файлы или папки\nлибо нажми «Файлы...» / «Вставить» (Ctrl+V)\n\nСовет: двойной клик по строке откроет превью палитры",
    drop_overlay: "Отпусти файлы или папки, чтобы добавить",

    status_uncompressed: "Не сжато",
    status_queued: "В очереди...",
    status_kept_original: "Готово: оставлен оригинал",

    err_clipboard: "Не удалось получить доступ к буферу обмена ОС.",
    err_select_row_for_modal: "Сначала выбери картинку в списке ниже, чтобы открыть превью палитры.",
    err_add_files_first: "Сначала добавь файлы в список.",
    err_select_output_dir: "Выбери папку для сохранения сжатых файлов.",
    err_output_dir_missing: "Указанная папка вывода не существует.",
    ok: "ОК",
    cancel: "Отмена",

    modal_title_prefix: "Настройка палитры",
    modal_colour_settings: "Параметры палитры",
    modal_colours: "Цвета:",
    modal_dither: "Дизеринг (Floyd-Steinberg)",
    modal_speed: "Скорость:",
    modal_preview: "Превью",
    modal_zoom: "Масштаб:",
    modal_show: "Режим:",
    modal_reset_pan: "Сбросить сдвиг",
    modal_info: "Инфо",
    modal_dimensions: "Размер",
    modal_original: "Исходник",
    modal_compressed: "Сжато",
    modal_computing: "считаем...",
    preview_original: "Оригинал",
    preview_compressed: "Сжатый",
    preview_ie6: "Вид в IE6",

    filter_images: "Изображения",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_tags() {
        assert_eq!(parse_locale_tag("ru-RU"), Lang::Ru);
        assert_eq!(parse_locale_tag("ru_KZ.UTF-8"), Lang::Ru);
        assert_eq!(parse_locale_tag("RU"), Lang::Ru);
        assert_eq!(parse_locale_tag("en-US"), Lang::En);
        assert_eq!(parse_locale_tag("de-DE"), Lang::En);
    }

    #[test]
    fn parses_lang_pref() {
        assert_eq!(LangPref::parse("auto"), Some(LangPref::Auto));
        assert_eq!(LangPref::parse("RU"), Some(LangPref::Ru));
        assert_eq!(LangPref::parse("English"), Some(LangPref::En));
        assert_eq!(LangPref::parse("fr"), None);
    }
}
