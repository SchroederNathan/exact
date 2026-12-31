use super::*;

/// The person's own setting counts, and the default of the desktop does not.
#[cfg(feature = "origin")]
#[test]
fn a_window_follows_the_clock_format_of_the_desktop() {
    use language::tests::{at_a_desk, clock_window, shows};
    let name = "direct::desk::tests::a_window_follows_the_clock_format_of_the_desktop";
    at_a_desk(name, || {
        let interface = settings("org.gnome.desktop.interface", "clock-format").unwrap();
        let choose = |clock| interface.set_string("clock-format", clock).unwrap();
        clock_window(
            |input| watch(input).recv().unwrap().1,
            |input, pages| {
                shows(input, pages, ("3:00 PM", "en-US"));
                choose("24h");
                shows(input, pages, ("15:00", "en-US-u-hc-h23"));
                choose("12h");
                shows(input, pages, ("3:00 PM", "en-US"));
            },
        );
        choose("24h");
        clock_window(
            |input| watch(input).recv().unwrap().1,
            |input, pages| {
                let first = shows(input, pages, ("15:00", "en-US-u-hc-h23"));
                assert!(origin::tests::target(&first, "Opened at 15:00").is_some());
                interface.reset("clock-format");
                shows(input, pages, ("3:00 PM", "en-US"));
            },
        );
    });
}
