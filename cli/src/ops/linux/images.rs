use super::api;

// Linux admission has already validated each image and bounded its decoded size.
pub(super) fn refilter_png(data: &[u8]) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    reader.finish().ok()?;
    let info = reader.info();
    if info.srgb.is_some()
        || info.source_gamma.is_some()
        || info.source_chromaticities.is_some()
        || info.icc_profile.is_some()
        || info.exif_metadata.is_some()
    {
        return None;
    }
    let mut packed = Vec::new();
    let mut output = png::Encoder::new(&mut packed, frame.width, frame.height);
    output.set_color(frame.color_type);
    output.set_compression(png::Compression::High);
    output.set_filter(png::Filter::Sub);
    let mut writer = output.write_header().ok()?;
    if frame.width * frame.height < 64 * 1024 {
        writer.write_image_data(&pixels).ok()?;
    } else {
        // PNG Sub subtracts the same channel of the pixel to the left.
        let stride = frame.color_type.samples();
        let mut rows = Vec::with_capacity(frame.buffer_size() + frame.height as usize);
        for row in pixels[..frame.buffer_size()].chunks_exact(frame.line_size) {
            rows.push(1);
            rows.extend_from_slice(&row[..stride]);
            for (&value, &left) in row[stride..].iter().zip(row) {
                rows.push(value.wrapping_sub(left));
            }
        }
        pixels.resize(data.len(), 0);
        let (body, status) =
            zlib_rs::compress_slice(&mut pixels, &rows, zlib_rs::DeflateConfig::new(8));
        if status != zlib_rs::ReturnCode::Ok {
            return None;
        }
        writer.write_chunk(png::chunk::IDAT, body).ok()?;
    }
    writer.finish().ok()?;
    (packed.len() < data.len()).then_some(packed)
}

pub(super) fn compact_pngs(images: &mut api::Images) {
    let mut files: Vec<_> = images
        .files
        .iter_mut()
        .filter(|(path, _)| path.to_ascii_lowercase().ends_with(".png"))
        .collect();
    files.sort_unstable_by(|(_, a), (_, b)| (a.len(), a).cmp(&(b.len(), b)));
    let mut groups: Vec<_> = files.chunk_by_mut(|a, b| a.1 == b.1).collect();
    let batch = groups.len().div_ceil(4).max(1);
    std::thread::scope(|scope| {
        for groups in groups.chunks_mut(batch) {
            scope.spawn(move || {
                for group in groups {
                    if let Some(packed) = refilter_png(group[0].1) {
                        for (_, bytes) in group.iter_mut() {
                            bytes.clone_from(&packed);
                        }
                    }
                }
            });
        }
    });
}
