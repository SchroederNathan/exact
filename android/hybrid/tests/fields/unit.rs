use super::*;

#[test]
fn packed_traits_round_trip_and_preserve_transparent_colour() {
    let packed = pack_traits(3, 7, 5, 38, true, true, true, true, true);
    let decoded = unpack_traits(packed, 0x0000_0000);
    assert_eq!(
        decoded,
        DecodedFieldHints {
            capitalization: 3,
            keyboard: 7,
            returnkey: 5,
            content: 38,
            correction_off: true,
            spelling_off: true,
            secure: true,
            placeholder_coloured: true,
            content_sizing: true,
            placeholder_color: 0,
        }
    );
    let fixed = pack_traits(0, 0, 0, 0, false, false, false, false, false);
    let growing = pack_traits(0, 0, 0, 0, false, false, false, false, true);
    assert_eq!((fixed, growing), (0, 1 << 19));
    assert!(!unpack_traits(fixed, 0).content_sizing);
}

#[test]
fn utf16_decoder_preserves_nul_and_astral_emoji_and_rejects_lone_surrogates() {
    let original = "hi\0🚀end";
    let units: Vec<u16> = original.encode_utf16().collect();
    assert_eq!(decode_utf16_strict(&units).as_deref(), Some(original));
    assert_eq!(decode_utf16_strict(&[0xD800]), None);
    assert_eq!(decode_utf16_strict(&[0xDC00]), None);
}

#[test]
fn e9_reconcile_blocks_delayed_echo_supersedes_held_and_releases_on_composition_end() {
    // (a) Delayed echo of "a" while user already typed "ab" must NOT revert live text.
    let mut s = FieldReconcileState::default();
    assert!(s.on_user_type("a"));
    assert!(s.on_user_type("ab"));
    assert!(!s.on_engine_text("a"));
    assert_eq!(s.live_text, "ab");
    assert!(!s.on_post_complete(true));
    assert_eq!(s.live_text, "ab");
    assert!(!s.on_engine_text("ab"));
    // Final post completes with engine now caught up at "ab".
    assert!(s.on_post_complete(false));
    assert_eq!(s.live_text, "ab");
    // Now an authoritative clear "" arrives while focused and idle -> applies immediately.
    assert!(s.on_engine_text(""));
    assert_eq!(s.live_text, "");

    // (b) Initial "" -> held "a" during composition -> authoritative "" cancels stale "a".
    let mut c = FieldReconcileState::default();
    c.composing = true;
    assert!(!c.on_engine_text("a"));
    assert_eq!(c.pending_engine_text.as_deref(), Some("a"));
    assert!(!c.on_engine_text(""));
    assert_eq!(c.pending_engine_text, None);
    assert!(!c.on_composition_ended());
    assert_eq!(c.live_text, "");

    // (c) Span-only finishComposingText() releases a held authoritative clear "".
    let mut d = FieldReconcileState {
        live_text: "hello".into(),
        last_dispatched_text: "hello".into(),
        last_applied_engine_text: "hello".into(),
        composing: true,
        ..Default::default()
    };
    assert!(!d.on_engine_text(""));
    assert_eq!(d.live_text, "hello");
    assert!(d.on_composition_ended());
    assert_eq!(d.live_text, "");
}

#[cfg(exact_native)]
#[test]
fn scene_json_field_trait_discriminants_match_android_mapping() {
    assert_eq!(exact_scene::field_capitalization("none").unwrap(), 0);
    assert_eq!(exact_scene::field_capitalization("sentences").unwrap(), 1);
    assert_eq!(exact_scene::field_capitalization("words").unwrap(), 2);
    assert_eq!(exact_scene::field_capitalization("characters").unwrap(), 3);

    assert_eq!(exact_scene::field_keyboard("text").unwrap(), 0);
    assert_eq!(exact_scene::field_keyboard("none").unwrap(), 1);
    assert_eq!(exact_scene::field_keyboard("numeric").unwrap(), 2);
    assert_eq!(exact_scene::field_keyboard("decimal").unwrap(), 3);
    assert_eq!(exact_scene::field_keyboard("tel").unwrap(), 4);
    assert_eq!(exact_scene::field_keyboard("email").unwrap(), 5);
    assert_eq!(exact_scene::field_keyboard("url").unwrap(), 6);
    assert_eq!(exact_scene::field_keyboard("search").unwrap(), 7);

    assert_eq!(exact_scene::field_returnkey("enter").unwrap(), 0);
    assert_eq!(exact_scene::field_returnkey("done").unwrap(), 1);
    assert_eq!(exact_scene::field_returnkey("go").unwrap(), 2);
    assert_eq!(exact_scene::field_returnkey("next").unwrap(), 3);
    assert_eq!(exact_scene::field_returnkey("search").unwrap(), 4);
    assert_eq!(exact_scene::field_returnkey("send").unwrap(), 5);

    assert_eq!(exact_scene::field_content("name").unwrap(), 1);
    assert_eq!(exact_scene::field_content("username").unwrap(), 10);
    assert_eq!(exact_scene::field_content("current-password").unwrap(), 11);
    assert_eq!(exact_scene::field_content("new-password").unwrap(), 12);
    assert_eq!(exact_scene::field_content("one-time-code").unwrap(), 13);
    assert_eq!(exact_scene::field_content("street-address").unwrap(), 14);
    assert_eq!(exact_scene::field_content("postal-code").unwrap(), 21);
    assert_eq!(exact_scene::field_content("tel").unwrap(), 36);
    assert_eq!(exact_scene::field_content("email").unwrap(), 37);
    assert_eq!(exact_scene::field_content("url").unwrap(), 38);
    assert_eq!(exact_scene::flag::FIELDSUBMIT, 1 << 16);
    assert_eq!(exact_scene::flag::FIELDPOLICY, 1 << 5);
    assert_eq!(exact_scene::flag::FIELDREADONLY, 1 << 9);
    assert_eq!(exact_scene::flag::FIELDINPUT, 1 << 10);
    assert_eq!(exact_scene::flag::FIELDCHANGE, 1 << 11);
}
