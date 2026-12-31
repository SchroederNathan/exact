use super::server::Server;
use exact_apple_tool::{build, simulator::Simulator, Result};
use exact_module_schema::local::vision::PACKAGE_ID;
use std::{fs, io::Cursor, path::Path, time::Duration};

const PHOTO: &[u8] = include_bytes!("../../../../modules/packages/vision/tests/corners.png");
const SIDEWAYS: &[u8] = include_bytes!("../../../../modules/packages/vision/tests/sideways.jpg");

fn app(dir: &Path, server: &Server, id: &str) -> Result<()> {
    fs::write(
        dir.join("app.json"),
        serde_json::json!({
            "app": {"id": id, "name": "Crop"},
            "packages": [PACKAGE_ID],
            "grants": ["fs.read app:/tmp/corners.png", "fs.read app:/tmp/sideways.jpg"],
        })
        .to_string(),
    )?;
    fs::write(
        dir.join("app.contract"),
        r#"use cropImage, resizeImage, ResizedImage, VisionBox from "VISION"

component App:
  mutation invalid as shape string on failed(e):
    send cropped = cropImage(image="app:/tmp/corners.png", crop=VisionBox(x=2.4, y=1.2, width=4.5, height=3.6))
  mutation cropped as shape string then upload
  mutation status as shape number then shrink
  mutation impossible as shape ResizedImage on failed(e):
    send small = resizeImage(image="app:/tmp/sideways.jpg", maxSide=160, maxBytes=2500)
  mutation small as shape ResizedImage then uploadSmall
  mutation smallStatus as shape number then shrinkPart
  mutation part as shape ResizedImage then uploadPart
  mutation partStatus as shape number

  action prepare:
    send invalid = cropImage(image="app:/tmp/corners.png", crop=VisionBox(x=2, y=1, width=8, height=4))
  action upload:
    send status = sendPhoto(cropped ?? "")
  action shrink:
    send impossible = resizeImage(image="app:/tmp/sideways.jpg", maxBytes=1)
  action uploadSmall:
    if (small?.width ?? 120) < 120 && (small?.size ?? 9999) <= 2500:
      send smallStatus = sendPhoto(small?.path ?? "")
  action shrinkPart:
    send part = resizeImage(image="app:/tmp/sideways.jpg", crop=VisionBox(x=120, y=0, width=120, height=160))
  action uploadPart:
    send partStatus = sendPhoto(part?.path ?? "")
  task start mount:
    after(1, prepare)
  view:
    text `${status ?? 0}`
"#.replace("VISION", PACKAGE_ID),
    )?;
    fs::write(
        dir.join("app.ts"),
        include_str!("../../../../modules/packages/vision/tests/visitor/app.ts")
            .replace("https://uploads.example.com", &server.origin),
    )?;
    Ok(())
}

fn receive(server: &mut Server) -> usize {
    (0..3)
        .map_while(|_| {
            let (_, mut socket) = server.next_within(Duration::from_secs(20))?;
            Server::answer(&mut socket, 201, b"");
            Some(())
        })
        .count()
}

fn body(server: &Server, i: usize) -> Vec<u8> {
    assert_eq!(server.received[i]["method"], "PUT");
    serde_json::from_value(server.received[i]["body"].clone()).unwrap()
}

/// Returns the size and the colors near the four corners.
fn jpeg(bytes: &[u8]) -> ((usize, usize), [[u8; 3]; 4]) {
    // Image I/O adds an EXIF block with the size and color space of the copy. It must hold
    // no orientation (0112), GPS block (8825) or text from the source.
    for tag in [
        &b"\x01\x12\x00\x03"[..],
        b"\x88\x25\x00\x04",
        b"Test camera",
        b"2026:01:02",
    ] {
        assert!(!bytes.windows(tag.len()).any(|part| part == tag));
    }
    let mut decoder = zune_jpeg::JpegDecoder::new(Cursor::new(bytes));
    let pixels = decoder.decode().unwrap();
    let (w, h) = decoder.dimensions().unwrap();
    let color = |x, y| {
        let i = (y * w + x) * 3;
        // JPEG changes flat colors slightly.
        [0, 1, 2].map(|c| if pixels[i + c] > 127 { 255 } else { 0 })
    };
    (
        (w, h),
        [
            color(3, 3),
            color(w - 4, 3),
            color(3, h - 4),
            color(w - 4, h - 4),
        ],
    )
}

fn check(server: Server) {
    let mut reader = png::Decoder::new(Cursor::new(body(&server, 0)))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    // EXIF 6 turns the 7 × 9 file upright. The rectangle touches five columns and four rows.
    assert_eq!((frame.width, frame.height), (5, 4));
    let stride = frame.color_type.samples();
    let rgb = |i| &pixels[i * stride..][..3];
    assert_eq!(rgb(0), [255, 0, 0]);
    assert_eq!(rgb(4), [0, 255, 0]);
    assert_eq!(rgb(15), [0, 0, 255]);
    assert_eq!(rgb(19), [255, 255, 0]);

    let small = body(&server, 1);
    assert!(small.len() <= 2500, "{} bytes", small.len());
    let ((w, h), corners) = jpeg(&small);
    // Lower quality alone does not fit 120 × 160 in the limit.
    assert!(
        w < 120 && h < 160 && (w * 4).abs_diff(h * 3) <= 4,
        "{w} × {h}"
    );
    let green = [0, 255, 0];
    assert_eq!(corners, [[255, 0, 0], green, [0, 0, 255], [255, 255, 0]]);
    let (size, corners) = jpeg(&body(&server, 2));
    assert_eq!(size, (120, 160));
    assert_eq!([corners[0], corners[1]], [green; 2]);
}

#[test]
#[ignore = "builds an app and sends the picture from AppKit"]
fn macos() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut server = Server::new();
    let tmp = tempfile::Builder::new()
        .prefix("dev.exact.crop-")
        .tempdir()?;
    let id = tmp.path().file_name().unwrap().to_str().unwrap();
    app(dir.path(), &server, id)?;
    let product = exact_macos::build_app(
        dir.path(),
        &exact_macos::MacosBuildOptions {
            unsigned: true,
            release: true,
            ..Default::default()
        },
    )
    .unwrap();
    fs::write(tmp.path().join("corners.png"), PHOTO)?;
    fs::write(tmp.path().join("sideways.jpg"), SIDEWAYS)?;
    let mut child = std::process::Command::new(product.executable)
        .arg("--exact-background")
        .spawn()?;
    let received = receive(&mut server);
    if child.try_wait()?.is_none() {
        child.kill()?;
    }
    child.wait()?;
    assert_eq!(received, 3);
    check(server);
    Ok(())
}

#[test]
#[ignore = "builds an app and sends the picture from the iOS simulator"]
fn ios() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut server = Server::new();
    app(dir.path(), &server, "dev.exact.crop")?;
    let product = build::build_simulator_app("crop", &dir.path().join("app.contract"))?;
    let mut device = Simulator::named("crop")?;
    device.install(&product)?;
    let tmp = device.documents(&product)?.join("../tmp");
    fs::write(tmp.join("corners.png"), PHOTO)?;
    fs::write(tmp.join("sideways.jpg"), SIDEWAYS)?;
    let pid = device.start(&product, &[])?;
    let received = receive(&mut server);
    device.stop(pid)?;
    device.delete()?;
    assert_eq!(received, 3);
    check(server);
    Ok(())
}
