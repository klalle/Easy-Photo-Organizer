//! EXIF: infotext, orientering och inbäddad miniatyr.

use std::io::Cursor;

use exif::{Exif, In, Tag, Value};

#[derive(Clone, Debug, Default)]
pub struct ExifInfo {
    pub date: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub focal: Option<String>,
    pub aperture: Option<String>,
    pub exposure: Option<String>,
    pub iso: Option<String>,
    /// EXIF-orientering 1–8 (1 = normal).
    pub orientation: u8,
}

impl ExifInfo {
    pub fn is_empty(&self) -> bool {
        self.date.is_none() && self.camera.is_none() && self.exposure.is_none()
    }
}

pub struct Parsed {
    pub info: ExifInfo,
    /// Den inbäddade JPEG-miniatyren, om den finns.
    pub thumbnail: Option<Vec<u8>>,
}

pub fn parse(bytes: &[u8]) -> Option<Parsed> {
    let exif = exif::Reader::new()
        .read_from_container(&mut Cursor::new(bytes))
        .ok()?;
    let info = ExifInfo {
        date: ascii(&exif, Tag::DateTimeOriginal)
            .or_else(|| ascii(&exif, Tag::DateTime))
            .map(|d| pretty_date(&d)),
        camera: camera(&exif),
        lens: ascii(&exif, Tag::LensModel),
        focal: shown(&exif, Tag::FocalLength),
        aperture: shown(&exif, Tag::FNumber),
        exposure: shown(&exif, Tag::ExposureTime),
        iso: shown(&exif, Tag::PhotographicSensitivity),
        orientation: exif
            .get_field(Tag::Orientation, In::PRIMARY)
            .and_then(|f| f.value.get_uint(0))
            .filter(|o| (1..=8).contains(o))
            .unwrap_or(1) as u8,
    };
    Some(Parsed {
        thumbnail: thumbnail(&exif),
        info,
    })
}

fn ascii(exif: &Exif, tag: Tag) -> Option<String> {
    let f = exif.get_field(tag, In::PRIMARY)?;
    let Value::Ascii(ref v) = f.value else {
        return None;
    };
    let s = String::from_utf8_lossy(v.first()?);
    let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
    (!s.is_empty()).then(|| s.to_string())
}

fn shown(exif: &Exif, tag: Tag) -> Option<String> {
    let f = exif.get_field(tag, In::PRIMARY)?;
    Some(f.display_value().with_unit(exif).to_string())
}

fn camera(exif: &Exif) -> Option<String> {
    let make = ascii(exif, Tag::Make);
    let model = ascii(exif, Tag::Model);
    match (make, model) {
        (Some(make), Some(model)) => {
            // Modellen innehåller ofta redan märket ("Canon EOS R5").
            let first = make.split_whitespace().next().unwrap_or("").to_lowercase();
            if model.to_lowercase().starts_with(&first) {
                Some(model)
            } else {
                Some(format!("{make} {model}"))
            }
        }
        (a, b) => a.or(b),
    }
}

fn thumbnail(exif: &Exif) -> Option<Vec<u8>> {
    let off = exif
        .get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)?
        .value
        .get_uint(0)? as usize;
    let len = exif
        .get_field(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)?
        .value
        .get_uint(0)? as usize;
    exif.buf()
        .get(off..off.checked_add(len)?)
        .map(|b| b.to_vec())
}

/// "2024:05:01 12:34:56" → "2024-05-01 12:34:56"
fn pretty_date(d: &str) -> String {
    let mut s = d.to_string();
    if s.len() >= 10 && s.as_bytes()[4] == b':' && s.as_bytes()[7] == b':' {
        s.replace_range(4..5, "-");
        s.replace_range(7..8, "-");
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn date() {
        assert_eq!(
            super::pretty_date("2024:05:01 12:34:56"),
            "2024-05-01 12:34:56"
        );
    }
}
