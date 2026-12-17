//! Only the glyph lookup in GPUI's SVG renderer and the color table check in
//! its WGPU backend use this API. All font parsing is delegated to Fontations.
#![forbid(unsafe_code)]

use read_fonts::{
    FontRef, ReadError, TableProvider,
    tables::{
        cbdt::Cbdt,
        cmap::{CmapSubtable, PlatformId},
        colr::Colr,
        sbix::Sbix,
    },
    types::GlyphId,
};

pub struct Face<'a>(FontRef<'a>);

pub struct ColorTables<'a> {
    pub colr: Option<Colr<'a>>,
    pub cbdt: Option<Cbdt<'a>>,
    pub sbix: Option<Sbix<'a>>,
}

impl<'a> Face<'a> {
    pub fn parse(data: &'a [u8], index: u32) -> Result<Self, ReadError> {
        let font = FontRef::from_index(data, index)?;
        // A table directory alone is insufficient for a usable face.
        font.head()?;
        font.hhea()?;
        font.maxp()?;
        Ok(Self(font))
    }

    pub fn glyph_index(&self, ch: char) -> Option<GlyphId> {
        let cmap = self.0.cmap().ok()?;
        // A symbol or Mac Roman mapping must not suppress Unicode fallback.
        cmap.encoding_records().iter().find_map(|record| {
            let table = record.subtable(cmap.offset_data()).ok()?;
            match (record.platform_id(), record.encoding_id()) {
                (PlatformId::Unicode, _) | (PlatformId::Windows, 1) => {}
                (PlatformId::Windows, 10)
                    if matches!(table, CmapSubtable::Format12(_) | CmapSubtable::Format13(_)) => {}
                _ => return None,
            }
            table.map_codepoint(ch).filter(|glyph| glyph.to_u32() != 0)
        })
    }

    pub fn tables(&self) -> ColorTables<'a> {
        ColorTables {
            colr: self.0.colr().ok(),
            cbdt: self.0.cblc().ok().and_then(|_| self.0.cbdt().ok()),
            sbix: self.0.sbix().ok(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_missing_or_truncated_font_tables() {
        for bytes in [&[][..], b"ttcf", &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]] {
            assert!(Face::parse(bytes, 0).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_text_and_color_fonts_select_different_fallbacks() {
        let fonts = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts");
        let text = std::fs::read(fonts.join("segoeui.ttf")).unwrap();
        let face = Face::parse(&text, 0).unwrap();
        assert!(Face::parse(&text, 1).is_err());
        assert!(face.glyph_index('Ж').is_some());
        assert!(face.glyph_index('\u{10ffff}').is_none());
        let tables = face.tables();
        assert!(tables.colr.is_none() && tables.cbdt.is_none() && tables.sbix.is_none());

        let emoji = std::fs::read(fonts.join("seguiemj.ttf")).unwrap();
        let face = Face::parse(&emoji, 0).unwrap();
        assert!(face.glyph_index('\u{1f600}').is_some());
        let tables = face.tables();
        assert!(tables.colr.is_some() || tables.cbdt.is_some() || tables.sbix.is_some());
    }
}
