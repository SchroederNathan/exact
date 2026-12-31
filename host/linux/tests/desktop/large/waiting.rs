//! Pictures that wait as files until their boxes are near the view.
use super::*;
use crate::desktop::backend::Backend;
use crate::desktop::worker::intersect::Moved;

const PHOTOS: usize = 20;

/// A page of photos of 60 pixels each in a window of 240, and what looks for those near its view.
struct Page {
    window: Window,
    moved: Moved,
    at: [f32; 2],
}

impl Page {
    fn open(files: Vec<Vec<u8>>) -> Self {
        let image = |i: usize| {
            format!("      image \"https://photos.example/{i}.jpg\" width=80 height=60 flex-shrink=0 load=loaded error=failed\n")
        };
        let photos = (0..PHOTOS).map(image).collect::<String>();
        Self::holding(&photos, files)
    }

    /// A page that shows `boxes`.
    fn holding(boxes: &str, files: Vec<Vec<u8>>) -> Self {
        let first = PAGE.find("      image \"SOURCE\"").unwrap();
        let rest = first + PAGE[first..].find('\n').unwrap() + 1;
        let page = format!("{}{boxes}{}", &PAGE[..first], &PAGE[rest..]);
        let mut page = Self {
            window: Window::page(&page, "", files, None),
            moved: Moved::default(),
            at: [0.; 2],
        };
        page.look(true);
        page
    }

    fn look(&mut self, staged: bool) {
        let window = &mut self.window;
        let surface = window.host.surface();
        let cache = &mut window.cache;
        self.moved
            .look(cache, &surface, &window.rows, self.at, staged);
    }

    fn scroll(&mut self, top: f32) {
        self.at = [0., top];
        assert_eq!(
            self.moved.hear(&Action::Page(self.at), (360, 240)),
            Some(true)
        );
        self.look(false);
    }

    /// Loads until nothing is on its way.
    fn settle(&mut self) {
        loop {
            let window = &mut self.window;
            let scene = window.host.snapshot();
            window.cache.load(&window.web, scene, &window.rows);
            if window.cache.pending == 0 {
                return;
            }
            window.arrive();
        }
    }

    /// The photos that have pixels, after a frame.
    fn drawn(&mut self) -> Vec<usize> {
        self.look(true);
        let window = &mut self.window;
        let scene = window.host.snapshot();
        let (photos, _) = window.cache.resolve(&window.web, scene, &window.rows, 16.);
        let shows = |&i: &usize| photos[&window.rows[i].node].asset.is_some();
        (0..window.rows.len()).filter(shows).collect()
    }
}

#[test]
fn seeded_a_photo_far_from_the_view_gets_its_pixels_when_it_comes_near() {
    let mut page = Page::open(vec![jpeg(400, 300); PHOTOS]);
    page.settle();
    assert!(page.window.web.0.borrow().is_empty());
    // Up to a window below the one that shows, which photo 8 touches.
    assert_eq!(page.drawn(), (0..=8).collect::<Vec<_>>());
    assert_eq!(page.window.told(), "400x300.".repeat(PHOTOS));
    // The files are here, so nothing asks the network again.
    page.scroll(600.);
    page.settle();
    assert_eq!(page.drawn(), (0..=18).collect::<Vec<_>>());
    assert_eq!(page.window.told(), "400x300.".repeat(PHOTOS));
}

#[test]
fn seeded_the_photos_in_view_come_first() {
    let mut page = Page::open(vec![jpeg(400, 300); PHOTOS]);
    page.settle();
    page.scroll(780.);
    let window = &mut page.window;
    let scene = window.host.snapshot();
    window.cache.load(&window.web, scene, &window.rows);
    let mut decoding = window.cache.growing.keys().collect::<Vec<_>>();
    decoding.sort();
    // Photos 12 to 17 show, and 9 to 11 are above them.
    let shown = (12..=17).map(|i| format!("https://photos.example/{i}.jpg"));
    assert!(
        shown.clone().all(|url| decoding.contains(&&url)),
        "{decoding:?}"
    );
}

/// Its start tells a size, and its pixels are damaged.
#[test]
fn seeded_a_far_photo_that_does_not_decode_is_asked_for_once_when_it_comes_near() {
    let mut files = vec![jpeg(400, 300); PHOTOS];
    let mut damaged = png(64, 64, 1);
    let middle = damaged.len() / 2;
    damaged[middle] ^= 0xff;
    files[15] = damaged;
    let mut page = Page::open(files);
    page.settle();
    page.drawn();
    let told = page.window.told();
    assert_eq!(told.matches("400x300.").count(), PHOTOS - 1);
    assert_eq!(told.matches("64x64.").count(), 1);
    page.scroll(600.);
    page.settle();
    let window = &mut page.window;
    for _ in 0..2 {
        page.moved.look(
            &mut window.cache,
            &window.host.surface(),
            &window.rows,
            page.at,
            true,
        );
        let scene = window.host.snapshot();
        let (photos, _) = window.cache.resolve(&window.web, scene, &window.rows, 16.);
        assert!(photos[&window.rows[15].node].failed);
        // The app has heard one outcome of this picture.
        assert_eq!(window.told(), told);
        assert_eq!(window.cache.pending, 0);
    }
}

/// The picture itself is missing, so what stands in for it shows for good.
#[test]
fn seeded_what_stands_in_for_a_far_photo_gets_its_pixels_too() {
    // The second is found again by a look at the closest pictures alone.
    for (above, top) in [(1000, 900.), (500, 300.)] {
        let boxes = format!(
            r#"      view height={above} flex-shrink=0
      image "https://photos.example/a.jpg" placeholder="https://photos.example/b.jpg" width=80 height=60 flex-shrink=0 load=loaded error=failed
"#
        );
        let mut page = Page::holding(&boxes, vec![vec![0], jpeg(40, 30)]);
        page.settle();
        assert_eq!(page.drawn(), [0; 0]);
        page.scroll(top);
        page.settle();
        assert_eq!(page.drawn(), [0]);
    }
}

#[test]
fn seeded_a_window_with_too_many_files_reads_far_photos_once_they_are_near() {
    let mut page = Page::open(vec![jpeg(400, 300); 2 * PHOTOS]);
    other(&mut page.window.cache, KEPT - 1, 4);
    page.settle();
    // A frame would drop the other file, which nothing shows.
    let decoded = |page: &Page| {
        let rows = page.window.rows.iter();
        rows.filter(|row| page.window.cache.shows(row)).count()
    };
    assert_eq!(decoded(&page), 9);
    assert_eq!(page.window.told(), "400x300.".repeat(9));
    page.scroll(600.);
    page.settle();
    assert_eq!(decoded(&page), 19);
    assert_eq!(page.window.told(), "400x300.".repeat(19));
    // Those on their way when the first did not fit were read in vain.
    let read = 2 * PHOTOS - page.window.web.0.borrow().len();
    assert!((20..=19 + LOADS).contains(&read), "{read}");
}

#[test]
fn seeded_far_photos_give_their_pixels_back_when_near_ones_need_the_room() {
    gives_back(jpeg(400, 300), false);
    gives_back(jpeg(80, 60), true);
}

/// One that has `all` its pixels does not keep its file, and is read again.
fn gives_back(photo: Vec<u8>, all: bool) {
    let mut page = Page::open(vec![photo; 2 * PHOTOS]);
    page.settle();
    page.drawn();
    let used = page.window.cache.held();
    // There is room for six more photos, and those from 9 to 18 come near.
    other(&mut page.window.cache, 0, HELD - used - 6 * (used / 9));
    page.scroll(600.);
    page.settle();
    let drawn = page.drawn();
    assert!((5..=18).all(|i| drawn.contains(&i)), "{drawn:?}");
    assert!(drawn.len() < 19 && page.window.cache.held() <= HELD);
    // Those that gave theirs back get them again.
    page.window.cache.current.remove(OTHER);
    page.scroll(0.);
    page.settle();
    assert!((0..=8).all(|i| page.drawn().contains(&i)));
    let told = page.window.told();
    assert_eq!(told.matches('.').count(), PHOTOS, "each has one outcome");
    let again = PHOTOS - page.window.web.0.borrow().len();
    assert!(
        if all {
            (4..=5).contains(&again)
        } else {
            again == 0
        },
        "{again}"
    );
}
