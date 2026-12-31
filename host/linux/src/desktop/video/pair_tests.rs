//! Windows with signed updates, live activities or server regions play a clip, hear that it ended
//! and move it.
use super::stream_tests::Server;
use crate::desktop::{
    activity,
    layers::tests::{alone, Hand},
    updates::tests::{app, bytes_from_source, handoff},
};
use exact_linux_api::Provider;
use gtk4::prelude::GtkWindowExt;

/// The state of an app that moves its clip back once it has ended, and counts the end and the move.
const ACTIONS: &str = "  state count = 0
  action increment:
    count = count + 1
    fastSeek(\"clip\", 1)
  action moved(at: number):
    if count == 1 && at < 2:
      count = 2
";

/// A window whose clip has ended and gone back shows `Count 2`.
fn plays(name: &str, run: impl FnOnce(String) -> Result<(), String>) {
    let server = Server::with(2, |_, _| None);
    let clip = format!(
        "video \"{}/a/numbers.mp4\" id=\"clip\" autoplay=true muted=true playbackRate=2 ended=increment timeupdate=moved width=256 height=100",
        server.address
    );
    let hand = async move {
        let hand = Hand::opened("Count 0").await;
        hand.shows("Count 2").await;
        assert!(server
            .asked
            .lock()
            .unwrap()
            .iter()
            .any(|path| path == "/a/numbers.mp4"));
        hand.0.close();
    };
    alone(&format!("video::pair_tests::{name}"), hand, |_| run(clip));
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_app_updated_at_its_next_launch_plays_a_video() {
    plays(
        "seeded_an_app_updated_at_its_next_launch_plays_a_video",
        |clip| {
            let source = format!(
                "component App:\n{ACTIONS}  view:\n    column:\n      text `Count ${{count}}`\n      {clip}\n"
            );
            let release = bytes_from_source("test.app", "Clip", false, &source);
            let (_files, install) = app(Provider::Plain, release);
            install.run()
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_app_updated_while_it_runs_plays_a_video() {
    plays(
        "seeded_an_app_updated_while_it_runs_plays_a_video",
        |clip| {
            let place = "      button \"Increment\"";
            let source = handoff::SOURCE.replacen(place, &format!("      {clip}\n{place}"), 1);
            let own = "  state count = 0\n  action increment:\n    count = count + 1\n";
            assert!(source.contains(own));
            let source = source.replacen(own, ACTIONS, 1);
            let release = handoff::package(&source, handoff::SLOTS).unwrap();
            let (_files, install) = app(Provider::Live, release);
            install.run()
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_app_with_live_activities_plays_a_video() {
    plays("seeded_an_app_with_live_activities_plays_a_video", |clip| {
        let from = concat!(env!("CARGO_MANIFEST_DIR"), "/trials/gtk/departure");
        let root = tempfile::tempdir().unwrap();
        for file in ["app.json", "activities.contract"] {
            std::fs::copy(format!("{from}/{file}"), root.path().join(file)).unwrap();
        }
        let owner = std::fs::read_to_string(format!("{from}/app.contract")).unwrap();
        let owner = owner
            .replacen("  view:\n", &format!("{ACTIONS}  view:\n"), 1)
            .replacen(
                "    column gap=12 padding=24:\n",
                &format!(
                    "    column gap=12 padding=24:\n      text `Count ${{count}}`\n      {clip}\n"
                ),
                1,
            );
        std::fs::write(root.path().join("app.contract"), owner).unwrap();
        activity::run(root.path())
    });
}

/// The provider of this window answers nothing, so its regions stay empty.
#[cfg(feature = "showcase")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_app_with_server_regions_plays_a_video() {
    use crate::desktop::{regions, LaunchUrl};
    plays("seeded_an_app_with_server_regions_plays_a_video", |clip| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/sdui-demo");
        let source = std::fs::read_to_string(format!("{root}/app.contract")).unwrap();
        let source = source
            .replacen("  view:\n", &format!("{ACTIONS}  view:\n"), 1)
            .replacen(
                "          header:\n",
                &format!(
                    "          text `Count ${{count}}`\n          {clip}\n          header:\n"
                ),
                1,
            );
        let plan = contract::compile(&source).unwrap();
        let app = exact_linux_api::describe(root.as_ref(), &plan, false).unwrap();
        let (_told, failure) = futures_channel::oneshot::channel();
        regions::present(app, plan, LaunchUrl::default(), (), failure)
    });
}
