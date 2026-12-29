//! Reads a photo file: its size, its comment, when it was taken, and the EXIF facts a photo shows.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use exif::{Field, In, Reader, Tag, Value};
use laravel::time::Timestamp;

use larafin_db::PhotoInfo;

/// What a photo file tells; a field the file lacks, or cannot be read for, stays unset.
#[derive(Default)]
pub(crate) struct Facts {
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub comment: Option<String>,
    pub taken: Option<Timestamp>,
    pub info: PhotoInfo,
}

/// Reads a photo file. Never fails: what cannot be read is left unset.
pub(crate) fn read(path: &Path) -> Facts {
    let (width, height) = image::image_dimensions(path).map_or((None, None), |(w, h)| (Some(i64::from(w)), Some(i64::from(h))));
    let exif = File::open(path).ok().and_then(|file| Reader::new().read_from_container(&mut BufReader::new(file)).ok());
    let field = |tag: Tag| exif.as_ref().and_then(|e| e.get_field(tag, In::PRIMARY));
    // Degrees, minutes and seconds to degrees; the reference letter (S, W) gives the sign.
    let dms = |tag: Tag, reference: Tag, negative: &str| {
        let values = rationals(field(tag));
        let &[d, m, s] = values.as_slice() else { return None };
        let sign = if ascii(field(reference)).as_deref() == Some(negative) { -1.0 } else { 1.0 };
        Some(sign * (d + m / 60.0 + s / 3600.0))
    };
    let taken = ascii(field(Tag::DateTimeOriginal))
        .or_else(|| ascii(field(Tag::DateTime)))
        // EXIF writes `2019:07:14 15:30:00`, without a zone: read as UTC, as Jellyfin does.
        .and_then(|s| format!("{}Z", s.replacen(':', "-", 2).replacen(' ', "T", 1)).parse().ok());
    let altitude = rationals(field(Tag::GPSAltitude)).first().map(|&a| if uint(field(Tag::GPSAltitudeRef)) == Some(1) { -a } else { a });
    Facts {
        width,
        height,
        comment: ascii(field(Tag::ImageDescription)).or_else(|| jpeg_comment(path)),
        taken,
        info: PhotoInfo {
            camera_make: ascii(field(Tag::Make)),
            camera_model: ascii(field(Tag::Model)),
            exposure_time: rationals(field(Tag::ExposureTime)).first().copied(),
            focal_length: rationals(field(Tag::FocalLength)).first().copied(),
            orientation: uint(field(Tag::Orientation)).and_then(|o| u16::try_from(o).ok()),
            latitude: dms(Tag::GPSLatitude, Tag::GPSLatitudeRef, "S"),
            longitude: dms(Tag::GPSLongitude, Tag::GPSLongitudeRef, "W"),
            altitude,
            iso_speed_rating: uint(field(Tag::PhotographicSensitivity)),
        },
    }
}

pub(crate) fn ascii(field: Option<&Field>) -> Option<String> {
    let Value::Ascii(parts) = &field?.value else { return None };
    clean(&String::from_utf8_lossy(parts.first()?))
}

pub(crate) fn uint(field: Option<&Field>) -> Option<u32> {
    field?.value.get_uint(0)
}

pub(crate) fn rationals(field: Option<&Field>) -> Vec<f64> {
    match field.map(|f| &f.value) {
        Some(Value::Rational(values)) => values.iter().map(|r| r.to_f64()).collect(),
        _ => Vec::new(),
    }
}

/// Text without its surrounding spaces and NUL bytes; None when nothing is left.
pub(crate) fn clean(text: &str) -> Option<String> {
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!text.is_empty()).then(|| text.to_owned())
}

/// The text of a JPEG's first COM segment, read segment by segment up to the image data.
pub(crate) fn jpeg_comment(path: &Path) -> Option<String> {
    let mut file = BufReader::new(File::open(path).ok()?);
    let mut head = [0u8; 2];
    file.read_exact(&mut head).ok()?;
    if head != [0xFF, 0xD8] {
        return None;
    }
    loop {
        let mut marker = [0u8; 2];
        file.read_exact(&mut marker).ok()?;
        if marker[0] != 0xFF || marker[1] == 0xDA {
            return None;
        }
        let mut length = [0u8; 2];
        file.read_exact(&mut length).ok()?;
        let mut data = vec![0u8; usize::from(u16::from_be_bytes(length)).checked_sub(2)?];
        file.read_exact(&mut data).ok()?;
        if marker[1] == 0xFE {
            return clean(&String::from_utf8_lossy(&data));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat};

    use super::read;

    /// A 4×2 JPEG, with a COM segment holding `comment` right after its start-of-image marker when given.
    fn jpeg(comment: Option<&str>) -> Vec<u8> {
        let mut bytes = Vec::new();
        DynamicImage::new_rgb8(4, 2).write_to(&mut Cursor::new(&mut bytes), ImageFormat::Jpeg).unwrap();
        let Some(text) = comment else { return bytes };
        let mut with = bytes[..2].to_vec();
        with.extend([0xFF, 0xFE]);
        with.extend(((text.len() + 2) as u16).to_be_bytes());
        with.extend(text.as_bytes());
        with.extend(&bytes[2..]);
        with
    }

    #[test]
    fn size_and_comment_are_read() {
        let path = std::env::temp_dir().join("larafin-exif-com.jpg");
        fs::write(&path, jpeg(Some("Bonjour"))).unwrap();
        let facts = read(&path);
        assert_eq!((facts.width, facts.height, facts.comment.as_deref()), (Some(4), Some(2), Some("Bonjour")));
        fs::write(&path, jpeg(None)).unwrap();
        let facts = read(&path);
        assert_eq!((facts.width, facts.height, facts.comment), (Some(4), Some(2), None));
        fs::remove_file(path).unwrap();
    }
}
