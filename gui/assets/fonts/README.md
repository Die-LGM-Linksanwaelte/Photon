# Project icon fonts

Place self-created or properly licensed project icon fonts here.

Preferred format:

- `.ttf` or `.otf`
- Glyphs for custom icons in the Unicode Private Use Area, for example `U+E000`
- A source/license record for each font

The custom font is registered through `icons::add_custom_font`. For an embedded font,
use `egui::FontData::from_static(include_bytes!("../../assets/fonts/your-icon-font.ttf"))`
and keep the license in `THIRD_PARTY_NOTICES.md` or `gui/assets/fonts/LICENSES/`.

Do not place the font in this directory until its license permits redistribution.
