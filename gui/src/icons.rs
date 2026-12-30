//! Icon font setup and project-owned icon constants.

pub use egui_phosphor::regular;

/// Register the bundled icon fonts with an egui context.
pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let proportional_fonts = fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .expect("egui proportional font family must exist");
    if let Some(index) = proportional_fonts
        .iter()
        .position(|font| font == "phosphor")
    {
        let phosphor = proportional_fonts.remove(index);
        proportional_fonts.insert(1.min(proportional_fonts.len()), phosphor);
    }

    // To add a project-specific icon font:
    // 1. Add a licensed `.ttf`/`.otf` file to `gui/assets/fonts/`.
    // 2. Call `add_custom_font` below with `egui::FontData::from_static(...)`.
    // 3. Add the glyph constants to [`custom`] and use them as text in egui widgets.

    ctx.set_fonts(fonts);
}

/// Add a project-owned icon font as a fallback for proportional and monospace text.
pub fn add_custom_font(
    fonts: &mut egui::FontDefinitions,
    name: &str,
    font: egui::FontData,
) {
    fonts.font_data.insert(name.to_owned(), font);
    fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .expect("egui proportional font family must exist")
        .push(name.to_owned());
    fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .expect("egui monospace font family must exist")
        .push(name.to_owned());
}

/// Project-owned icon glyphs.
///
/// Keep custom glyphs in the Unicode Private Use Area (for example U+E000..U+F8FF).
/// Replace these example constants only after the matching glyph is added to the font.
pub mod custom {
    pub const PLUGIN: &str = "\u{e000}";
    pub const OUTPUT: &str = "\u{e001}";
}
