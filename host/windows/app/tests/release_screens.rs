//! Exercise the installed provider without reading a display.
#![allow(dead_code)]

mod api {
    #[cfg(windows)]
    pub use windows_sys;
    pub struct Context;
    impl Context {
        pub fn data_dir(&self) -> Result<&std::path::Path, String> {
            unreachable!()
        }
    }
    pub struct CaptureScreensArgs;
    pub struct ReleaseScreensArgs;
    pub struct Snapshot {
        pub left: f64,
        pub top: f64,
        pub width: f64,
        pub height: f64,
        pub pointer_x: f64,
        pub pointer_y: f64,
        pub displays: Vec<Still>,
    }
    pub struct Still {
        pub image: String,
        pub left: f64,
        pub top: f64,
        pub width: f64,
        pub height: f64,
        pub scale: f64,
        pub primary: bool,
    }
    pub trait Operations {
        fn capture_screens(
            &mut self,
            _: &Context,
            _: CaptureScreensArgs,
        ) -> Result<Snapshot, String>;
        fn release_screens(&mut self, _: &Context, _: ReleaseScreensArgs) -> Result<bool, String>;
    }
}

#[cfg(all(windows, feature = "modules"))]
mod provider {
    include!("../../../../modules/schema/src/local/install/screen-capture/lib.rs");

    pub fn with_stills(folder: &Path) -> Provider {
        let mut provider = Provider::default();
        for name in ["left.png", "right.png"] {
            provider
                .files
                .push(save_still(&folder.join(name), b"still").unwrap());
        }
        provider
    }
}

#[cfg(all(windows, feature = "modules"))]
#[test]
fn seeded_release_closes_both_stills_once() {
    use api::*;
    let folder = tempfile::tempdir().unwrap();
    let mut provider = provider::with_stills(folder.path());
    let files = || folder.path().read_dir().unwrap().count();
    assert_eq!(files(), 2);
    let mut release = || {
        provider
            .release_screens(&Context, ReleaseScreensArgs)
            .unwrap()
    };
    let first = release();
    assert_eq!(files(), 0);
    assert!(first);
    assert!(!release());
}

mod authored {
    include!("../../../../cli/src/ops/windows/display_fixture.rs");

    #[test]
    fn capture_reads_only_the_picture_of_this_case() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("modules/screen-capture");
        let mut provider = Provider::default();
        let take = |p: &mut Provider| p.take(dir.path(), &folder);
        assert!(take(&mut provider).err().unwrap().contains("answer call"));
        let mut bytes = Vec::new();
        png::Encoder::new(&mut bytes, 2, 1)
            .write_header()
            .unwrap()
            .write_image_data(&[17, 94])
            .unwrap();
        fs::write(dir.path().join("display.png"), &bytes).unwrap();
        let snapshot = take(&mut provider).unwrap();
        assert_eq!((snapshot.width, snapshot.height), (2., 1.));
        let display = &snapshot.displays[0];
        assert!(display.primary);
        let file = dir
            .path()
            .join(display.image.strip_prefix("app:/data/").unwrap());
        assert_eq!(fs::read(&file).unwrap(), bytes);
        let reader = fs::File::open(&file).unwrap();
        #[cfg(windows)]
        assert!(fs::OpenOptions::new().write(true).open(&file).is_err());
        #[cfg(not(windows))]
        fs::remove_file(&file).unwrap();
        assert!(provider.release().unwrap());
        assert!(!provider.release().unwrap());
        drop(reader);
        assert!(!file.exists());
        take(&mut provider).unwrap();
        fs::remove_file(dir.path().join("display.png")).unwrap();
        assert!(take(&mut provider).is_err());
        assert!(!folder.join("2-0.png").exists());
    }
}
