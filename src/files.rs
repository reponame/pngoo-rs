use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "gif", "tga", "tif", "tiff",
];

pub fn is_supported_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| SUPPORTED_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

pub fn canonical_key(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

pub fn collect_image_paths(inputs: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    fn walk(p: &Path, seen: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
        if p.is_dir() {
            if let Ok(entries) = fs::read_dir(p) {
                for entry in entries.flatten() {
                    walk(&entry.path(), seen, out);
                }
            }
        } else if p.is_file() && is_supported_image(p) && seen.insert(canonical_key(p)) {
            out.push(p.to_path_buf());
        }
    }

    for input in inputs {
        walk(input, &mut seen, &mut out);
    }
    out
}

fn collision_key(path: &Path) -> String {
    let raw = path.to_string_lossy();
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw.into_owned()
    }
}

/// Resolves deterministic non-colliding `.png` output paths for a batch.
pub fn plan_batch_outputs(src_paths: &[PathBuf], output_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut claimed = HashSet::new();
    let mut outputs = Vec::with_capacity(src_paths.len());

    for src in src_paths {
        let target_dir = match output_dir {
            Some(dir) => dir,
            None => src.parent().unwrap_or_else(|| Path::new(".")),
        };
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("output");

        let mut candidate = target_dir.join(format!("{stem}.png"));
        let mut suffix = 1usize;
        while !claimed.insert(collision_key(&candidate)) {
            candidate = target_dir.join(format!("{stem}_{suffix}.png"));
            suffix += 1;
        }
        outputs.push(candidate);
    }

    outputs
}

pub fn format_size(bytes: u64) -> String {
    format!("{:.2}k", bytes as f64 / 1024.0)
}

pub fn format_delta(before: u64, after: u64) -> String {
    if before == 0 || before == after {
        return "0.0%".to_string();
    }
    let delta = ((after as f64 - before as f64) / before as f64) * 100.0;
    format!("{delta:+.1}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_size_and_delta() {
        assert_eq!(format_size(2048), "2.00k");
        assert_eq!(format_delta(100, 40), "-60.0%");
        assert_eq!(format_delta(100, 125), "+25.0%");
        assert_eq!(format_delta(100, 100), "0.0%");
        assert_eq!(format_delta(0, 10), "0.0%");
    }

    #[test]
    fn avoids_batch_output_collisions() {
        let out_dir = Path::new("out");
        let inputs = vec![
            PathBuf::from("dir1/icon.png"),
            PathBuf::from("dir2/icon.png"),
            PathBuf::from("dir2/icon.jpg"),
        ];
        let planned = plan_batch_outputs(&inputs, Some(out_dir));
        assert_eq!(
            planned,
            vec![
                PathBuf::from("out/icon.png"),
                PathBuf::from("out/icon_1.png"),
                PathBuf::from("out/icon_2.png"),
            ]
        );
    }
}
