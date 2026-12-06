<div align="center">

# `pngoo-rs`

*Parallel PNG quantization & lossless crush — rebuilt in Rust without legacy drag.*

![lang](https://img.shields.io/badge/RUST-2024-0f172a?style=flat-square&logo=rust&logoColor=white)
![engine](https://img.shields.io/badge/CORE-IMAGEQUANT%20%2B%20OXIPNG-7c3aed?style=flat-square)
![ui](https://img.shields.io/badge/UI-EGUI%200.38-2563eb?style=flat-square)
![i18n](https://img.shields.io/badge/I18N-EN%20%2F%20RU%20AUTO-10b981?style=flat-square)
![license](https://img.shields.io/badge/LICENSE-GPL--3.0-f43f5e?style=flat-square)

</div>

---

```text
[pipeline]    decode (7 formats) -> quantize (2..256 colours) -> crush (oxipng + zopfli)
[execution]   rayon parallel batch | deterministic output collision guard
[interface]   native egui window + live 80ms debounced preview + parallel CLI
[locale]      auto-detected from OS via sys-locale (EN / RU) | live switch
```

---

## 00 / Overview

**`pngoo-rs`** is a fast, cross-platform Rust port of classic **PNGoo** — stripped of platform lock-in and built around clean separation between compression core, filesystem planner, localization, and UI.

* **Lossy-to-Indexed (`imagequant 4.4` + `oxipng 10.2`)** — 2–256 colour palette quantization with Floyd–Steinberg dithering toggle, followed by safe chunk stripping and deflate/zopfli optimization.
* **Pure Lossless (`oxipng`)** — 100% pixel-exact PNG re-encoding and chunk crushing.
* **Live Inspection Modal** — zoom (`25%`–`1600%`), pan, 1/4 parallax checkerboard, and **`IE6 Display`** binary-alpha simulation with 80ms debounced background quantization.
* **Batch Safety** — recursive folder walk, canonical deduplication, clipboard paste (`Ctrl+V`), drag-and-drop, and pre-resolved non-colliding `.png` output paths (`name.png`, `name_1.png`).

---

## 01 / Architecture

| Module | Responsibility |
| :--- | :--- |
| `src/compressor.rs` | Format decoding (`png`, `jpeg`, `webp`, `bmp`, `gif`, `tga`, `tiff`), `imagequant` palette remap, `oxipng` crush, size guard |
| `src/files.rs` | Recursive discovery, extension whitelist, canonical deduplication, batch output collision planner |
| `src/i18n.rs` | Zero-overhead static `Texts` tables (`EN` / `RU`), OS locale detection (`sys-locale`), live switching |
| `src/preview_modal.rs` | Detached preview window, debounced worker thread, `IE6` alpha mask, zero-copy `Cow` texture upload |
| `src/app.rs` | `eframe::App` shell, batch queue coordinator, drag-and-drop & clipboard integration |
| `src/cli.rs` | Parallel headless mode with strict flag validation & `--` path terminator |

---

## 02 / Usage

Launch without arguments for GUI, or pass flags/paths for parallel CLI execution:

```bash
# Launch native GUI
pngoo-rs

# Quantize folder to 128 colours with oxipng preset 4
pngoo-rs -c 128 -p 4 -o ./out ./assets

# Pure lossless batch overwrite in place (Russian CLI output)
pngoo-rs --lossless -p 6 --lang ru ./sprites
```

<details>
<summary>CLI Reference</summary>

| Flag | Default | Description |
| :--- | :--- | :--- |
| `-c, --colours <2..256>` | `256` | Maximum palette colours |
| `--no-dither` | `false` | Disable Floyd–Steinberg dithering |
| `--lossless` | `false` | Use `oxipng` only (no palette quantization) |
| `-p, --preset <0..6>` | `2` | `oxipng` optimization preset |
| `-o, --out <DIR>` | in-place | Output directory |
| `--keep-larger` | `false` | Write output even if larger than original PNG |
| `--lang <auto\|en\|ru>` | `auto` | CLI output language |
| `-V, --version` | — | Print version |
| `-h, --help` | — | Print help |

</details>

---

## 03 / Build & Releases

```bash
cargo build --release
```

> **Windows (MSVC 2022+):** `libdeflate-sys` uses C11 `<stdatomic.h>`. Required flags (`/std:c11 /experimental:c11atomics`) are pre-configured in `.cargo/config.toml`.

Tagging `v*` triggers `.github/workflows/release.yml` across **6 native targets** with `SHA256SUMS.txt`:

| OS | Architecture | Artifact |
| :--- | :--- | :--- |
| Windows | `x86_64` / `aarch64` | `.zip` |
| Linux | `x86_64` / `aarch64` | `.tar.gz` |
| macOS | `aarch64` (Apple Silicon) / `x86_64` (Intel) | `.tar.gz` |

<div align="center">

*Licensed under **GPL-3.0-or-later**.*

</div>
