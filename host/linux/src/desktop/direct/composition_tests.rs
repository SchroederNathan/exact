use super::*;

#[test]
fn seeded_delayed_commit_cannot_cross_editors_at_wrap() {
    assert!(!in_session(7, 9, 5));
    assert!(in_session(7, 9, 7));
    assert!(!in_session(u32::MAX, 1, u32::MAX - 1));
    assert!(in_session(u32::MAX, 1, 0));
    assert!(!in_session(u32::MAX, 1, 2));
}

#[test]
fn seeded_composition_preserves_character_boundaries_and_selection() {
    let mut text = String::from("a界xéz");
    let mut cursor = 5;
    let mut anchor = 4;
    assert!(!replace(
        &mut text,
        &mut cursor,
        &mut anchor,
        (1, 2),
        Some("東")
    ));
    assert!(!replace(
        &mut text,
        &mut cursor,
        &mut anchor,
        (3, 1),
        Some("東")
    ));
    assert_eq!((&*text, cursor, anchor), ("a界xéz", 5, 4));
    assert!(replace(
        &mut text,
        &mut cursor,
        &mut anchor,
        (3, 2),
        Some("東")
    ));
    assert_eq!((&*text, cursor, anchor), ("a東z", 4, 4));
    anchor = 1;
    assert!(replace(&mut text, &mut cursor, &mut anchor, (1, 1), None));
    assert_eq!((&*text, cursor, anchor), ("東", 3, 0));
    assert!(!replace(&mut text, &mut cursor, &mut anchor, (0, 0), None));
    assert_eq!((&*text, cursor, anchor), ("東", 3, 0));
}

#[test]
fn seeded_surrounding_window_contains_the_selection_in_utf8() {
    let value = "字".repeat(3000);
    for (a, b) in [(0, 0), (30, 3), (4500, 4545), (8997, 9000), (9000, 9000)] {
        let (text, cursor, anchor) = surrounding(&value, a, b);
        assert!((3900..=4000).contains(&text.len()));
        assert_eq!(cursor - anchor, a as i32 - b as i32);
        assert!(text.is_char_boundary(cursor as usize));
        assert!(text.is_char_boundary(anchor as usize));
    }
    assert_eq!(surrounding(&value, 0, 9000), ("", 0, 0));
    assert_eq!(surrounding("a\0b", 1, 1), ("", 0, 0));
}

#[test]
fn seeded_input_stays_in_the_published_window_and_first_line() {
    let mut text = "a".repeat(8000);
    let mut cursor = 4000;
    let mut anchor = cursor;
    assert!(!replace(
        &mut text,
        &mut cursor,
        &mut anchor,
        (2001, 0),
        Some("x")
    ));
    assert_eq!(text.len(), 8000);
    anchor = 0;
    cursor = text.len();
    assert!(replace(
        &mut text,
        &mut cursor,
        &mut anchor,
        (0, 0),
        Some("é\r\nx")
    ));
    assert_eq!((&*text, cursor, anchor), ("é", 2, 2));
}
