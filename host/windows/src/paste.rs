//! Turn one clipboard offer into a picture the window can show (LLP 1271.008 D12).
use exact_linux_api::pasted::{Pasted, Picture};
use exact_pkg_clipboard::{sanitize_png, SanitizeError, MAX_CLIPBOARD_BYTES, MAX_PIXELS};
use image::{codecs::bmp::BmpDecoder, codecs::png::PngEncoder, DynamicImage, ImageDecoder};
use serde_json::{json, Value};
use std::io::Cursor;
use std::path::Path;

const INVALID: &str = "INVALID_IMAGE";
pub(crate) const LARGE: &str = "PAYLOAD_TOO_LARGE";
const SAVE: &str = "SAVE_FAILED";
const DENIED: &str = "PermissionDenied: Paste needs the active window";
pub(crate) use crate::clipboard_data::UNAVAILABLE;

pub(crate) type Offer = Result<(u32, Option<Vec<u8>>), &'static str>;

/// The clipboard stays open across both sequence checks. Rendering a delayed
/// format can advance the sequence while the same owner still holds the copy.
pub(crate) fn while_open(
    expected: u32,
    sequence: impl Fn() -> u32,
    get: impl FnOnce() -> Result<Option<Vec<u8>>, &'static str>,
) -> Offer {
    if sequence() != expected {
        return Err(UNAVAILABLE);
    }
    let bytes = get()?;
    Ok((sequence(), bytes))
}

pub(crate) fn read(
    art: &crate::Artwork,
    active: impl Fn() -> bool,
    mut sequence: u32,
    formats: impl IntoIterator<Item = (u32, bool)>,
    mut fetch: impl FnMut(u32, u32) -> Offer,
) -> Result<Value, &'static str> {
    let mut failure = None;
    if !active() {
        return Err(DENIED);
    }
    for (format, dib) in formats {
        if !active() {
            return Err(DENIED);
        }
        let (rendered, bytes) = fetch(sequence, format)?;
        sequence = rendered;
        let Some(bytes) = bytes else {
            failure.get_or_insert(UNAVAILABLE);
            continue;
        };
        if !active() {
            return Err(DENIED);
        }
        let data = art.folder.as_deref().ok_or(SAVE)?;
        let tmp = data
            .with_file_name("tmp")
            .join(data.file_name().ok_or(SAVE)?);
        match paste(&art.pasted, &tmp, dib, bytes, &active) {
            Err(INVALID) => failure = Some(INVALID),
            result => return result,
        }
    }
    if let Some(error) = failure {
        return Err(error);
    }
    Ok(json!({"path": null, "type": null, "width": null, "height": null}))
}

fn bitmap(mut bytes: &mut [u8]) -> Result<Vec<u8>, &'static str> {
    // A packed V4 or V5 bitmap can carry all four masks in the header alone.
    // Give the decoder the shorter V3 header in place so it skips no pixels.
    if matches!(bytes.get(..4), Some([108 | 124, 0, 0, 0]))
        && bytes.get(16..20) == Some(&3u32.to_le_bytes())
    {
        let size = bytes[0] as usize;
        if bytes.len() < size {
            return Err(INVALID);
        }
        if bytes.get(size..size + 12) != Some(&bytes[40..52]) {
            let start = size - 56;
            bytes.copy_within(..56, start);
            bytes = &mut bytes[start..];
            bytes[0] = 56;
        }
    }
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(bytes)).map_err(|_| INVALID)?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 {
        return Err(INVALID);
    }
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(LARGE);
    }
    let picture = DynamicImage::from_decoder(decoder).map_err(|_| INVALID)?;
    let mut png = Vec::new();
    picture
        .write_with_encoder(PngEncoder::new(&mut png))
        .map_err(|_| INVALID)?;
    Ok(png)
}

fn paste(
    pictures: &Pasted,
    folder: &Path,
    dib: bool,
    mut bytes: Vec<u8>,
    current: impl Fn() -> bool,
) -> Result<Value, &'static str> {
    if bytes.len() > MAX_CLIPBOARD_BYTES {
        return Err(LARGE);
    }
    let png = if dib {
        bitmap(&mut bytes)?
    } else {
        sanitize_png(&exact_linux_api::copied_png(&bytes)?).map_err(|e| match e {
            SanitizeError::PayloadTooLarge { .. } => LARGE,
            _ => INVALID,
        })?
    };
    if png.len() > MAX_CLIPBOARD_BYTES {
        return Err(LARGE);
    }
    let side = |at| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    let mut id = [0; 16];
    getrandom::fill(&mut id).map_err(|_| SAVE)?;
    let key = format!("{:032x}", u128::from_ne_bytes(id));
    let picture = Picture::save(&png, folder, &key).map_err(|_| SAVE)?;
    if !current() {
        return Err(DENIED);
    }
    let path = pictures.keep(&key, picture).ok_or(SAVE)?;
    Ok(json!({"path": path, "type": "image/png", "width": side(16), "height": side(20)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] =
        include_bytes!("../../../modules/packages/clipboard/tests/image/assets/badge.png");
    const JPEG: &[u8] =
        include_bytes!("../../../modules/packages/clipboard/tests/image/assets/photo.jpg");

    #[test]
    fn fallback_reads_only_formats_of_the_same_copy() {
        use std::cell::Cell;
        let dir = tempfile::tempdir().unwrap();
        let mut art = crate::Artwork::default();
        art.folder = Some(dir.path().join("dev.example.paste"));
        for changed in [false, true] {
            let sequence = Cell::new(1);
            let fetch = |expected, format| {
                if changed && format == 2 {
                    sequence.set(3);
                }
                while_open(
                    expected,
                    || sequence.get(),
                    || {
                        if format == 1 {
                            sequence.set(2);
                            return Ok(Some(PNG[..50].to_vec()));
                        }
                        assert!(!changed, "read a different copy");
                        Ok(Some(bitmap_v5()))
                    },
                )
            };
            let result = read(&art, || true, 1, [(1, false), (2, true)], fetch);
            if changed {
                assert_eq!(result, Err(UNAVAILABLE));
            } else {
                let result = result.unwrap();
                assert_eq!(result["width"], 2);
                assert!(art.pasted.holds(result["path"].as_str().unwrap()));
                assert!(!dir.path().join("dev.example.paste").exists());
                assert!(dir.path().join("tmp/dev.example.paste").is_dir());
            }
        }
    }

    #[test]
    fn an_unavailable_format_does_not_hide_a_damaged_picture() {
        let dir = tempfile::tempdir().unwrap();
        let mut art = crate::Artwork::default();
        art.folder = Some(dir.path().join("dev.example.paste"));
        let formats = [None, Some(PNG[..50].to_vec()), Some(PNG.to_vec())];
        for count in 0..=3 {
            let result = read(
                &art,
                || true,
                1,
                (0..count).map(|i| (i, false)),
                |seq, i| Ok((seq, formats[i as usize].clone())),
            );
            match count {
                0 => assert!(result.unwrap()["path"].is_null()),
                1 => assert_eq!(result, Err(UNAVAILABLE)),
                2 => assert_eq!(result, Err(INVALID)),
                _ => assert_eq!(result.unwrap()["width"], 2),
            }
        }
    }

    fn bitmap_v5() -> Vec<u8> {
        let mut dib = vec![0; 124];
        dib[0] = 124;
        dib[4] = 2;
        dib[8] = 1;
        dib[12] = 1;
        dib[14] = 32;
        dib[16] = 3; // BI_BITFIELDS
        dib[20] = 8;
        dib[40..56].copy_from_slice(&[0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 255]);
        dib[56..60].copy_from_slice(&0x73524742u32.to_le_bytes());
        dib.extend([0, 0, 255, 255, 0, 255, 0, 128]);
        dib
    }

    #[test]
    fn webp_and_bitmap_v5_keep_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = Pasted::default();
        let pixels = [255, 0, 0, 255, 0, 255, 0, 128];
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .encode(&pixels, 2, 1, image::ExtendedColorType::Rgba8)
            .unwrap();
        let mut repeated = bitmap_v5();
        let masks = repeated[40..52].to_vec();
        repeated.splice(124..124, masks);
        for (dib, bytes) in [(false, webp), (true, bitmap_v5()), (true, repeated)] {
            let result = paste(&pictures, dir.path(), dib, bytes, || true).unwrap();
            let saved = pictures
                .read(result["path"].as_str().unwrap(), 1024)
                .unwrap();
            assert_eq!(exact_linux_api::png(&saved).unwrap().rgba, pixels);
        }
    }

    #[test]
    fn a_paste_keeps_only_upright_pixels_in_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = Pasted::default();
        for (bytes, width, height) in [(PNG, 2, 1), (JPEG, 16, 32)] {
            let result = paste(&pictures, dir.path(), false, bytes.to_vec(), || true).unwrap();
            let path = result["path"].as_str().unwrap();
            assert!(exact_linux_api::pasted::names(path));
            assert_eq!(
                result,
                json!({"path":path, "type":"image/png", "width":width, "height":height})
            );
            assert!(!Pasted::default().holds(path));
            let saved = pictures.read(path, u64::MAX).unwrap();
            let expected = exact_linux_api::copied_png(bytes).unwrap();
            assert_eq!(saved, exact_pkg_clipboard::sanitize_png(&expected).unwrap());
            assert!(!saved.windows(7).any(|s| s == b"private" || s == b"at home"));
            let pixels = exact_linux_api::png(&saved).unwrap();
            assert_eq!((pixels.width, pixels.height), (width, height));
            let rgb = &pixels.rgba;
            assert!(rgb[0] > 240 && rgb[1] < 16 && rgb[2] < 16);
            if width == 2 {
                assert_eq!(rgb[4..], [0, 255, 0, 255]);
            } else {
                assert!(rgb[rgb.len() - 2] > 240);
            }
        }
    }

    #[test]
    fn the_picture_loader_can_show_the_paste_only_in_its_window() {
        use std::sync::{mpsc, Arc};
        let dir = tempfile::tempdir().unwrap();
        let art = crate::Artwork::default();
        let result = paste(&art.pasted, dir.path(), false, PNG.to_vec(), || true).unwrap();
        let path = result["path"].as_str().unwrap();
        for (window, owns) in [(art, true), (crate::Artwork::default(), false)] {
            let mut window = window;
            window.folder = Some(dir.path().into());
            let (tx, rx) = mpsc::channel();
            let wake = Arc::new(move || {
                let _ = tx.send(());
            });
            let (mut ask, mut painter) = crate::artwork::pictures(
                window.into(),
                None,
                Default::default(),
                Arc::downgrade(&wake),
            );
            assert!(ask(path).is_none());
            rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            let outcome = painter.outcome(path).unwrap();
            if owns {
                assert_eq!(outcome.unwrap(), (2., 1.));
                assert!(ask(path).is_some());
            } else {
                assert!(outcome.is_err());
            }
        }
    }

    #[test]
    fn a_paste_checks_both_limits_and_cannot_publish_after_focus_loss() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = Pasted::default();
        let read = |bytes| paste(&pictures, dir.path(), false, bytes, || true);
        let mut large = PNG.to_vec();
        large[16..20].copy_from_slice(&8000u32.to_be_bytes());
        large[20..24].copy_from_slice(&8001u32.to_be_bytes());
        let crc = exact_pkg_clipboard::crc32_ieee(&large[12..29]);
        large[29..33].copy_from_slice(&crc.to_be_bytes());
        assert_eq!(read(large), Err("PAYLOAD_TOO_LARGE"));
        assert_eq!(read(vec![0; (64 << 20) + 1]), Err("PAYLOAD_TOO_LARGE"));
        assert_eq!(read(PNG[..50].to_vec()), Err("INVALID_IMAGE"));
        assert_eq!(
            paste(&pictures, dir.path(), false, PNG.to_vec(), || false),
            Err(DENIED)
        );
        let bad = dir.path().join("bad\0path");
        assert_eq!(
            paste(&pictures, &bad, false, PNG.to_vec(), || true),
            Err("SAVE_FAILED")
        );
    }

    #[test]
    fn a_windows_bitmap_honors_row_order_padding_and_reserved_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let pictures = Pasted::default();
        for (height, depth, pixels) in [
            (-2i32, 32u16, [0, 0, 255, 0, 0, 255, 0, 0]),
            (2, 32, [0, 255, 0, 0, 0, 0, 255, 0]),
            (2, 24, [0, 255, 0, 1, 0, 0, 255, 2]),
        ] {
            let mut dib = vec![0; 40];
            dib[0] = 40;
            dib[4] = 1;
            dib[8..12].copy_from_slice(&height.to_le_bytes());
            dib[12] = 1;
            dib[14..16].copy_from_slice(&depth.to_le_bytes());
            dib.extend(pixels);
            let read = |bytes: &[u8]| paste(&pictures, dir.path(), true, bytes.to_vec(), || true);
            let result = read(&dib).unwrap();
            let saved = pictures
                .read(result["path"].as_str().unwrap(), 1024)
                .unwrap();
            let pixels = exact_linux_api::png(&saved).unwrap();
            assert_eq!(pixels.rgba, [255, 0, 0, 255, 0, 255, 0, 255]);
            assert_eq!(read(&dib[..44]), Err("INVALID_IMAGE"));
            dib[4..8].copy_from_slice(&8000i32.to_le_bytes());
            dib[8..12].copy_from_slice(&8001i32.to_le_bytes());
            assert_eq!(read(&dib), Err("PAYLOAD_TOO_LARGE"));
            dib[4..8].fill(0);
            assert_eq!(read(&dib), Err("INVALID_IMAGE"));
        }
    }
}
