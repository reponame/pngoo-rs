use std::fs;
use std::path::PathBuf;

use rayon::prelude::*;

use pngoo_rs::compressor::{self, CompressionMode, CompressionSettings};
use pngoo_rs::files::{collect_image_paths, format_delta, plan_batch_outputs};
use pngoo_rs::i18n::{Lang, LangPref};

#[derive(Debug, PartialEq, Eq)]
struct CliConfig {
    settings: CompressionSettings,
    output_dir: Option<PathBuf>,
    output_if_larger: bool,
    lang: LangPref,
    inputs: Vec<PathBuf>,
}

enum ParseOutcome {
    Run(CliConfig),
    ExitZero,
}

fn print_help(lang: Lang) {
    match lang {
        Lang::Ru => println!(
            "PNGoo RS v{} (GUI и параллельный CLI)\n\
             Использование:\n  pngoo-rs                  Запуск GUI\n  pngoo-rs [ОПЦИИ] <ФАЙЛЫ/ПАПКИ...>\n\n\
             Опции:\n  -c, --colours <2..256>    Макс. цветов в палитре (по умолчанию: 256)\n  --no-dither               Отключить дизеринг Флойда–Стейнберга\n  --lossless                Только oxipng без потери качества\n  -p, --preset <0..6>       Пресет oxipng (по умолчанию: 2)\n  -o, --out <ПАПКА>         Папка вывода (по умолчанию: перезапись .png рядом)\n  --keep-larger             Сохранять, даже если сжатый файл больше\n  --lang <auto|en|ru>       Язык вывода CLI\n  -V, --version             Показать версию\n  -h, --help                Показать справку",
            env!("CARGO_PKG_VERSION")
        ),
        Lang::En => println!(
            "PNGoo RS v{} (GUI & parallel CLI)\n\
             Usage:\n  pngoo-rs                  Launch GUI\n  pngoo-rs [OPTIONS] <FILES/DIRS...>\n\n\
             Options:\n  -c, --colours <2..256>    Max palette colors (default: 256)\n  --no-dither               Disable Floyd-Steinberg dithering\n  --lossless                Use lossless oxipng only (no quantization)\n  -p, --preset <0..6>       Oxipng preset (default: 2)\n  -o, --out <DIR>           Output directory (default: overwrite as .png)\n  --keep-larger             Write even if compressed file is larger\n  --lang <auto|en|ru>       CLI output language\n  -V, --version             Print version\n  -h, --help                Print help",
            env!("CARGO_PKG_VERSION")
        ),
    }
}

fn parse_args(args: &[String]) -> Result<ParseOutcome, String> {
    let mut cfg = CliConfig {
        settings: CompressionSettings::default(),
        output_dir: None,
        output_if_larger: false,
        lang: LangPref::Auto,
        inputs: Vec::new(),
    };

    let mut i = 0;
    let mut raw_paths_only = false;

    while i < args.len() {
        let arg = args[i].as_str();
        if raw_paths_only {
            cfg.inputs.push(PathBuf::from(arg));
            i += 1;
            continue;
        }

        match arg {
            "--" => raw_paths_only = true,
            "-h" | "--help" => {
                print_help(cfg.lang.resolve());
                return Ok(ParseOutcome::ExitZero);
            }
            "-V" | "--version" => {
                println!("pngoo-rs {}", env!("CARGO_PKG_VERSION"));
                return Ok(ParseOutcome::ExitZero);
            }
            "-c" | "--colours" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| format!("Missing value for {arg}"))?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| format!("Invalid colour count '{val}': expected 2..=256"))?;
                if !(2..=256).contains(&parsed) {
                    return Err(format!(
                        "Colour count out of range: {parsed} (expected 2..=256)"
                    ));
                }
                cfg.settings.indexed.colours = parsed;
            }
            "--no-dither" => cfg.settings.indexed.dither = false,
            "--lossless" => cfg.settings.mode = CompressionMode::Lossless,
            "-p" | "--preset" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| format!("Missing value for {arg}"))?;
                let parsed: u8 = val
                    .parse()
                    .map_err(|_| format!("Invalid preset '{val}': expected 0..=6"))?;
                if parsed > 6 {
                    return Err(format!("Preset out of range: {parsed} (expected 0..=6)"));
                }
                cfg.settings.oxipng_preset = parsed;
            }
            "-o" | "--out" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| format!("Missing directory for {arg}"))?;
                cfg.output_dir = Some(PathBuf::from(val));
            }
            "--keep-larger" => cfg.output_if_larger = true,
            "--lang" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or_else(|| "Missing value for --lang (auto|en|ru)".to_string())?;
                cfg.lang = LangPref::parse(val)
                    .ok_or_else(|| format!("Unsupported language '{val}' (expected auto|en|ru)"))?;
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown option: {other} (use --help)"));
            }
            other => cfg.inputs.push(PathBuf::from(other)),
        }
        i += 1;
    }

    Ok(ParseOutcome::Run(cfg))
}

pub fn run(args: &[String]) -> i32 {
    let cfg = match parse_args(args) {
        Ok(ParseOutcome::ExitZero) => return 0,
        Ok(ParseOutcome::Run(cfg)) => cfg,
        Err(err) => {
            eprintln!("Error: {err}");
            return 2;
        }
    };

    let lang = cfg.lang.resolve();

    if let Some(ref dir) = cfg.output_dir
        && let Err(e) = fs::create_dir_all(dir)
    {
        eprintln!("Failed to create output dir {}: {e}", dir.display());
        return 1;
    }

    let files = collect_image_paths(&cfg.inputs);
    if files.is_empty() {
        match lang {
            Lang::Ru => eprintln!("Подходящие изображения не найдены."),
            Lang::En => eprintln!("No supported input images found."),
        }
        return 1;
    }

    let planned_outputs = plan_batch_outputs(&files, cfg.output_dir.as_deref());
    let jobs: Vec<(PathBuf, PathBuf)> = files.into_iter().zip(planned_outputs).collect();

    let errors: Vec<String> = jobs
        .par_iter()
        .filter_map(|(src_path, dst_path)| {
            match compressor::compress_file_to(
                src_path,
                dst_path,
                cfg.output_if_larger,
                &cfg.settings,
            ) {
                Ok(res) => {
                    let delta = format_delta(res.original_size as u64, res.final_size as u64);
                    println!(
                        "{} -> {} ({} -> {} bytes, {delta})",
                        src_path.display(),
                        res.output_path.display(),
                        res.original_size,
                        res.final_size,
                    );
                    None
                }
                Err(e) => {
                    eprintln!("ERROR {}: {e}", src_path.display());
                    Some(e)
                }
            }
        })
        .collect();

    if errors.is_empty() { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn rejects_unknown_flag() {
        let err = parse_args(&s(&["--bogus"])).err().unwrap();
        assert!(err.contains("Unknown option"));
    }

    #[test]
    fn rejects_out_of_range_colours() {
        assert!(parse_args(&s(&["-c", "999", "a.png"])).is_err());
        assert!(parse_args(&s(&["-c", "abc", "a.png"])).is_err());
    }

    #[test]
    fn parses_valid_cli_flags() {
        let out = parse_args(&s(&[
            "-c",
            "64",
            "--no-dither",
            "-p",
            "4",
            "--lang",
            "ru",
            "--",
            "-weird-name.png",
        ]))
        .unwrap();

        match out {
            ParseOutcome::Run(cfg) => {
                assert_eq!(cfg.settings.indexed.colours, 64);
                assert!(!cfg.settings.indexed.dither);
                assert_eq!(cfg.settings.oxipng_preset, 4);
                assert_eq!(cfg.lang, LangPref::Ru);
                assert_eq!(cfg.inputs, vec![PathBuf::from("-weird-name.png")]);
            }
            ParseOutcome::ExitZero => panic!("expected Run"),
        }
    }
}
