use super::*;

#[test]
fn keys_preserve_clusters_and_selection_edges() {
    let (left, right, back, delete) = (0xff51, 0xff53, 0xff08, 0xffff);
    for cluster in ["e\u{301}", "👩🏽‍💻", "🇯🇵", "क्‍ष"] {
        let text = format!("a{cluster}z");
        let end = 1 + cluster.len();
        let inside = 1 + cluster.chars().next().unwrap().len_utf8();
        let key = |a, c, k, shift| key_range(&text, a, c, k, shift, false);
        assert_eq!(key(1, 1, right, false), (end, end));
        assert_eq!(key(end, end, left, true), (end, 1));
        assert_eq!(key(end, end, back, false), (1, end));
        assert_eq!(key(1, 1, delete, false), (1, end));
        for k in [back, delete] {
            assert_eq!(key(inside, inside, k, false), (1, end));
            assert_eq!(key(1, inside, k, false), (1, inside));
        }
        assert_eq!(key(0, end, left, false), (0, 0));
        assert_eq!(key(end, 0, right, false), (end, end));
        assert_eq!(key(end, 1, left, true), (end, 0));
    }
    assert_eq!(key_range("", 0, 0, back, false, false), (0, 0));
    assert_eq!(key_range("z", 1, 1, delete, false, false), (1, 1));
}

const FIELD: Target = Target {
    visit: 1,
    node: 2,
    generation: 3,
};
const REPLACEMENT: Target = Target {
    generation: 4,
    ..FIELD
};

#[test]
fn seeded_keyboard_return_checks_field_and_value() {
    let current = |target, value, serial| resumable(FIELD, "abc", 7, target, value, serial);
    assert!(current(FIELD, "abc", 7));
    assert!(current(FIELD, "ab", 6));
    assert!(!current(FIELD, "", 7));
    assert!(!current(REPLACEMENT, "abc", 6));
}

#[test]
fn seeded_paging_keeps_the_destination_visible_without_wrapping() {
    let page = |k, top, i| page_rows(k, top, 600, 48, 1000, i).unwrap();
    assert_eq!(page(HOME, 47400, Some(999)), (0, 0));
    assert_eq!(page(END, 0, None), (47400, 999));
    assert_eq!(page(PAGE_DOWN, 0, None), (528, 11));
    assert_eq!(page(PAGE_DOWN, 0, Some(6)), (528, 17));
    assert_eq!(page(PAGE_UP, 528, Some(17)), (0, 6));
    assert_eq!(page(PAGE_UP, 0, Some(0)), (0, 0));
    assert_eq!(page(PAGE_DOWN, 47400, Some(999)), (47400, 999));
    assert_eq!(page(PAGE_DOWN, 569, Some(6)), (1097, 23));
    assert_eq!(page_rows(END, 0, 600, 48, 0, None), None);
    assert_eq!(page_rows(END, 0, 600, 48, 3, None), Some((0, 2)));
    assert_eq!(page_rows(PAGE_DOWN, 0, 36, 48, 3, None), Some((48, 1)));
    assert_eq!(page_rows(END, 0, 36, 48, 3, None), Some((108, 2)));
    assert_eq!(page_rows(PAGE_DOWN, 8, 36, 48, 3, Some(0)), Some((48, 1)));
    for h in [1, 36, 48, 65, 96, 181, 600] {
        for top in [0, 13, 48, 71, 102, 242] {
            for row in 0..13 {
                for key in [HOME, END, PAGE_UP, PAGE_DOWN] {
                    let (y, i) = page_rows(key, top, h, 48, 13, Some(row)).unwrap();
                    let screen = i as i32 * 48 - y;
                    assert!(i < 13 && (0..=624 - h).contains(&y));
                    // A taller row fills the viewport. End exposes its bottom.
                    let spare = h - 48;
                    assert!((spare.min(0)..=spare.max(0)).contains(&screen));
                }
            }
        }
    }
}

#[test]
fn seeded_word_keys_skip_punctuation_and_preserve_selections() {
    let s = "abc  def.ghi jkl";
    let (left, right, back, delete) = (0xff51, 0xff53, 0xff08, 0xffff);
    let word = |a, c, k, shift| key_range(s, a, c, k, shift, true);
    for (from, to) in [(15, 13), (13, 9), (9, 5), (5, 0), (0, 0)] {
        assert_eq!(word(from, from, left, false), (to, to));
        assert_eq!(word(from, from, back, false), (to, from));
    }
    for (from, to) in [(0, 3), (3, 8), (8, 12), (12, 16), (16, 16)] {
        assert_eq!(word(from, from, right, false), (to, to));
        assert_eq!(word(from, from, delete, false), (from, to));
    }
    assert_eq!(word(16, 13, left, true), (16, 9));
    assert_eq!(word(16, 9, right, true), (16, 12));
    assert_eq!(word(16, 13, left, false), (13, 13));
    assert_eq!(word(13, 16, right, false), (16, 16));
    assert_eq!(word(16, 13, delete, false), (16, 13));
    assert_eq!(word(3, 8, back, false), (3, 8));
}

#[test]
fn seeded_word_keys_follow_native_boundaries_in_utf8() {
    let s = "🚀 ok e\u{301}cole";
    let end = s.len();
    let start = "🚀 ok ".len();
    assert_eq!(key_range(s, end, end, 0xff08, false, true), (start, end));
    assert_eq!(
        key_range(s, start, start, 0xff51, true, true),
        (start, "🚀 ".len())
    );
    assert_eq!(key_range(s, 0, 0, 0xffff, false, true), (0, "🚀 ok".len()));
    assert_eq!(
        key_range(s, start + 1, start + 1, 0xffff, false, true),
        (start, start + 3)
    );
    let text = "שלום עולם";
    let split = "שלום".len();
    assert_eq!(key_range(text, 0, 0, 0xff51, false, true), (split, split));
    assert_eq!(key_range(text, 0, 0, 0xffff, false, true), (0, split));
    assert_eq!(
        key_range(text, text.len(), text.len(), 0xff08, false, true),
        (split + 1, text.len())
    );
}

#[test]
fn seeded_shift_click_extends_only_the_current_field() {
    let hit = Some(Hit::Control(FIELD));
    assert!(!extend_field(hit, FIELD, false, false));
    assert!(!extend_field(hit, FIELD, true, true));
    assert!(!extend_field(hit, REPLACEMENT, false, true));
    assert!(!extend_field(None, FIELD, false, true));
    assert!(extend_field(hit, FIELD, false, true));
}
