//! Optional Windows font fallback. Uses fonts already installed on the user's PC.
//! No font files are embedded in the executable or distributed with the project.
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

pub fn install(ctx: &egui::Context) -> String {
    #[cfg(windows)]
    {
        use std::{fs, path::PathBuf, sync::Arc};
        let root = std::env::var_os("WINDIR")
            .or_else(|| std::env::var_os("SystemRoot"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        let mut definitions = FontDefinitions::default();
        // These are OS-provided fonts. Priority is explicit: familiar UI text,
        // symbols, then emoji; egui's bundled fallback fonts remain available.
        let candidates = [
            ("windows-ui", "segoeui.ttf", "Segoe UI"),
            ("windows-symbols", "seguisym.ttf", "Segoe UI Symbol"),
            ("windows-emoji", "seguiemj.ttf", "Segoe UI Emoji"),
        ];
        let mut installed = Vec::new();
        for (key, file, label) in candidates {
            let path = root.join(file);
            let Ok(metadata) = fs::metadata(&path) else { continue };
            // Reject malformed or unreasonably large files. Font atlas glyphs
            // are generated lazily by egui; we do not preload the entire font.
            if metadata.len() < 4096 || metadata.len() > 16 * 1024 * 1024 {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else { continue };
            definitions.font_data.insert(
                key.to_owned(), Arc::new(FontData::from_owned(bytes)));
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                // Keep the built-in Hack font first for monospace/code blocks.
                // Segoe UI is proportional and must not replace it.
                if family == FontFamily::Monospace && key == "windows-ui" {
                    continue;
                }
                if let Some(order) = definitions.families.get_mut(&family) {
                    // Windows fonts precede bundled emoji fallbacks, but not
                    // the primary monospaced editor/code font.
                    let index = if family == FontFamily::Monospace {
                        if key == "windows-symbols" { 1 } else { 2 }
                    } else {
                        installed.len()
                    };
                    order.insert(index.min(order.len()), key.to_owned());
                }
            }
            installed.push(label);
        }
        if !installed.is_empty() {
            ctx.set_fonts(definitions);
            format!("Шрифты Windows: {}", installed.join(", "))
        } else {
            "Системные шрифты Windows недоступны; используются шрифты egui".into()
        }
    }
    #[cfg(not(windows))]
    {
        let _ = ctx;
        "Используются встроенные шрифты egui".into()
    }
}

/// Decide whether a complex emoji sequence can be displayed by the active
/// fonts. When not, the UI uses a readable shortcode instead of a tofu square.
pub fn emoji_supported(ctx: &egui::Context, text: &str) -> bool {
    let font_id = egui::FontId::proportional(16.0);
    ctx.fonts(|fonts| fonts.has_glyphs(&font_id, text))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_windows_font_loader_never_bundles_or_downloads_font_data() {
        // The only font paths in the source are standard local Windows names.
        let source = include_str!("font_support.rs");
        assert!(source.contains("seguisym.ttf"));
        assert!(source.contains("seguiemj.ttf"));
        assert!(!source.contains(&["include", "_bytes", "!"].concat()));
    }

    #[cfg(windows)]
    #[test]
    fn installed_windows_fonts_can_initialize_egui_without_a_display() {
        let ctx = eframe::egui::Context::default();
        let _report = super::install(&ctx);
        let _ = ctx.run(eframe::egui::RawInput::default(), |ctx| {
            let font = eframe::egui::FontId::proportional(16.0);
            ctx.fonts(|fonts| {
                assert!(fonts.has_glyphs(&font, "Привет"));
            });
        });
    }
}
