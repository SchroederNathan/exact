use super::{check_guide, duo_presentations, json, ContentScroll, Frame, Result};
use serde_json::Value;

fn label<'a>(state: &'a Value, id: &str) -> &'a Value {
    state["labels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["testId"] == id)
        .unwrap_or_else(|| panic!("{} missing {id}", state["url"]))
}

fn frame(value: &Value) -> Frame {
    serde_json::from_value(value.clone()).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.5
}

fn first_row([x, y, w, _]: Frame, [left, top, width, height]: Frame) -> bool {
    height > 0. && close(left, x + 16.) && close(top, y + 16.) && close(width, w - 32.)
}

#[test]
fn navigation_row_rejects_a_second_title_and_a_covered_side() {
    let guide = [0., 82., 382., 562.];
    assert!(first_row(guide, [16., 98., 350., 41.]));
    assert!(!first_row(guide, [16., 156., 350., 41.]));
    assert!(!first_row(guide, [16., 98., 434., 41.]));
}

pub(super) fn titles_follow_the_controller() -> Result<()> {
    let steps = [
        json!({"open": "/safe-areas/nav-inline","wait-for-clock":"settle","check-search":"yes"}),
        json!({"open": "/safe-areas/nav-large", "wait-for-clock": "settle"}),
        json!({"scroll": "400", "wait-for-clock": "settle"}),
        json!({"open": "/safe-areas/nav-large/inline", "wait-for-clock": "settle"}),
        json!({"back": "yes", "wait-for-clock":"settle"}),
        json!({"wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Titles", "/safe-areas/nav-search", &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    let guide = |i: usize| frame(&states[i]["stack"]["contentFrame"]);
    for (i, prefix) in [
        (0, "nav-search"),
        (1, "nav-inline"),
        (2, "nav-large"),
        (3, "nav-large"),
        (4, "nav-large-pushed"),
        (6, "nav-large"),
    ] {
        let state = &states[i];
        let stack = &state["stack"];
        let bar = frame(&stack["bar"]);
        let port: ContentScroll = serde_json::from_value(state["contentScroll"].clone())?;
        let [_, top, _, height] = guide(i);
        assert_eq!(stack["barHidden"], false);
        assert!(close(bar[1] + bar[3], top), "step {i}: {bar:?} vs {top}");
        assert_eq!(port.mode, 0);
        assert!(port.automatic);
        assert!(close(port.frame[1] + port.adjusted[0], top));
        assert!(close(
            port.frame[1] + port.frame[3] - port.adjusted[1],
            top + height
        ));
        if !matches!(i, 3 | 6) {
            assert!(port.follows_guide(frame(&stack["frame"]), guide(i), 0.));
            let row = label(state, &format!("{prefix}-intro"));
            assert!(
                first_row(guide(i), frame(&row["frame"])),
                "step {i}: {row} vs {:?}",
                guide(i)
            );
        }
        for suffix in [
            "root-top",
            "root-right",
            "root-bottom",
            "root-left",
            "first-top",
            "first-observes",
        ] {
            let id = format!("{prefix}-{suffix}-verdict");
            assert_eq!(label(state, &id)["text"], "holds", "step {i} {id}");
        }
    }
    assert!(guide(2)[1] > guide(3)[1]);
    let row = |i: usize| &label(&states[i], "nav-large-row-5")["frame"];
    let offset = |i: usize| states[i]["contentScroll"]["offset"].as_f64().unwrap();
    assert!(offset(3) > 0. && frame(row(3))[3] > 0.);
    assert!(close(
        frame(row(2))[1] + offset(2),
        frame(row(3))[1] + offset(3)
    ));
    // Back can reattach the scroll view one sample before its inset report.
    // The readout must hold its place through both samples.
    for i in [5, 6] {
        check_guide(i, row(3), row(i));
        assert!(close(offset(3), offset(i)));
    }
    let [_, y, w, h] = frame(&states[0]["searchField"]);
    assert!(w > 0. && h > 0. && y + h <= guide(0)[1] + 0.5);
    Ok(())
}

pub(super) fn toolbar_follows_the_controller() -> Result<()> {
    let steps = [
        json!({"scroll":"end", "wait-for-clock":"settle", "check-toolbar":"yes"}),
        json!({"back":"yes", "wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Toolbar", "/safe-areas/nav-toolbar", &steps)?;
    assert_eq!(states.len(), 3);
    let mut edge = 0.;
    for (i, state) in states[..2].iter().enumerate() {
        assert_eq!(state["toolbarHidden"], false);
        assert_eq!(state["tools"], json!(["", "Press"]));
        let port: ContentScroll = serde_json::from_value(state["contentScroll"].clone())?;
        let stack = &state["stack"];
        let guide = frame(&stack["contentFrame"]);
        assert!(port.automatic && port.mode == 0);
        if i == 0 {
            assert!(port.follows_guide(frame(&stack["frame"]), guide, 0.));
            edge = guide[1] + guide[3];
        } else {
            assert!(port.offset > 0. && close(edge, guide[1] + guide[3]));
        }
        assert!(close(
            port.frame[1] + port.frame[3] - port.adjusted[1],
            edge
        ));
        assert_eq!(
            label(state, "nav-toolbar-root-bottom-verdict")["text"],
            "holds"
        );
    }
    let last = label(&states[1], "nav-toolbar-last-observes-verdict");
    assert_eq!(last["text"], "holds");
    let [_, y, _, h] = frame(&last["frame"]);
    assert!(y > 0. && close(y + h + 16., edge));
    assert_eq!(states[2]["toolbarHidden"], true);
    Ok(())
}

pub(super) fn vertical_bar_follows_the_controller() -> Result<()> {
    let steps = [
        json!({"press":"Disable the vertical bar","check-vertical":"yes","wait-for-clock":"settle"}),
        json!({"press-bar":"Compression","wait-for-clock":"settle"}),
        json!({"press-bar":"Compression","wait-for-clock":"settle"}),
        json!({"press":"Allow the vertical bar","wait-for-clock":"settle"}),
        json!({"press-bar":"Compression","wait-for-clock":"settle"}),
        json!({"press":"Disable the vertical bar","wait-for-clock":"settle"}),
        json!({"back":"yes","wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Vertical", "/safe-areas/vertical-bar", &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    for (i, index) in [0, 0, 1, 2, 2, 0, 0].into_iter().enumerate() {
        let s = &states[i];
        let disabled = matches!(i, 1..=3 | 6);
        assert_eq!(
            label(s, "vertical-bar-behavior")["text"],
            if disabled { "disabled" } else { "automatic" }
        );
        assert_eq!(
            label(s, "vertical-bar-compression")["text"],
            ["automatic", "prefers-bar-items", "prefers-tab-bar"][index]
        );
        let guide = frame(&s["stack"]["contentFrame"]);
        assert!(first_row(
            guide,
            frame(&label(s, "vertical-bar-intro")["frame"])
        ));
        for edge in ["top", "right", "bottom", "left"] {
            assert_eq!(
                label(s, &format!("vertical-bar-root-{edge}-verdict"))["text"],
                "holds"
            );
        }
        assert_eq!(label(s, "vertical-bar-side-verdict")["text"], "holds");
        if s["verticalDisabled"].is_null() {
            assert_eq!(label(s, "vertical-bar-edge")["text"], "unavailable");
        } else {
            assert_eq!(s["verticalDisabled"], disabled);
            let native = states[0]["nativeCompression"][index].as_u64().unwrap();
            assert_eq!(s["compression"], native);
            let expected = if disabled {
                json!(0)
            } else {
                states[0]["verticalEdge"].clone()
            };
            assert_eq!(s["verticalEdge"], expected);
            assert_eq!(
                label(s, "vertical-bar-edge")["text"],
                ["unspecified", "leading", "trailing"][expected.as_u64().unwrap() as usize]
            );
            if !disabled {
                check_guide(
                    i,
                    &states[0]["stack"]["contentFrame"],
                    &s["stack"]["contentFrame"],
                );
            }
        }
    }
    assert_eq!(states[7]["url"], "/combos");
    assert_eq!(states[7]["verticalDisabled"], states[0]["verticalDisabled"]);
    assert_eq!(states[7]["verticalEdge"], states[0]["verticalEdge"]);
    Ok(())
}

fn clears_sides([x, _, w, _]: Frame, [left, right]: [f64; 2], guide: Frame) -> bool {
    close(x + left, guide[0]) && close(x + w - right, guide[0] + guide[2])
}

#[test]
fn side_strip_counts_each_edge_once() {
    let page = [0., 0., 466., 678.];
    let guide = [84., 82., 382., 562.];
    assert!(clears_sides(page, [84., 0.], guide));
    assert!(!clears_sides(page, [0., 84.], guide));
    assert!(!clears_sides(page, [0., 0.], guide));
    assert!(!clears_sides(guide, [84., 0.], guide));
}

pub(super) fn strips_follow_the_controller() -> Result<()> {
    let steps = [
        json!({"scroll":"end","wait-for-clock":"settle","check-strip":"yes"}),
        json!({"open":"/safe-areas/carousel","wait-for-clock":"settle"}),
        json!({"rail":"end","wait-for-clock":"settle"}),
        json!({"rail":"start","wait-for-clock":"settle"}),
    ];
    let states = duo_presentations("Strips", "/safe-areas/strip", &steps)?;
    assert_eq!(states.len(), steps.len() + 1);
    for (i, state) in states.iter().enumerate() {
        let strip = i < 2;
        let name = if strip { "strip" } else { "carousel" };
        let stack = &state["stack"];
        let page = frame(&stack["frame"]);
        let guide = frame(&stack["contentFrame"]);
        let port = &state[if strip {
            "strip-scroll"
        } else {
            "carousel-rail"
        }];
        let bounds = frame(&port["frame"]);
        assert_eq!(port["automatic"], true);
        assert!(
            close(bounds[0], page[0]) && close(bounds[2], page[2]),
            "step {i}: {port} vs {page:?}"
        );
        if strip {
            let scroll: ContentScroll = serde_json::from_value(state["contentScroll"].clone())?;
            check_guide(i, &state["stack"]["contentFrame"], &port["accessible"]);
            if i == 0 {
                assert!(scroll.follows_guide(page, guide, 0.));
                assert!(first_row(
                    guide,
                    frame(&label(state, "strip-intro")["frame"])
                ));
                assert!(clears_sides(
                    frame(&state["strip-row"]),
                    [-16., -16.],
                    guide
                ));
            } else {
                assert!(scroll.offset > 0.);
            }
        } else {
            assert!(
                clears_sides(
                    bounds,
                    serde_json::from_value(port["sides"].clone())?,
                    guide
                ),
                "step {i}: {port} vs {guide:?}"
            );
            assert!(bounds[1] >= guide[1] && close(bounds[1] + bounds[3], guide[1] + guide[3]));
            let end = i == 3;
            assert_eq!(port["x"].as_f64().unwrap() > 0., end);
            assert_eq!(
                state[if end {
                    "carousel-name-11"
                } else {
                    "carousel-name-0"
                }],
                true
            );
            // UIKit can leave the default frame unset until accessibility is active.
            // An extended rail always supplies an explicit visible frame.
            let accessible = frame(&port["accessible"]);
            if !close(page[2], guide[2]) || accessible != [0.; 4] {
                check_guide(
                    i,
                    &json!([guide[0], bounds[1], guide[2], bounds[3]]),
                    &port["accessible"],
                );
            }
            let [x, _, w, h] = frame(
                &state[if end {
                    "carousel-card-11"
                } else {
                    "carousel-card-0"
                }],
            );
            assert!(w > 0. && h > 0.);
            assert!(
                if end {
                    close(x + w, guide[0] + guide[2])
                } else {
                    close(x, guide[0])
                },
                "step {i}: {x} {w} vs {guide:?}"
            );
        }
        let extra = if strip { "row-observes" } else { "rail" };
        for edge in [
            "root-top",
            "root-left",
            "root-right",
            "root-bottom",
            &format!("{extra}-left"),
            &format!("{extra}-right"),
        ] {
            let id = format!("{name}-{edge}-verdict");
            assert_eq!(label(state, &id)["text"], "holds", "step {i}: {id}");
        }
    }
    Ok(())
}

pub(super) fn check_regions(s: &Value, name: &str, i: usize, prefix: &str, source: &str) {
    let expected: Vec<String> = serde_json::from_value(s[source].clone()).unwrap();
    let labels = s["labels"].as_array().unwrap();
    let count = if expected == ["Unavailable"] {
        "Unavailable".to_owned()
    } else {
        expected.len().to_string()
    };
    assert!(
        labels
            .iter()
            .any(|label| label["testId"] == format!("{prefix}-regions")
                && label["text"] == format!("Reserved regions {count}")),
        "{name} {i} {source}"
    );
    let mut actual: Vec<_> = labels
        .iter()
        .filter(|l| {
            l["testId"]
                .as_str()
                .is_some_and(|id| id.starts_with(&format!("{prefix}-region-")))
        })
        .map(|l| {
            let words: Vec<_> = l["text"].as_str().unwrap().split_whitespace().collect();
            format!("{} {}", words[0], words[2])
        })
        .collect();
    actual.sort();
    if expected == ["Unavailable"] {
        assert!(actual.is_empty());
    } else {
        assert_eq!(actual, expected, "{name} {i} {source}");
    }
}

pub(super) fn regions_follow_the_controller() -> Result<()> {
    let steps =
        [json!({"open":"/safe-areas/segments","check-regions":"yes","wait-for-clock":"settle"})];
    let states = duo_presentations("Regions", "/safe-areas/camera", &steps)?;
    assert_eq!(states.len(), 2);
    for (i, name) in ["camera", "segments"].into_iter().enumerate() {
        let state = &states[i];
        check_regions(state, name, i, name, "pageRegions");
        for edge in ["top", "left", "bottom", "right"] {
            let key = format!("{name}-root-{edge}-verdict");
            assert_eq!(label(state, &key)["text"], "holds", "{key}");
        }
    }
    let regions = states[0]["pageRegions"].as_array().unwrap();
    let expected = if regions == &[json!("Unavailable")] {
        "unavailable"
    } else if regions
        .iter()
        .any(|r| r.as_str().unwrap().starts_with("occlusion "))
    {
        "listed"
    } else {
        "not listed"
    };
    assert_eq!(
        label(&states[0], "camera-occlusion-value")["text"],
        expected
    );
    if !states[1]["pageRegions"]
        .as_array()
        .unwrap()
        .contains(&json!("division active"))
    {
        for name in ["first-end", "second-start"] {
            assert_eq!(
                label(&states[1], &format!("segments-{name}-value"))["text"],
                "7"
            );
        }
    }
    for name in ["first-end", "second-start"] {
        assert_eq!(
            label(&states[1], &format!("segments-{name}-verdict"))["text"],
            "holds"
        );
    }
    Ok(())
}
