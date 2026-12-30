use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

const CANDIDATE_PATHS: &[&str] = &[
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
    "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
    "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
    "/System/Library/Fonts/PingFang.ttc",
    "/System/Library/Fonts/STHeiti Medium.ttc",
    r"C:\Windows\Fonts\msyh.ttc",
    r"C:\Windows\Fonts\msyh.ttf",
    r"C:\Windows\Fonts\simhei.ttf",
    r"C:\Windows\Fonts\simsun.ttc",
];

const FONT_NAME_KEYWORDS: &[&str] = &[
    "NotoSansCJK",
    "SourceHanSans",
    "wqy",
    "msyh",
    "PingFang",
];

fn scan_font_dir(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }

    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return;
    };

    let mut entries: Vec<PathBuf> = read_dir
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect();
    entries.sort();

    for path in entries {
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };

        if meta.is_dir() {
            scan_font_dir(&path, depth - 1, out);
        } else if meta.is_file() {
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let lower_name = name.to_ascii_lowercase();
            if FONT_NAME_KEYWORDS
                .iter()
                .any(|keyword| lower_name.contains(&keyword.to_ascii_lowercase()))
            {
                out.push(path);
            }
        }
    }
}

pub fn install_cjk_fonts(ctx: &egui::Context) -> bool {
    let mut candidates: Vec<PathBuf> = Vec::new();

    for candidate in CANDIDATE_PATHS {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            candidates.push(path);
        }
    }

    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        scan_font_dir(&home.join(".local/share/fonts"), 3, &mut candidates);
        scan_font_dir(&home.join(".fonts"), 3, &mut candidates);
    }

    for path in &candidates {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut font_data = FontData::from_owned(bytes);
                if path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ttc"))
                {
                    font_data.index = 0;
                }

                let mut definitions = FontDefinitions::default();
                definitions
                    .font_data
                    .insert("cjk".to_owned(), Arc::new(font_data));

                for family in [FontFamily::Proportional, FontFamily::Monospace] {
                    definitions
                        .families
                        .entry(family)
                        .or_default()
                        .push("cjk".to_owned());
                }

                ctx.set_fonts(definitions);
                return true;
            }
            Err(err) => {
                eprintln!(
                    "warning: failed to read CJK font {}: {err}",
                    path.display()
                );
            }
        }
    }

    eprintln!(
        "warning: no system CJK font found; Chinese text may render as tofu (install Noto Sans CJK or WenQuanYi)"
    );
    false
}
