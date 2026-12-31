//! The revision of the host's fonts: it only rises, and a layout belongs to one.
use super::*;

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "an environment comes back")]
fn an_environment_revision_never_goes_back() {
    let mut driver = driver_all_with_inline(Rc::new(RefCell::new(DeterministicShaper::default())));
    for revision in [1, 1, 2, 1] {
        driver.set_env_revision(revision);
    }
}

const PAGE: Constraints = Constraints {
    width: 400 * 64,
    height: 600 * 64,
};

fn slot(slot: u32) -> SlotId {
    SlotId {
        slot,
        generation: 1,
    }
}

/// A row with a box around `text` and another text beside it. The turn that mounts it is open.
fn row_of_texts(shaper: &Rc<RefCell<DeterministicShaper>>, text: &str) -> Box<dyn LayoutDriver> {
    let mut driver = driver_all_with_inline(shaper.clone());
    let mut row = ComputedStyle::default();
    row.display = exact_core::style_ir::Display::Flex;
    driver.begin();
    let boxes = [
        (1, None, LayoutKind::Container, ""),
        (2, Some(1), LayoutKind::Container, ""),
        (3, Some(2), LayoutKind::Text, text),
        (4, Some(1), LayoutKind::Text, "cc"),
    ];
    for (id, parent, kind, text) in boxes {
        let space = parent.is_none().then_some(PAGE);
        assert!(driver
            .mount(slot(id), parent.map(slot), kind, &row, text, space)
            .unwrap());
    }
    driver
}

/// Lays out, and moves the boxes that a host shows as it is told.
fn show(driver: &mut dyn LayoutDriver, shown: &mut [Rect; 4]) {
    driver
        .flush_sync(&TextSource::default(), &mut |delta| {
            shown[delta.id.slot as usize - 1] = delta.rect;
            Ok(())
        })
        .unwrap();
}

/// A turn that raises the revision and is refused takes the boxes back, but not the revision, as
/// the fonts of the host stay. The next edit gives the boxes of a page that is new with them, also
/// the one of a text that it does not touch.
#[test]
fn a_refused_turn_keeps_the_environment_of_the_host() {
    let shaper = Rc::new(RefCell::new(DeterministicShaper::default()));
    // As wide as the text before in the earlier fonts, in the later ones, and in neither.
    for text in ["bb aa", "aaaaaaaaaa", "a"] {
        for settled in [false, true] {
            shaper.borrow_mut().em = 16.;
            let mut kept = row_of_texts(&shaper, "aa bb");
            let mut shown = [Rect::default(); 4];
            show(&mut *kept, &mut shown);
            while !kept.commit() {}
            if settled {
                kept.settle();
            }

            shaper.borrow_mut().em = 32.;
            kept.expect_env_revision(1);
            kept.begin();
            kept.set_env_revision(1);
            show(&mut *kept, &mut shown.clone());
            while kept.rollback().is_none() {}

            kept.begin();
            assert!(kept.set_text(slot(3), text).unwrap());
            show(&mut *kept, &mut shown);
            while !kept.commit() {}
            let mut fresh = row_of_texts(&shaper, text);
            fresh.set_env_revision(1);
            let mut expected = [Rect::default(); 4];
            show(&mut *fresh, &mut expected);
            assert_eq!(shown, expected, "{text} {settled}");
        }
    }
}

/// The fonts change after the first layout, before the host has acknowledged it. That layout is not
/// made again with the new fonts: the host would not hear of what is different.
#[test]
fn a_first_layout_does_not_settle_in_another_environment() {
    let shaper = Rc::new(RefCell::new(DeterministicShaper { em: 22. }));
    // Two texts under each other in a column 40 wide, the first on two lines.
    let mounted = || {
        let mut driver = driver_all_with_inline(shaper.clone());
        let mut column = ComputedStyle::default();
        column.display = exact_core::style_ir::Display::Flex;
        column.flex_direction = exact_core::style_ir::FlexDirection::Column;
        column.wrap = 1;
        let page = Constraints {
            width: 40 * 64,
            height: 600 * 64,
        };
        driver.begin();
        let container = LayoutKind::Container;
        assert!(driver
            .mount(slot(1), None, container, &column, "", Some(page))
            .unwrap());
        for (id, text) in [(2, "a b"), (3, "c")] {
            let style = ComputedStyle::default();
            assert!(driver
                .mount(
                    slot(id),
                    Some(slot(1)),
                    LayoutKind::Text,
                    &style,
                    text,
                    None
                )
                .unwrap());
        }
        driver
    };
    let mut driver = mounted();
    let mut shown = [Rect::default(); 4];
    show(&mut *driver, &mut shown);
    while !driver.commit() {}
    assert_eq!(shown[2].y / 64, 44);

    shaper.borrow_mut().em = 27.5;
    driver.expect_env_revision(1);
    driver.begin();
    driver.set_env_revision(1);
    show(&mut *driver, &mut shown);
    while !driver.commit() {}
    // AppKit rounds the descent from 5.5 to 6 on each line.
    let height = if cfg!(exact_host_appkit) { 56 } else { 55 };
    assert_eq!(shown[2].y / 64, height);
    let mut fresh = mounted();
    fresh.set_env_revision(1);
    let mut expected = [Rect::default(); 4];
    show(&mut *fresh, &mut expected);
    assert_eq!(shown, expected);

    // The later layout settles, and an edit then stays in its box.
    driver.settle();
    driver.begin();
    assert!(driver.set_text(slot(2), "b a").unwrap());
    let stats = driver
        .flush_sync(&TextSource::default(), &mut |_| Ok(()))
        .unwrap();
    assert_eq!(stats.full_roots, 0);
}
