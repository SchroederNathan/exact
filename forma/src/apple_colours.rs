//! Apple class colours admitted in a plan literal (LLP 1009 D3).
const COMMON: &[&str] = &[
    "blackColor",
    "blueColor",
    "brownColor",
    "clearColor",
    "cyanColor",
    "darkGrayColor",
    "grayColor",
    "greenColor",
    "labelColor",
    "lightGrayColor",
    "linkColor",
    "magentaColor",
    "orangeColor",
    "placeholderTextColor",
    "purpleColor",
    "quaternaryLabelColor",
    "quaternarySystemFillColor",
    "redColor",
    "secondaryLabelColor",
    "secondarySystemFillColor",
    "separatorColor",
    "systemBlueColor",
    "systemBrownColor",
    "systemCyanColor",
    "systemFillColor",
    "systemGrayColor",
    "systemGreenColor",
    "systemIndigoColor",
    "systemMintColor",
    "systemOrangeColor",
    "systemPinkColor",
    "systemPurpleColor",
    "systemRedColor",
    "systemTealColor",
    "systemYellowColor",
    "tertiaryLabelColor",
    "tertiarySystemFillColor",
    "underPageBackgroundColor",
    "whiteColor",
    "yellowColor",
];

const IOS: &[&str] = &[
    "darkTextColor",
    "groupTableViewBackgroundColor",
    "lightTextColor",
    "opaqueSeparatorColor",
    "scrollViewTexturedBackgroundColor",
    "secondarySystemBackgroundColor",
    "secondarySystemGroupedBackgroundColor",
    "systemBackgroundColor",
    "systemGray2Color",
    "systemGray3Color",
    "systemGray4Color",
    "systemGray5Color",
    "systemGray6Color",
    "systemGroupedBackgroundColor",
    "tertiarySystemBackgroundColor",
    "tertiarySystemGroupedBackgroundColor",
    "tintColor",
    "viewFlipsideBackgroundColor",
];

const MACOS: &[&str] = &[
    "alternateSelectedControlColor",
    "alternateSelectedControlTextColor",
    "controlAccentColor",
    "controlBackgroundColor",
    "controlColor",
    "controlDarkShadowColor",
    "controlHighlightColor",
    "controlLightHighlightColor",
    "controlShadowColor",
    "controlTextColor",
    "disabledControlTextColor",
    "findHighlightColor",
    "gridColor",
    "headerColor",
    "headerTextColor",
    "highlightColor",
    "keyboardFocusIndicatorColor",
    "knobColor",
    "quinaryLabelColor",
    "quinarySystemFillColor",
    "scrollBarColor",
    "scrubberTexturedBackgroundColor",
    "secondarySelectedControlColor",
    "selectedContentBackgroundColor",
    "selectedControlColor",
    "selectedControlTextColor",
    "selectedKnobColor",
    "selectedMenuItemColor",
    "selectedMenuItemTextColor",
    "selectedTextBackgroundColor",
    "selectedTextColor",
    "shadowColor",
    "textBackgroundColor",
    "textColor",
    "textInsertionPointColor",
    "unemphasizedSelectedContentBackgroundColor",
    "unemphasizedSelectedTextBackgroundColor",
    "unemphasizedSelectedTextColor",
    "windowBackgroundColor",
    "windowFrameColor",
    "windowFrameTextColor",
];

/// The only class methods an Apple colour lookup may call.
pub fn apple_class_colours(mac: bool) -> impl Iterator<Item = &'static str> {
    COMMON.iter().chain(if mac { MACOS } else { IOS }).copied()
}

/// Check a syntactically valid platform name. Asset catalogues belong to the app.
pub(crate) fn refusal(host: &str, name: &str) -> Option<String> {
    let (class, extra, other, other_host) = match host {
        "ios" => ("UIColor", IOS, MACOS, "macos"),
        "macos" => ("NSColor", MACOS, IOS, "ios"),
        _ => return None,
    };
    if name.starts_with("named:") || COMMON.contains(&name) || extra.contains(&name) {
        return None;
    }
    if other.contains(&name) {
        return Some(format!(
            "Unknown {class} colour `{name}`. Did you mean `{other_host} {name}`?"
        ));
    }
    if name.len() > 128 {
        return Some(format!(
            "Unknown {class} colour. Use a class colour such as `systemTealColor`."
        ));
    }
    let closest = COMMON
        .iter()
        .chain(extra)
        .min_by_key(|candidate| distance(name, candidate))?;
    Some(format!(
        "Unknown {class} colour `{name}`. Did you mean `{closest}`?"
    ))
}

/// Class names are ASCII. Keep one row of edit costs per candidate.
fn distance(name: &str, candidate: &str) -> usize {
    let mut costs: Vec<_> = (0..=candidate.len()).collect();
    for (i, a) in name.bytes().enumerate() {
        let mut previous = i;
        costs[0] = i + 1;
        for (j, b) in candidate.bytes().enumerate() {
            let next = (previous + usize::from(a != b)).min(1 + costs[j].min(costs[j + 1]));
            previous = costs[j + 1];
            costs[j + 1] = next;
        }
    }
    costs[candidate.len()]
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn class_colours_match_the_apple_sdks() {
    use std::collections::BTreeSet;
    for (sdk, framework, headers, class, extra) in [
        (
            "iphoneos",
            "UIKit",
            &["UIColor", "UIInterface"][..],
            "UIColor",
            IOS,
        ),
        ("macosx", "AppKit", &["NSColor"][..], "NSColor", MACOS),
    ] {
        let output = std::process::Command::new("xcrun")
            .args(["--sdk", sdk, "--show-sdk-path"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let root = String::from_utf8(output.stdout).unwrap();
        let mut declared = BTreeSet::new();
        for header in headers {
            let file = format!(
                "{}/System/Library/Frameworks/{framework}.framework/Headers/{header}.h",
                root.trim()
            );
            let text = std::fs::read_to_string(file).unwrap();
            for line in text
                .lines()
                .filter(|line| line.starts_with("@property") && line.contains("(class,"))
            {
                if let Some((_, tail)) = line.split_once(&format!("{class} *")) {
                    let name = tail
                        .split(|c: char| !c.is_ascii_alphanumeric())
                        .next()
                        .unwrap();
                    if name.ends_with("Color") {
                        declared.insert(name.to_owned());
                    }
                }
            }
        }
        assert_eq!(
            declared,
            COMMON.iter().chain(extra).map(|s| s.to_string()).collect(),
            "{class}"
        );
    }
}
