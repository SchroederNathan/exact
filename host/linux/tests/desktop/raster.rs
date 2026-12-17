use super::*;

#[test]
fn seeded_only_the_same_raster_and_fit_keep_the_drawing() {
    let image = || {
        Arc::new(api::Raster {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        })
    };
    let mut drawn = Drawing::default();
    let mut photo = Photo {
        asset: Some(Asset::Pixels(image())),
        failed: false,
        fit: 0,
    };
    assert!(drawn.changed(&photo));
    assert!(!drawn.changed(&photo));
    photo.fit = 2;
    assert!(drawn.changed(&photo));
    photo.asset = Some(Asset::Pixels(image()));
    assert!(drawn.changed(&photo));
    assert!(!drawn.changed(&photo));
    let saved = photo.asset.take();
    assert!(drawn.changed(&photo));
    photo.failed = true;
    assert!(drawn.changed(&photo));
    photo.asset = saved;
    assert!(drawn.changed(&photo));
}

#[test]
fn seeded_source_follows_the_new_context_without_converting_again() {
    let image = Arc::new(api::Raster {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 128, 0, 0, 255, 255],
    });
    let source = std::cell::OnceCell::new();
    let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 6, 1).unwrap();
    let draw = |left, scale| {
        let cr = cairo::Context::new(&surface).unwrap();
        cr.translate(left, 0.);
        cr.scale(scale, 1.);
        cr.rectangle(0., 0., 2., 1.);
        cr.clip();
        paint_pixels(&cr, &source, &image).unwrap();
        cr.source()
    };
    let first = draw(0., 1.);
    let second = draw(2., 2.);
    assert_eq!(first.to_raw_none(), second.to_raw_none());
    let bytes = surface.data().unwrap();
    let pixels = bytes.as_chunks::<4>().0;
    assert_eq!(u32::from_ne_bytes(pixels[0]), 0x80800000);
    assert_eq!(u32::from_ne_bytes(pixels[1]), 0xff0000ff);
    assert_eq!(pixels[2], pixels[0]);
    assert_eq!(pixels[5], pixels[1]);
}

#[test]
fn seeded_cairo_pixels_match_the_native_conversion_at_every_alpha() {
    let rgba = (0..=255u8)
        .flat_map(|a| (0..=255u8).flat_map(move |v| [v, 255 - v, v.rotate_left(3), a]))
        .collect::<Vec<_>>();
    let original = gtk4::gdk_pixbuf::Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba.clone()),
        gtk4::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        256,
        256,
        1024,
    );
    let image = Arc::new(api::Raster {
        width: 256,
        height: 256,
        rgba,
    });
    let render = |native| {
        let mut surface = cairo::ImageSurface::create(cairo::Format::ARgb32, 256, 256).unwrap();
        let cr = cairo::Context::new(&surface).unwrap();
        if native {
            cr.set_source_pixbuf(&original, 0., 0.);
            cr.paint().unwrap();
        } else {
            paint_pixels(&cr, &std::cell::OnceCell::new(), &image).unwrap();
        }
        drop(cr);
        let result = surface.data().unwrap().to_vec();
        result
    };
    let expected = render(true);
    let actual = render(false);
    for (i, (a, b)) in actual
        .chunks_exact(4)
        .zip(expected.chunks_exact(4))
        .enumerate()
    {
        assert_eq!(a, b, "channel {}, alpha {}", i % 256, i / 256);
    }
}
