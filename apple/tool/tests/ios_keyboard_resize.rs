#![cfg(target_os = "macos")]

//! Automated iOS Simulator regression test for opt-in software keyboard viewport resize:
//! compiles production `apple/swift/App.swift`, `apple/swift/KeyboardHost.swift`, and
//! `apple/swift/FoldHost.swift` for `iphonesimulator` and verifies that `KeyboardHost`
//! observes UIKit keyboard notifications (`keyboardWillChangeFrameNotification`,
//! `keyboardWillShowNotification`, `keyboardWillHideNotification`), handles the first-open
//! `keyboardLayoutGuide` race via `laidOutMinY`, resizes `SessionView` for both
//! `viewport-fit="cover"` and safe-area layouts, handles offset windows and wrapped views,
//! restores full height on dismiss even when `keyboardLayoutGuide.layoutFrame` lags, reveals carets
//! beside floating keyboards, avoids redundant relayout on duplicate notifications (`P1`), keeps
//! `FoldHost.sampleKeyboardHeight` aligned with `ScreenController` (`P11`), releases without
//! retain cycles, and leaves apps without `KeyboardHost.swift` at zero `KeyboardHost` symbols (`P9`).

use exact_apple_tool::simulator::Simulator;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn sim_sdk() -> String {
    let out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .expect("xcrun --sdk iphonesimulator --show-sdk-path");
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn sim_target() -> String {
    let arch = std::env::consts::ARCH;
    let swift_arch = if arch == "aarch64" { "arm64" } else { "x86_64" };
    format!("{swift_arch}-apple-ios16.0-simulator")
}

const KEYBOARD_LINKS_SWIFT: &str = r#"
import UIKit

@MainActor func reorderCredit(_ owner: SessionView, _ id: UInt32) -> UIEdgeInsets {
  owner.scrollInsets.applied[id]?.credit ?? .zero
}
@MainActor @inline(__always) func prepareKeyboardHost(_ screen: ScreenController) {
  KeyboardHost.ensure(on: screen) { view in
    view.rested.append(FoldHost.sampleKeyboardHeight(of: view))
  }
}
@MainActor @inline(__always) func recordKeyboardLayout(_ screen: ScreenController, _ base: CGRect, _ minY: CGFloat?) {
  KeyboardHost.recordLayout(on: screen, base: base, minY: minY)
}
@MainActor @inline(__always) func observedKeyboardOverlap(_ host: UIView) -> CGRect? {
  KeyboardHost.overlapRect(in: host)
}
"#;

const KEYBOARD_RESIZE_HARNESS_SWIFT: &str = include_str!("navigation/KeyboardResize.swift");

#[test]
#[ignore = "runs production and seeded hosts on a dedicated iOS simulator"]
fn ios_keyboard_notifications_resize_viewport_and_update_fold_host() {
    let sdk = sim_sdk();
    let fold_sdk = exact_apple_tool::build::fold_sdk_source(&sdk).unwrap();
    let triple = sim_target();
    let swift_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../swift");
    let app_src = fs::read_to_string(swift_dir.join("App.swift"))
        .unwrap()
        .replacen(
            "@main\nfinal class AppDelegate",
            "final class AppDelegate",
            1,
        );
    let kb_src = fs::read_to_string(swift_dir.join("KeyboardHost.swift")).unwrap();
    let field_src = fs::read_to_string(swift_dir.join("FieldCommands.swift")).unwrap();
    let focus = fs::read_to_string(swift_dir.join("FieldFocus.swift")).unwrap();
    let autofocus = fs::read_to_string(swift_dir.join("FieldAutofocus.swift")).unwrap();
    let search = include_str!("../../swift/HeaderSearch.swift");
    let start = search
        .find("@MainActor\nfunc floatingSearchEditor(")
        .unwrap();
    let end = search.find("@MainActor\nfunc applySearchGate(").unwrap();
    let owners = &search[start..end];
    let (rotation, _) = include_str!("../../swift/Viewport.swift")
        .split_once("#if SCROLL && VIEWPORT")
        .unwrap();
    let (observer, _) = include_str!("../../swift/ApplierTake.swift")
        .split_once("extension SessionView {")
        .unwrap();
    let kb_src =
        format!("{rotation}\n{observer}\n{kb_src}\n{field_src}\n{focus}\n{autofocus}\n{owners}");
    let fold_src = fs::read_to_string(swift_dir.join("FoldHost.swift")).unwrap();

    let compile_full = |dir: &Path, kb: &str, name: &str| -> PathBuf {
        let app_path = dir.join("App.swift");
        let kb_path = dir.join("KeyboardHost.swift");
        let fold_path = dir.join("FoldHost.swift");
        let links_path = dir.join("Links.swift");
        let harness_path = dir.join("Harness.swift");
        let bin_path = dir.join(name);
        fs::write(&app_path, &app_src).unwrap();
        fs::write(&kb_path, kb).unwrap();
        fs::write(&fold_path, &fold_src).unwrap();
        fs::write(&links_path, KEYBOARD_LINKS_SWIFT).unwrap();
        fs::write(
            &harness_path,
            [
                KEYBOARD_RESIZE_HARNESS_SWIFT,
                include_str!("navigation/KeyboardCaret.swift"),
                include_str!("navigation/KeyboardMotion.swift"),
            ]
            .concat(),
        )
        .unwrap();
        let out = Command::new("xcrun")
            .args([
                "swiftc",
                "-parse-as-library",
                "-sdk",
                &sdk,
                "-target",
                &triple,
                "-swift-version",
                "5",
                "-D",
                "VIEWPORT",
                "-D",
                "FIELD",
                "-D",
                "SCROLL",
                "-D",
                "REFERENCE",
                app_path.to_str().unwrap(),
                kb_path.to_str().unwrap(),
                fold_path.to_str().unwrap(),
                fold_sdk.to_str().unwrap(),
                links_path.to_str().unwrap(),
                harness_path.to_str().unwrap(),
                "-o",
                bin_path.to_str().unwrap(),
            ])
            .output()
            .expect("compile ios keyboard resize harness");
        assert!(
            out.status.success(),
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        bin_path
    };

    let tmp = tempfile::tempdir().unwrap();

    // P9: App.swift without KeyboardHost.swift (minimal hello/reference configuration) must
    // compile cleanly and emit zero KeyboardHost symbols.
    let no_kb_harness = KEYBOARD_RESIZE_HARNESS_SWIFT.replace(
        "controller.fitViewport(session, cover: false)",
        "session.viewportCover = false",
    );
    let no_kb_app = tmp.path().join("AppNoKb.swift");
    let no_kb_fold = tmp.path().join("FoldNoKb.swift");
    let no_kb_harness_path = tmp.path().join("HarnessNoKb.swift");
    let no_kb_bin = tmp.path().join("ios_keyboard_no_kb");
    fs::write(&no_kb_app, &app_src).unwrap();
    fs::write(&no_kb_fold, &fold_src).unwrap();
    fs::write(&no_kb_harness_path, &no_kb_harness).unwrap();
    let no_kb_out = Command::new("xcrun")
        .args([
            "swiftc",
            "-parse-as-library",
            "-Osize",
            "-whole-module-optimization",
            "-sdk",
            &sdk,
            "-target",
            &triple,
            "-swift-version",
            "5",
            "-D",
            "REFERENCE",
            no_kb_app.to_str().unwrap(),
            no_kb_fold.to_str().unwrap(),
            fold_sdk.to_str().unwrap(),
            no_kb_harness_path.to_str().unwrap(),
            "-o",
            no_kb_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile non-KeyboardHost App.swift harness");
    assert!(
        no_kb_out.status.success(),
        "swiftc without KeyboardHost.swift failed:\n{}",
        String::from_utf8_lossy(&no_kb_out.stderr)
    );
    let nm_out = Command::new("xcrun")
        .args(["nm", no_kb_bin.to_str().unwrap()])
        .output()
        .expect("nm on non-KeyboardHost binary");
    assert!(nm_out.status.success());
    let nm_text = String::from_utf8_lossy(&nm_out.stdout);
    assert!(
        !nm_text.contains("KeyboardHost"),
        "P9: binary compiled without KeyboardHost.swift must contain zero KeyboardHost symbols"
    );

    let bin = compile_full(tmp.path(), &kb_src, "ios_keyboard_resize");

    let clipped = kb_src.replace(
        "scroll.scrollRectToVisible(target, animated: false)",
        "scroll.scrollRectToVisible(caret, animated: false)",
    );
    assert_ne!(clipped, kb_src);
    let clipped_bin = compile_full(tmp.path(), &clipped, "keyboard_clipped_editor");
    let covered = kb_src.replace(
        "scroll.scrollRectToVisible(target, animated: false)",
        "_ = target",
    );
    assert_ne!(covered, kb_src);
    let covered_bin = compile_full(tmp.path(), &covered, "keyboard_covered_caret");
    let unclipped = kb_src.replace(
        "let exposed = scroll.convert(opening, from: window)",
        "let exposed = visible",
    );
    assert_ne!(unclipped, kb_src);
    let unclipped_bin = compile_full(tmp.path(), &unclipped, "floating_unclipped");
    let carry = kb_src.replace("if !clip.contains(caret) { choice = nil }", "");
    assert_ne!(carry, kb_src);
    let carry_bin = compile_full(tmp.path(), &carry, "floating_carry");
    let outer = kb_src.replace(
        "if best.isFinite { choice = (scroll, target) }",
        "if best.isFinite, choice == nil { choice = (scroll, target) }",
    );
    assert_ne!(outer, kb_src);
    let outer_bin = compile_full(tmp.path(), &outer, "floating_outer");
    let mask = kb_src.replace(
        "guard port != nil || view.clipsToBounds else",
        "guard port != nil else",
    );
    assert_ne!(mask, kb_src);
    let mask_bin = compile_full(tmp.path(), &mask, "floating_mask");
    let stretched = kb_src.replace(
        "guard guide.width < root.bounds.width else { return }",
        "guard guide.width < root.bounds.width else { undockedFrame = nil; return }",
    );
    assert_ne!(stretched, kb_src);
    let stretched_bin = compile_full(tmp.path(), &stretched, "guide_stretched");
    let empty = kb_src.replace(
        "let guide = root.keyboardLayoutGuide.layoutFrame",
        "let guide = CGRect.zero",
    );
    assert_ne!(empty, kb_src);
    let empty_bin = compile_full(tmp.path(), &empty, "guide_empty");
    let follow = kb_src.replace(
        "followsUndockedKeyboard = true",
        "followsUndockedKeyboard = false",
    );
    assert_ne!(follow, kb_src);
    let follow_bin = compile_full(tmp.path(), &follow, "guide_follow");
    let repeat_guide = kb_src.replace(
        "guard frame != (undockedFrame ?? reported) else { return }",
        "",
    );
    assert_ne!(repeat_guide, kb_src);
    let repeat_guide_bin = compile_full(tmp.path(), &repeat_guide, "guide_repeat_guide");
    let stale = kb_src.replace("reported != .zero,", "reported.isEmpty, reported != .zero,");
    assert_ne!(stale, kb_src);
    let stale_bin = compile_full(tmp.path(), &stale, "guide_stale");
    let reset = kb_src.replace("moved && !rect.isEmpty", "!rect.isEmpty");
    assert_ne!(reset, kb_src);
    let reset_bin = compile_full(tmp.path(), &reset, "guide_reset");
    let late = kb_src.replace(" && undockedFrame != rect", "");
    assert_ne!(late, kb_src);
    let late_bin = compile_full(tmp.path(), &late, "guide_late");
    let dismissed = kb_src.replace("reported != .zero,", "");
    assert_ne!(dismissed, kb_src);
    let dismissed_bin = compile_full(tmp.path(), &dismissed, "guide_dismissed");
    let stationary = kb_src.replace("if moved, minY == nil", "if false, minY == nil");
    assert_ne!(stationary, kb_src);
    let stationary_bin = compile_full(tmp.path(), &stationary, "floating_over_caret");
    let vertical = kb_src.replace(
        "guard abs(step) < best",
        "guard !horizontal, abs(step) < best",
    );
    assert_ne!(vertical, kb_src);
    let vertical_bin = compile_full(tmp.path(), &vertical, "floating_vertical_only");
    let repeated = kb_src.replace("if moved, minY == nil", "if minY == nil");
    assert_ne!(repeated, kb_src);
    let repeated_bin = compile_full(tmp.path(), &repeated, "floating_repeated");
    let tap = kb_src.replace(".dropFirst().contains", ".contains");
    assert_ne!(tap, kb_src);
    let tap_bin = compile_full(tmp.path(), &tap, "tracking_selection");
    let drag = kb_src.replace(" || scroll.isDragging", "");
    assert_ne!(drag, kb_src);
    let drag_bin = compile_full(tmp.path(), &drag, "nested_drag");
    let coast = kb_src.replace(" || scroll.isDecelerating", "");
    assert_ne!(coast, kb_src);
    let coast_bin = compile_full(tmp.path(), &coast, "nested_deceleration");
    let unpaid = kb_src.replace(
        "let paid = credit(scroll, in: owner)",
        "let paid = UIEdgeInsets.zero",
    );
    assert_ne!(unpaid, kb_src);
    let unpaid_bin = compile_full(tmp.path(), &unpaid, "keyboard_unpaid");
    let parent = kb_src.replace(
        "let clear = visible.inset(by: credit(view, in: owner))",
        "let clear = visible",
    );
    assert_ne!(parent, kb_src);
    let parent_bin = compile_full(tmp.path(), &parent, "keyboard_parent_credit");
    let midpoint = kb_src.replace(
        "!visible.contains(caret)",
        "!visible.contains(CGPoint(x: caret.midX, y: caret.midY))",
    );
    assert_ne!(midpoint, kb_src);
    let midpoint_bin = compile_full(tmp.path(), &midpoint, "keyboard_midpoint_caret");
    let idle = kb_src.replace(
        "KeyboardHost.reveal(input, in: scroll, owner: owner)",
        "return",
    );
    assert_ne!(idle, kb_src);
    let idle_bin = compile_full(tmp.path(), &idle, "keyboard_idle_edit");
    let resized = kb_src.replace("guard endsAtKeyboard(scroll),", "guard false,");
    assert_ne!(resized, kb_src);
    let resized_bin = compile_full(tmp.path(), &resized, "keyboard_resized_port");
    let duplicate_layout = kb_src.replace("previous != clearance", "true");
    assert_ne!(duplicate_layout, kb_src);
    let duplicate_layout_bin =
        compile_full(tmp.path(), &duplicate_layout, "keyboard_duplicate_layout");

    // W1 negative control 1: keep show and hide, but drop frame changes.
    let frame_change = "UIResponder.keyboardWillChangeFrameNotification,";
    assert_eq!(kb_src.matches(frame_change).count(), 1);
    let no_observers_src = kb_src.replacen(frame_change, "", 1);
    let no_observers_bin = compile_full(tmp.path(), &no_observers_src, "ios_keyboard_no_observers");

    // W1 negative control 2: comparing against pre-notification openKeyboardMinY instead of
    // laidOutMinY MUST fail the first-open keyboardLayoutGuide race.
    let race_seed_src = kb_src.replacen(
        "    observedFrame = rect",
        "    let prev = controller?.viewIfLoaded.flatMap { openKeyboardMinY(in: $0) }\n    observedFrame = rect",
        1,
    ).replacen("minY != laidOutMinY", "minY != prev", 1);
    assert_ne!(
        race_seed_src, kb_src,
        "W1 laidOutMinY race anchor must exist in KeyboardHost.swift"
    );
    let race_seed_bin = compile_full(tmp.path(), &race_seed_src, "ios_keyboard_race_seed");

    // W1 negative control 3: clearing observedFrame to nil on hide falls back to stale
    // keyboardLayoutGuide and MUST fail.
    let stale_hide_src = kb_src.replacen(
        "      rect = .zero",
        "      observedFrame = nil\n      if let controller, controller.isViewLoaded {\n        controller.view.setNeedsLayout()\n        if controller.view.window != nil { controller.view.layoutIfNeeded() }\n      }\n      return",
        1,
    );
    assert_ne!(
        stale_hide_src, kb_src,
        "W1 keyboard hide anchor must exist in KeyboardHost.swift"
    );
    let stale_hide_bin = compile_full(tmp.path(), &stale_hide_src, "ios_keyboard_stale_hide");

    let partial = kb_src.replacen(
        "      local.minX <= safe.minX + 1, local.maxX >= safe.maxX - 1,",
        "",
        1,
    );
    assert_ne!(partial, kb_src);
    let partial_bin = compile_full(tmp.path(), &partial, "keyboard_partial_width");

    let missed_zero = kb_src.replacen(
        "minY == nil || selectEditor",
        "rect.isEmpty || selectEditor",
        1,
    );
    assert_ne!(missed_zero, kb_src);
    let missed_zero_bin = compile_full(tmp.path(), &missed_zero, "keyboard_missed_zero");

    let stale_end = kb_src.replacen("guard let end, end == observedFrame", "guard let end", 1);
    assert_ne!(stale_end, kb_src);
    let stale_end_bin = compile_full(tmp.path(), &stale_end, "keyboard_stale_end");

    let no_blur = kb_src.replace("endEditing(false)", "endEditing(true)");
    assert_ne!(no_blur, kb_src);
    let forced_bin = compile_full(tmp.path(), &no_blur, "keyboard_forced_blur");
    let refocus = kb_src.replacen("old?.generation != node.generation", "true", 1);
    assert_ne!(refocus, kb_src);
    let refocus_bin = compile_full(tmp.path(), &refocus, "keyboard_refocus");
    let subtree = kb_src.replacen(
        "return host.views[id] === input",
        "return input.isDescendant(of: view)",
        1,
    );
    assert_ne!(subtree, kb_src);
    let subtree_bin = compile_full(tmp.path(), &subtree, "keyboard_subtree");
    let retired = kb_src.replacen(
        "return host.views[id] === input",
        "return host.views[id] != nil",
        1,
    );
    assert_ne!(retired, kb_src);
    let retired_bin = compile_full(tmp.path(), &retired, "keyboard_retired");
    let local_focus = kb_src.replacen("field.window === window", "field.isDescendant(of: self)", 1);
    assert_ne!(local_focus, kb_src);
    let focus_bin = compile_full(tmp.path(), &local_focus, "keyboard_local_focus");
    let forwarded = kb_src.replacen(
        "let focused = view.isFirstResponder",
        "if view.isFirstResponder { return view }\n    let focused = false",
        1,
    );
    assert_ne!(forwarded, kb_src);
    let forwarded_bin = compile_full(tmp.path(), &forwarded, "keyboard_forwarded");
    let mismatched = kb_src.replacen("field.tag == Int(id), ", "", 1);
    assert_ne!(mismatched, kb_src);
    let tag_bin = compile_full(tmp.path(), &mismatched, "keyboard_tag");
    let inactive = kb_src.replacen(
        "if kind == 3, let window, window.isKeyWindow, !window.isHidden,",
        "if kind == 3, let window,",
        1,
    );
    assert_ne!(inactive, kb_src);
    let inactive_bin = compile_full(tmp.path(), &inactive, "keyboard_inactive");
    let ancestry = kb_src.replacen("if nativeSearchField(input) { return false }", "", 1);
    assert_ne!(ancestry, kb_src);
    let ancestry_bin = compile_full(tmp.path(), &ancestry, "keyboard_search_ancestry");
    let duplicate = kb_src.replacen("view === nav.navigationBar || ", "", 1);
    assert_ne!(duplicate, kb_src);
    let duplicate_bin = compile_full(tmp.path(), &duplicate, "keyboard_duplicate");
    let hidden = kb_src.replacen(" || view.accessibilityElementsHidden", "", 1);
    assert_ne!(hidden, kb_src);
    let hidden_bin = compile_full(tmp.path(), &hidden, "keyboard_hidden");
    let steal = kb_src.replace(
        "host.textInputPermitsEdit(field), KeyboardHost.firstResponder(in: window) == nil,",
        "host.textInputPermitsEdit(field),",
    );
    assert_ne!(steal, kb_src);
    let steal_bin = compile_full(tmp.path(), &steal, "keyboard_steal");
    let missed = kb_src.replace(
        "func preserveSidebarEdit(_ primary: UINavigationController) {",
        "func preserveSidebarEdit(_ primary: UINavigationController) { return",
    );
    assert_ne!(missed, kb_src);
    let missed_bin = compile_full(tmp.path(), &missed, "keyboard_missing_resume");
    let selection = kb_src.replace(
        "field.selectedTextRange = range",
        "field.selectedTextRange = nil",
    );
    assert_ne!(selection, kb_src);
    let selection_bin = compile_full(tmp.path(), &selection, "keyboard_selection");
    let motion = [
        ("motion_dropped_motion", "movement.animate(layout)", "layout()", "a queued viewport lost the keyboard duration"),
        ("motion_borrowed_motion", "guard movement.pending.contains(view) else { return layout() }", "", "a non-geometry revision borrowed the keyboard animation"),
        ("motion_replayed_motion", "movement.pending.remove(view)", "", "a later revision replayed the keyboard animation"),
        ("motion_reported_twice", "!movement.reported.contains(source)", "true", "a duplicate viewport restarted keyboard motion"),
        ("motion_missing_panel", "source.window === movement.window", "source === view", "a full-height sheet lost its keyboard animation"),
        ("motion_suppressed_navigation", "guard enabled else { return layout() }", "", "navigation or replacement left a keyboard animation pending"),
        ("motion_stale_session", "screen.sessions.contains(where: { $0 === view })", "true", "a detached session retained keyboard motion"),
        ("motion_stale_settled", "if let window = motion?.window, Self.belongs(note, to: window) { motion = nil }", "", "settled keyboard motion leaked into a later layout"),
        ("motion_disabled_layout", "UIView.setAnimationsEnabled(true)", "UIView.setAnimationsEnabled(false)", "a queued viewport lost the keyboard duration"),
        ("motion_stale_interactive", "motion = root.window.flatMap { Motion(notification, in: $0, controller: controller) }", "motion = root.window.flatMap { Motion(notification, in: $0, controller: controller) } ?? motion", "interactive keyboard movement inherited a previous duration"),
        ("blur_early", "if kind == 3, index + 1 == commands.count, let afterFrame {", "if kind == 0, let afterFrame {", "the final blur ran before frame release"),
        ("blur_reordered", "index + 1 == commands.count, let afterFrame", "let afterFrame", "a blur before another field command moved past it"),
        ("blur_replaced", "guard let self, self.session == owner else { return }", "guard let self else { return }", "an old frame dismissed another session's keyboard"),
        ("blur_holds_frame", "view.acknowledgement = nil\n  afterFrame?()", "afterFrame?()\n  view.acknowledgement = nil", "terminal blur still held the frame"),
        ("blur_wrong_frame", "guard let observer, view.acknowledgement === observer else { return false }", "guard observer != nil else { return false }", "a stale frame dismissed the keyboard"),
        ("blur_not_delivered", "  afterFrame?()", "  _ = afterFrame", "terminal blur must publish one keyboard layout"),
        ("motion_no_collect", "collect(motion)", "_ = motion", "the viewport and owner must publish together"),
        ("motion_double_publication", "motion.requested = true", "return false", "the viewport and owner must publish together"),
        ("motion_late_keyboard", "frame.finish(observer, keyboard: true)", "view.take()", "the keyboard must finish its waiting frame once"),
        ("motion_early_field", "guard !view.applyingFieldRevision else { continue }", "", "keyboard capture interrupted a field revision"),
        ("motion_ack_loop", "identity == ObjectIdentifier(observer), !busy", "identity == ObjectIdentifier(observer)", "the keyboard must finish its waiting frame once"),
        ("motion_ack_unrelated", "motion.pending.contains(view),", "true,", "an unchanged keyboard update finished an unrelated frame"),
    ]
    .map(|(name, original, replacement, failure)| {
        assert_eq!(kb_src.matches(original).count(), 1, "{name}");
        let changed = kb_src.replacen(original, replacement, 1);
        (compile_full(tmp.path(), &changed, name), failure)
    });
    let sim = Simulator::fresh_named("keyboard-resize").expect("owned simulator");
    let res = sim.run_probe(&bin).expect("run keyboard probe");
    let stdout = String::from_utf8_lossy(&res.stdout);
    let stderr = String::from_utf8_lossy(&res.stderr);
    assert!(
        res.status.success() && stdout.contains("IOS_KEYBOARD_RESIZE_PASSED"),
        "ios keyboard resize test failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );

    for (binary, failure) in [
        (
            &tap_bin,
            "a selection stayed behind the docked keyboard until typing",
        ),
        (
            &drag_bin,
            "the docked editor moved during its parent's drag",
        ),
        (
            &coast_bin,
            "a selection moved the page during inner deceleration",
        ),
        (&stretched_bin, "the editor forgot the floating guide"),
        (
            &empty_bin,
            "the empty notification hid a moving keyboard guide",
        ),
        (&follow_bin, "the keyboard guide stayed docked"),
        (&stale_bin, "a stale floating report overruled the guide"),
        (&reset_bin, "the return drag left the caret covered"),
        (&late_bin, "a late report replayed a completed drag"),
        (
            &repeat_guide_bin,
            "the same guide reclaimed a manual scroll",
        ),
        (
            &dismissed_bin,
            "a stale guide reclaimed the editor after dismissal",
        ),
        (
            &unclipped_bin,
            "the nearest opening put the caret under a parent inset",
        ),
        (
            &carry_bin,
            "the parent tried to fix a caret hidden inside a fixed clip",
        ),
        (
            &outer_bin,
            "the outer reader moved when the inner editor had room",
        ),
        (
            &mask_bin,
            "the nearest opening put the caret outside a clipping view",
        ),
        (
            &stationary_bin,
            "a floating keyboard covered the insertion point",
        ),
        (
            &vertical_bin,
            "the horizontal port failed to reveal its caret",
        ),
        (
            &repeated_bin,
            "duplicate floating frame reclaimed a manual scroll",
        ),
        (
            &resized_bin,
            "a shorter port must reveal the caret without a second inset",
        ),
        (
            &unpaid_bin,
            "credited padding left the caret under the keyboard",
        ),
        (
            &parent_bin,
            "a floating keyboard pushed the caret under a credited header",
        ),
        (
            &midpoint_bin,
            "a selection stayed behind the docked keyboard until typing",
        ),
        (
            &idle_bin,
            "typing below the keyboard left the last line covered",
        ),
        (&clipped_bin, "a short editor must fit above the keyboard"),
        (
            &covered_bin,
            "docked keyboard left the insertion point covered",
        ),
        (
            &duplicate_layout_bin,
            "unchanged keyboard reclaimed a manual scroll",
        ),
        (&selection_bin, "replacement field lost the selection"),
        (&steal_bin, "sidebar took focus from another editor"),
        (&missed_bin, "moving the sidebar ended an active edit"),
        (&missed_zero_bin, "undocking must clear settled height"),
        (&hidden_bin, "covered editor remained accessible"),
        (&duplicate_bin, "navigation bar published the editor twice"),
        (
            &ancestry_bin,
            "retired search cannot regain ownership by ancestry",
        ),
        (
            &forwarded_bin,
            "a forwarding container must yield its editor",
        ),
        (
            &tag_bin,
            "a different node tag cannot receive field commands",
        ),
        (
            &inactive_bin,
            "an inactive window cannot dismiss a presented editor",
        ),
        (&subtree_bin, "presented editor must own the settled height"),
        (
            &retired_bin,
            "a replaced editor cannot confirm a pending height",
        ),
        (
            &focus_bin,
            "presented editor must receive focus and local dismissal",
        ),
        (
            &refocus_bin,
            "retained and unmarked fields cannot recapture focus",
        ),
        (&forced_bin, "command-only order and local dismissal"),
        (&stale_end_bin, "stale completion must be ignored"),
        (
            &partial_bin,
            "partial-width keyboard must leave the viewport and fold sample unchanged",
        ),
        (
            &no_observers_bin,
            "first-open keyboardWillChangeFrameNotification must shrink",
        ),
        (
            &race_seed_bin,
            "first-open keyboardWillChangeFrameNotification must shrink",
        ),
        (&stale_hide_bin, "keyboardWillHideNotification must restore"),
    ]
    .into_iter()
    .chain(motion.iter().map(|(binary, failure)| (binary, *failure)))
    {
        let result = sim.run_probe(binary).expect("run keyboard mutation");
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && error.contains(failure),
            "{}: expected {failure}, got {}: {error}",
            binary.display(),
            result.status
        );
    }
}
