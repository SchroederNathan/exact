#![cfg(all(windows, feature = "clipboard-image"))]
//! The only test in this process owns a separate window station and clipboard.
#[path = "desktop/isolated.rs"]
mod isolated;
#[allow(dead_code)]
#[path = "desktop/process.rs"]
mod process;

use exact_windows::{
    clipboard::{self, ClipboardService},
    Artwork,
};
use std::{cell::Cell, fs};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::{GetObjectW, BITMAP, HGDIOBJ},
    System::{
        DataExchange::*,
        Memory::*,
        Ole::{CF_BITMAP, CF_DIB, CF_UNICODETEXT},
        StationsAndDesktops::*,
        Threading::*,
    },
    UI::WindowsAndMessaging::*,
};
use windows_core::{w, Owned, Result};

struct Restore(HWINSTA);

impl Drop for Restore {
    fn drop(&mut self) {
        unsafe { SetProcessWindowStation(self.0).unwrap() }
    }
}

fn check_bitmap() -> Result<()> {
    unsafe {
        OpenClipboard(None)?;
        let block = HGLOBAL(GetClipboardData(CF_DIB.0.into())?.0);
        assert!(GlobalSize(block) >= 56);
        let raw = GlobalLock(block);
        assert!(!raw.is_null());
        let dib = std::slice::from_raw_parts(raw.cast::<u8>(), 56);
        assert_eq!(&dib[..8], &[40, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(&dib[8..12], &2i32.to_le_bytes());
        assert_eq!(&dib[12..16], &[1, 0, 32, 0]);
        assert_eq!(&dib[20..24], &16u32.to_le_bytes());
        assert_eq!(
            &dib[40..],
            &[255, 0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 0, 127, 127, 127, 0]
        );
        let _ = GlobalUnlock(block);

        // Readers can ask Windows to synthesize a bitmap from the DIB.
        let handle = GetClipboardData(CF_BITMAP.0.into())?;
        let mut bitmap = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        let read = GetObjectW(
            HGDIOBJ(handle.0),
            size,
            Some(std::ptr::from_mut(&mut bitmap).cast()),
        );
        CloseClipboard()?;
        assert_eq!(read, size);
        assert_eq!((bitmap.bmWidth, bitmap.bmHeight), (2, 2));
    }
    Ok(())
}

#[test]
#[ignore = "requires a new noninteractive Windows window station"]
fn a_bitmap_keeps_row_and_channel_order_and_survives_a_bad_copy() -> Result<()> {
    if let Ok(desktop) = std::env::var("EXACT_PASTE_DESKTOP") {
        assert!(desktop.starts_with("ExactReflow"));
        assert!(isolated::private(&desktop.into())?);
        check_bitmap()?;
        return Ok(());
    }
    let mut bytes = vec![];
    let mut png = png::Encoder::new(&mut bytes, 2, 2);
    png.set_color(png::ColorType::Rgba);
    png.write_header()
        .unwrap()
        .write_image_data(&[255, 0, 0, 255, 0, 0, 0, 128, 0, 0, 255, 255, 255, 0, 0, 0])
        .unwrap();
    unsafe {
        let name = windows_core::HSTRING::from(format!("ExactClipboard{}", std::process::id()));
        let rights = WINSTA_CREATEDESKTOP
            | WINSTA_ACCESSCLIPBOARD
            | WINSTA_ACCESSGLOBALATOMS
            | WINSTA_READATTRIBUTES;
        let station = Owned::new(CreateWindowStationW(
            &name,
            CWF_CREATE_ONLY,
            rights as u32,
            None,
        )?);
        let prior = Restore(GetProcessWindowStation()?);
        assert_ne!(*station, prior.0);
        SetProcessWindowStation(*station)?;
        let private = isolated::enter()?;
        assert_eq!(GetProcessWindowStation()?, *station);
        let window = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            w!("Copy"),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )?;
        // The station itself stays invisible. Check the window’s own visibility bit.
        let visible = || GetWindowLongW(window, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        assert!(visible());
        let folder = tempfile::tempdir().unwrap();
        let mut art = Artwork::default();
        let data_dir = folder.path().join("dev.example.paste");
        fs::create_dir(&data_dir).unwrap();
        art.folder = Some(data_dir.clone());
        let asset = "assets/dots.png";
        art.pictures.insert(asset.into(), bytes.clone());
        let mut pictures = ClipboardService::new(art.into());
        #[cfg(all(feature = "clipboard-read-text", feature = "clipboard-rich"))]
        text_formats(window, &mut pictures)?;
        #[cfg(feature = "clipboard-rgba")]
        {
            let pixels = [255, 0, 0, 255, 0, 0, 0, 128, 0, 0, 255, 255, 255, 0, 0, 0];
            clipboard::copy_rgba(window, 2, 2, &pixels, || true).unwrap();
            check_bitmap()?;
            let before = GetClipboardSequenceNumber();
            let error = clipboard::copy_rgba(window, 2, 2, &pixels[..15], || true).unwrap_err();
            assert!(error.contains("RGBA length"), "{error}");
            assert!(clipboard::copy_rgba(window, u32::MAX, u32::MAX, &[], || true).is_err());
            let active = Cell::new(true);
            assert!(clipboard::copy_rgba(window, 2, 2, &pixels, || active.replace(false)).is_err());
            assert_eq!(GetClipboardSequenceNumber(), before);
            OpenClipboard(None)?;
            let block = HGLOBAL(GetClipboardData(RegisterClipboardFormatW(w!("PNG")))?.0);
            let raw = GlobalLock(block);
            assert!(!raw.is_null());
            let bytes = std::slice::from_raw_parts(raw.cast::<u8>(), GlobalSize(block));
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
                .read_info()
                .unwrap();
            let mut decoded = [0; 16];
            let info = reader.next_frame(&mut decoded).unwrap();
            assert_eq!((info.width, info.height), (2, 2));
            assert_eq!(decoded, pixels);
            let _ = GlobalUnlock(block);
            CloseClipboard()?;
            #[cfg(feature = "clipboard-read-image")]
            {
                let png = pictures.read(window, || true).unwrap();
                let path = png["path"].as_str().unwrap();
                pictures.copy(window, path, || true).unwrap();
                check_bitmap()?;
            }
        }
        let file = data_dir.join("dots.png");
        let data = "app:/data/dots.png";
        fs::write(&file, &bytes).unwrap();
        for source in [asset, "./assets/dots.png", data] {
            pictures.copy(window, source, || true).unwrap();
        }
        let sequence = GetClipboardSequenceNumber();
        #[cfg(feature = "clipboard-read-image")]
        {
            let read = pictures.read(window, || true).unwrap();
            assert_eq!(read["type"], "image/png");
            assert_eq!(read["width"], 2);
            assert_eq!(read["height"], 2);
            let path = read["path"].as_str().unwrap();
            assert!(exact_linux_api::pasted::names(path));
            assert_eq!(fs::read_dir(&data_dir).unwrap().count(), 1);
            assert_eq!(GetClipboardSequenceNumber(), sequence);
            assert!(pictures
                .read(window, || false)
                .unwrap_err()
                .contains("PermissionDenied"));
        }
        fs::write(&file, &bytes[..20]).unwrap();
        assert!(pictures.copy(window, data, || true).is_err());
        fs::File::create(file)
            .unwrap()
            .set_len((64 << 20) + 1)
            .unwrap();
        assert_eq!(
            pictures.copy(window, data, || true).unwrap_err(),
            "PAYLOAD_TOO_LARGE"
        );
        assert_eq!(
            pictures
                .copy(window, "assets/missing.png", || true)
                .unwrap_err(),
            "UNREADABLE_SOURCE"
        );
        let active = Cell::new(true);
        assert!(pictures
            .copy(window, asset, || active.replace(false))
            .is_err());
        let active = Cell::new(true);
        assert!(pictures
            .copy(window, asset, || {
                if !active.replace(false) {
                    clipboard::lost_focus(window);
                }
                true
            })
            .is_err());
        assert_eq!(GetClipboardSequenceNumber(), sequence);
        let _ = ShowWindow(window, SW_HIDE);
        assert!(!visible());
        let desktop = private.as_ref().to_string();
        let address = windows_core::HSTRING::from(format!("{name}\\{desktop}"));
        let exe = std::env::current_exe().unwrap();
        let (child, _) = process::start_with(
            &address,
            exe.to_str().unwrap(),
            &format!(
                "--ignored --exact {}",
                std::thread::current().name().unwrap()
            ),
            Some(&[("EXACT_PASTE_DESKTOP", &desktop)]),
        )?;
        assert_eq!(WaitForSingleObject(*child.0, 10000), WAIT_OBJECT_0);
        let mut code = 0;
        GetExitCodeProcess(*child.0, &mut code)?;
        assert_eq!(code, 0);
        let started = Cell::new(false);
        let newer = Cell::new(false);
        assert!(pictures
            .copy(window, asset, || {
                if started.replace(true) && !newer.replace(true) {
                    clipboard::write(window, ["newer"].into_iter()).unwrap();
                }
                true
            })
            .is_err());
        assert!(IsClipboardFormatAvailable(CF_UNICODETEXT.0.into()).is_ok());
        #[cfg(feature = "clipboard-read-image")]
        {
            let empty = pictures.read(window, || true).unwrap();
            assert_eq!(
                empty,
                serde_json::json!({"path":null, "type":null, "width":null, "height":null})
            );
            drop(pictures);
            let tmp = folder.path().join("tmp/dev.example.paste");
            assert_eq!(fs::read_dir(tmp).unwrap().count(), 0);
        }
        DestroyWindow(window)?;
    }
    Ok(())
}

#[cfg(all(feature = "clipboard-read-text", feature = "clipboard-rich"))]
unsafe fn text_formats(window: HWND, service: &mut ClipboardService) -> Result<()> {
    use exact_windows_editor::{tsf::Store, AfterReplacement, Document, Field};
    clipboard::write(window, std::iter::once(""))?;
    assert!(service.read_text(window, || true).unwrap()["text"].is_null());
    #[cfg(feature = "clipboard-kinds")]
    assert_eq!(clipboard::kinds::snapshot()["text"], true);
    for active in [false, true] {
        let focus = Cell::new(active);
        let error = service
            .read_text(window, || focus.replace(false))
            .unwrap_err();
        assert!(error.starts_with("PermissionDenied"), "{error}");
    }
    let before = GetClipboardSequenceNumber();
    for operation in ["writeHtml", "writeUrl"] {
        let error = service
            .rich(window, operation, &Default::default(), || false)
            .unwrap_err();
        assert!(error.contains("active window"), "{error}");
    }
    let invalid = [
        ("html".into(), "Tea".into()),
        ("text".into(), "T\0ea".into()),
    ]
    .into();
    assert_eq!(
        service
            .rich(window, "writeHtml", &invalid, || true)
            .unwrap_err(),
        "INVALID_TEXT"
    );
    assert_eq!(GetClipboardSequenceNumber(), before);
    let html = "<b>Thé 🍵</b>";
    let fields = [
        (
            "html".into(),
            format!("{html}<script>bad()</script>").into(),
        ),
        ("text".into(), "Tea".into()),
    ]
    .into();
    let live = Cell::new(true);
    let error = service
        .rich(window, "writeHtml", &fields, || live.replace(false))
        .unwrap_err();
    assert!(error.contains("active window"), "{error}");
    assert_eq!(GetClipboardSequenceNumber(), before);
    assert_eq!(
        service.rich(window, "writeHtml", &fields, || true).unwrap(),
        html
    );
    #[cfg(feature = "clipboard-kinds")]
    assert_eq!(
        clipboard::kinds::snapshot(),
        serde_json::json!({"text":true,"url":false,"html":true,"image":false})
    );
    OpenClipboard(Some(window))?;
    assert_eq!(
        service.read_text(window, || true).unwrap_err(),
        "UNAVAILABLE"
    );
    let block = HGLOBAL(GetClipboardData(RegisterClipboardFormatW(w!("HTML Format")))?.0);
    let data = std::ffi::CStr::from_ptr(GlobalLock(block).cast())
        .to_str()
        .unwrap();
    assert!(data.contains(html) && !data.contains("script"));
    let _ = GlobalUnlock(block);
    CloseClipboard()?;
    let pasted = service.read_text(window, || true).unwrap();
    assert_eq!(pasted["text"], "Tea");
    let mut doc = Document::new(
        Field {
            session: 1,
            generation: 1,
            node: 1,
        },
        1,
        "aXb",
    )
    .unwrap();
    doc.select(1..2).unwrap();
    let store = Store::new(window, doc);
    store.enable_history();
    assert!(store.replace_range(
        0,
        None,
        pasted["text"].as_str().unwrap(),
        AfterReplacement::End
    )?);
    assert_eq!(store.value()?, "aTeab");
    assert!(store.undo()?);
    assert_eq!(store.value()?, "aXb");
    assert!(!store.undo()?);
    let url = "https://example.org/tea";
    let fields = [("url".into(), url.into())].into();
    service.rich(window, "writeUrl", &fields, || true).unwrap();
    #[cfg(feature = "clipboard-kinds")]
    assert_eq!(
        clipboard::kinds::snapshot(),
        serde_json::json!({"text":true,"url":true,"html":false,"image":false})
    );
    OpenClipboard(Some(window))?;
    let block =
        HGLOBAL(GetClipboardData(RegisterClipboardFormatW(w!("UniformResourceLocatorW")))?.0);
    assert_eq!(
        windows_core::PCWSTR(GlobalLock(block).cast())
            .to_string()
            .unwrap(),
        url
    );
    let _ = GlobalUnlock(block);
    CloseClipboard()?;
    assert_eq!(service.read_text(window, || true).unwrap()["text"], url);
    let titled = [
        ("url".into(), url.into()),
        ("title".into(), "Thé & tea".into()),
    ]
    .into();
    service.rich(window, "writeUrl", &titled, || true).unwrap();
    assert_eq!(service.read_text(window, || true).unwrap()["text"], url);
    OpenClipboard(Some(window))?;
    let block = HGLOBAL(GetClipboardData(RegisterClipboardFormatW(w!("HTML Format")))?.0);
    let data = std::ffi::CStr::from_ptr(GlobalLock(block).cast())
        .to_str()
        .unwrap();
    assert!(
        data.contains(&format!(r#"<a href="{url}">Thé &amp; tea</a>"#)),
        "{data}"
    );
    let _ = GlobalUnlock(block);
    CloseClipboard()?;
    #[cfg(feature = "clipboard-kinds")]
    notifications(window)?;
    Ok(())
}

#[cfg(feature = "clipboard-kinds")]
#[path = "../src/clipboard_listener.rs"]
mod listener;

#[cfg(feature = "clipboard-kinds")]
unsafe fn notifications(window: HWND) -> Result<()> {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    };
    use std::time::Duration;
    let desktop = isolated::follow()?;
    let (events, rx) = mpsc::channel();
    let (ready, hook) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let closed = stop.clone();
    let (done, finished) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        desktop()?;
        let result = listener::listen(
            |wake| ready.send(wake).unwrap(),
            || closed.load(Ordering::Acquire),
            |message| events.send(message).is_ok(),
        );
        done.send(()).unwrap();
        result
    });
    let wait = Duration::from_secs(5);
    let wake = hook.recv_timeout(wait).unwrap();
    assert_eq!(rx.recv_timeout(wait).unwrap(), WM_NULL);
    clipboard::write(window, std::iter::once("Tea"))?;
    assert_eq!(rx.recv_timeout(wait).unwrap(), WM_CLIPBOARDUPDATE);
    listener::activated();
    assert_eq!(rx.recv_timeout(wait).unwrap(), WM_NULL);
    stop.store(true, Ordering::Release);
    wake();
    finished.recv_timeout(wait).unwrap();
    thread.join().unwrap()?;
    assert!(FindWindowExW(
        Some(HWND_MESSAGE),
        None,
        w!("STATIC"),
        w!("ExactClipboardKinds")
    )
    .is_err());
    Ok(())
}
