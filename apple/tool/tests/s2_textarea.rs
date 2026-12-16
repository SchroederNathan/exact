#![cfg(target_os = "macos")]

//! Run the UIKit field and textarea sources on the pinned simulator (LLP 1245.000 S2).
//! Only temporary copies of those sources carry the failing mutations.

use exact_apple_tool::{
    run_swift_in, sdk_tool,
    simulator::{simctl_output, Simulator},
    strings,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

fn mutate(source: &str, anchor: &str, replacement: &str) -> String {
    assert_eq!(
        source.matches(anchor).count(),
        1,
        "ambiguous or missing {anchor}"
    );
    source.replace(anchor, replacement)
}

const TEXTAREA_HARNESS_SWIFT: &str = r#"
import Foundation
import UIKit

enum SceneTable: UInt32 { case fieldhints = 1, textcolour = 2, fieldinsets = 3, textstyle = 4 }
enum SceneKernelDirection: UInt32 { case ltr, rtl }
enum SceneKernelHyphens: UInt32 { case none, manual, auto }
enum SceneKernelWhiteSpace: UInt32 { case normal, prewrap, nowrap, preline, pre }
enum SceneKernelTextOverflow: UInt32 { case clip, ellipsis }
enum SceneKernelFontStyle: UInt32 { case normal, italic }
enum SceneKernelFontVariantNumeric: UInt32 { case normal, tabularnums }
enum SceneKind: UInt32 { case button, field, select }
struct ExactSceneTextStyle {
  var direction: UInt32
  var line_height_set: UInt32 = 0
  var line_height: Float = 0
  var spacing: Float = 0
  var weight: UInt32 = 0
  var slant: UInt32 = 0
  var numeric: UInt32 = 0
  var alignment: UInt32 = 0
  var clamp: UInt32 = 0
  var overflow: UInt32 = 0
  var hyphens: UInt32 = 0
  var whitespace: UInt32 = 0
  var decoration: UInt32 = 0
}
func textAlignment(_ raw: UInt32) -> NSTextAlignment {
  let values: [NSTextAlignment] = [.left, .center, .right, .justified, .natural]
  return values[Int(raw)]
}
func textDecoration(_ raw: UInt32) -> [NSAttributedString.Key: Any] { [:] }
func drawsItsOwnText(_ view: UIView) -> Bool { view is UITextField }
enum SceneNativeEvent: UInt32 { case focus = 4, blur = 5 }
enum SceneFlag {
  static let pressable: UInt32 = 1 << 0
  static let editable: UInt32 = 1 << 1
  static let focusable: UInt32 = 1 << 2
  static let scrolls: UInt32 = 1 << 3
  static let disabled: UInt32 = 1 << 4
  static let fieldPolicy: UInt32 = 1 << 5
  static let fieldLiteral: UInt32 = 1 << 6
  static let fieldComputed: UInt32 = 1 << 7
  static let fieldEditable: UInt32 = 1 << 8
  static let fieldReadonly: UInt32 = 1 << 9
  static let fieldInput: UInt32 = 1 << 10
  static let fieldChange: UInt32 = 1 << 11
  static let fieldFocus: UInt32 = 1 << 12
  static let fieldBlur: UInt32 = 1 << 13
  static let fieldKey: UInt32 = 1 << 14
  static let nativeHover: UInt32 = 1 << 15
  static let fieldSubmit: UInt32 = 1 << 16
  static let authoredInert: UInt32 = 1 << 17
  static let layoutRtl: UInt32 = 1 << 18
  static let fieldMultiline: UInt32 = 1 << 19
}
struct ExactSceneHeader { var revision: UInt64 = 17; var generation: UInt32 = 1 }
struct ExactSceneTarget { var revision: UInt64; var node: UInt32; var generation: UInt32 }
struct ExactSceneNode { var node: UInt32; var generation: UInt32; var flags: UInt32; var kind = SceneKind.field.rawValue }
struct ExactSceneTextColour { var light: UInt32; var dark: UInt32 }
struct ExactSceneFieldInsets { let top, right, bottom, left: Float }
struct ExactSceneFieldHints {
  var content_sizing: UInt32 = 0
  var capitalization: UInt32 = 1
  var keyboard: UInt32 = 0
  var returnkey: UInt32 = 0
  var content: UInt32 = 0
  var correction_off: UInt32 = 0
  var spelling_off: UInt32 = 0
  var secure: UInt32 = 0
  var coloured: UInt32 = 0
  var light: UInt32 = 0
  var dark: UInt32 = 0
}
final class ShownAuthority {
  let raw = OpaquePointer(bitPattern: 0x100)!
}
struct ShownTarget {
  var target: ExactSceneTarget
  let authority = ShownAuthority()
}
struct NativeTarget {
  let target: ExactSceneTarget
}
struct FieldCapture {
  var isSecure: Bool { false }
  static func editing(_ field: UITextField, allowed: Bool, marked: Bool) -> Self { Self() }
  func extending(_ field: UITextField) -> Self { self }
}
struct FieldComposition {
  var candidate: String?
  var atAssignment: String?
  var settlementText: String? { atAssignment ?? candidate }
}
func fieldComposition(_ text: String, _ capture: FieldCapture) -> FieldComposition {
  FieldComposition(candidate: text)
}
// The session double consumes each pending edit in runPosted, before settlement.
func exact_session_field_edit_queued(_: UnsafeMutableRawPointer, _: UInt32, _: UInt32) -> Bool {
  false
}

@MainActor
func postFieldText(
  _ session: UnsafeMutableRawPointer, _ target: UnsafePointer<ExactSceneTarget>,
  _ identity: OpaquePointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ capture: FieldCapture, _ queued: UnsafeMutablePointer<Bool>
) -> Bool {
  let text = bytes.map { String(decoding: UnsafeBufferPointer(start: $0, count: count), as: UTF8.self) } ?? ""
  let host = Unmanaged<SessionView>.fromOpaque(session).takeUnretainedValue()
  precondition(host.pending == nil)
  host.pending = (target.pointee, text)
  queued.pointee = true
  return true
}

func searchFieldOwner(_ field: UITextField) -> SessionView? { nil }
final class Snapshot {
  let raw = UnsafeMutableRawPointer.allocate(byteCount: 1, alignment: 1)
  deinit { raw.deallocate() }
  var header = ExactSceneHeader()
  var nodes: [UInt32: ExactSceneNode] = [:]
  var texts: [UInt32: String] = [:]
  var fonts: [UInt32: Float] = [:]
  var styles: [UInt32: ExactSceneTextStyle] = [:]
  var colours: [UInt32: ExactSceneTextColour] = [:]
  var insets: [UInt32: ExactSceneFieldInsets] = [:]
  var hints: [UInt32: ExactSceneFieldHints] = [:]
  var placeholders: [UInt32: String] = [:]
  var inertIds = Set<UInt32>()

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func node(_ id: Int64) -> ExactSceneNode? { UInt32(exactly: id).flatMap { nodes[$0] } }
  func parent<T>(_ id: T) -> Int64 { -1 }
  func text(_ id: UInt32) -> String { texts[id] ?? "" }
  func font(_ id: UInt32) -> Float? { fonts[id] }
  func inert(_ id: UInt32) -> Bool { inertIds.contains(id) }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { !inert(id) && node(id)?.generation == generation }
  func shown(_ target: ExactSceneTarget) -> ShownTarget? { ShownTarget(target: target) }
  func nativeTarget(_ id: UInt32) -> NativeTarget? {
    nodes[id].map { NativeTarget(target: ExactSceneTarget(revision: header.revision, node: id, generation: $0.generation)) }
  }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .fieldhints: return hints[id] as? T
    case .textcolour: return colours[id] as? T
    case .fieldinsets: return insets[id] as? T
    case .textstyle: return styles[id] as? T
    }
  }
}

final class SessionView: UIView {
  var session: UnsafeMutableRawPointer? { Unmanaged.passUnretained(self).toOpaque() }
  var pending: (ExactSceneTarget, String)?
  var posts: [(ExactSceneTarget, String)] = []
  var focus: [(UInt32, SceneNativeEvent)] = []
  var typographyCache: AnyObject?
  var snapshot: Snapshot? = Snapshot()
  var views: [UInt32: UIView] = [:]
  var fieldValues: [UInt32: String] = [:]
  var dirtyFields: [UInt32: String?] = [:]
  var changeDrafts: [UInt32: FieldChangeDraft] = [:]
  var composingFields: [UInt32: FieldComposition] = [:]
  var postedRuns = 0
  var acknowledgement: CFRunLoopObserver?

  var writes: [UInt32: Int] = [:]
  func worked(_ kind: String, _ id: UInt32) {
    if kind == "field-write" { writes[id, default: 0] += 1 }
  }
  func listensToFieldEdits() -> Bool { true }
  func refuse(_ msg: String) {}
  func rememberFloatingSearch(_ field: UITextField) {}
  func preserveSearchFont(_ field: UITextField, _ scene: Snapshot, _ id: UInt32) -> Bool { false }
  func sessionError() -> String { "err" }
  func runPosted(shown: Bool = false) {
    guard shown, let (target, value) = pending, let snapshot,
      target.revision == snapshot.header.revision,
      snapshot.acceptsTarget(target.node, generation: target.generation)
    else { preconditionFailure("missing or stale field post") }
    pending = nil
    posts.append((target, value))
  }
  func applyTextInputDirection(_ id: UInt32, _ input: TextInputView) {
    switch writingDirection(id) {
    case .rightToLeft: input.semanticContentAttribute = .forceRightToLeft
    case .leftToRight: input.semanticContentAttribute = .forceLeftToRight
    default: input.semanticContentAttribute = .unspecified
    }
  }
  func platformFont(_ id: UInt32) -> UIFont {
    UIFont.systemFont(ofSize: CGFloat(snapshot?.font(id) ?? 16))
  }
  func packedControlColour(_ light: UInt32, _ dark: UInt32) -> UIColor {
    UIColor(
      red: CGFloat(light >> 24 & 255) / 255,
      green: CGFloat(light >> 16 & 255) / 255,
      blue: CGFloat(light >> 8 & 255) / 255,
      alpha: CGFloat(light & 255) / 255
    )
  }
  func deliverFieldInput(
    _ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ delivered: String,
    _ capture: FieldCapture
  ) {
    guard let shown = snapshot?.shown(target) else { settleFields(); return }
    _ = deliverText(shown, delivered, capture: capture)
  }
  func nativeInput(_ target: NativeTarget, _ kind: SceneNativeEvent) {
    focus.append((target.target.node, kind))
  }
  func compositionCapture(_ id: UInt32, extending capture: FieldCapture) -> FieldCapture { capture }
  func retainCompositionCapture(_ id: UInt32, _ capture: FieldCapture) {}
  func clearCompositionCapture(_ id: UInt32) {}
  func consumeQueuedFieldCapture(_ id: UInt32, _ capture: FieldCapture) {}
  func rememberFieldDelivery(_ id: UInt32, _ value: String) {}
  func settleFieldDelivery(_ id: UInt32, _ field: UITextField) {}
  func holdUnpostedFieldCapture(_ id: UInt32, _ field: UITextField, _ composition: FieldComposition) {}
  func unpostedFieldCapture(_ field: UITextField, matching value: String) -> FieldCapture? { nil }
  func clearUnpostedFieldCapture(_ field: UITextField) {}
  func applyTextInputHints(_ id: UInt32, _ input: TextInputView) -> Bool {
    guard let snapshot, let r = snapshot.hints[id] else { return false }
    let value = snapshot.placeholders[id] ?? ""
    let colour = r.coloured != 0 ? packedControlColour(r.light, r.dark) : nil
    input.textInputSetPlaceholder(value, colour: colour)
    return input.textInputApplyTraits(
      r.capitalization == 0 ? .none : .sentences,
      nil,
      r.keyboard == 5 ? .emailAddress : .default,
      r.returnkey == 1 ? .done : .default,
      nil,
      r.correction_off != 0 ? .no : .default,
      r.spelling_off != 0 ? .no : .default,
      r.secure != 0
    )
  }
  func textInputAlignmentFor(_ id: UInt32) -> NSTextAlignment? {
    guard let alignment = textStyle(id)?.alignment, alignment != 0 else { return .natural }
    return textAlignment(alignment - 1)
  }
}

@MainActor
private func setSceneTraits<T: UIView>(_: T, _ view: UIView, _ traits: UIAccessibilityTraits) {
  view.accessibilityTraits = traits
}

@main
@MainActor
struct TextAreaProbeMain {
  nonisolated static func check(_ cond: Bool, _ msg: String) {
    if !cond {
      fputs("FAIL: \(msg)\n", stderr)
      exit(2)
    }
  }

  static func main() {
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    window.isHidden = false
    window.layoutIfNeeded()
    let s = host.snapshot!

    // Stand in for a trait owned by UIKit. An empty scene update must leave it in place.
    for editor in [SceneTextArea(frame: .zero), GrowingTextArea(frame: .zero)] {
      editor.accessibilityTraits = .header
      setSceneTraits(host, editor, [])
      check(editor.accessibilityTraits.contains(.header), "scene replaced native editor traits")
      editor.textInputApplyEnabled(false, editable: true, readonly: false)
      setSceneTraits(host, editor, .notEnabled)
      check(editor.accessibilityTraits.contains([.header, .notEnabled]), "disabled editor traits")
      setSceneTraits(host, editor, [])
      check(!editor.accessibilityTraits.contains(.notEnabled), "inert alone is not disabled")
      editor.textInputApplyEnabled(true, editable: true, readonly: true)
      check(!editor.accessibilityTraits.contains(.notEnabled), "readonly editor reported disabled")
      setSceneTraits(host, editor, .notEnabled)
      editor.textInputResetRecycled()
      check(editor.accessibilityTraits.contains(.header) && !editor.accessibilityTraits.contains(.notEnabled),
        "recycled editor kept scene traits")
    }

    let single = UITextField(frame: CGRect(x: 16, y: 20, width: 300, height: 40))
    single.tag = 1
    host.views[1] = single
    host.addSubview(single)
    host.installField(single)
    s.nodes[1] = ExactSceneNode(
      node: 1, generation: 3,
      flags: SceneFlag.editable | SceneFlag.fieldPolicy | SceneFlag.fieldComputed | SceneFlag.fieldInput
    )
    s.texts[1] = "Single"
    host.fieldFace(1)
    check(single.text == "Single", "UITextField initial controlled sync failed")

    let area = GrowingTextArea(frame: CGRect(x: 16, y: 80, width: 300, height: 120))
    area.tag = 2
    host.views[2] = area
    host.addSubview(area)
    host.installTextArea(area)
    s.nodes[2] = ExactSceneNode(
      node: 2, generation: 5,
      flags: SceneFlag.editable | SceneFlag.fieldMultiline | SceneFlag.fieldPolicy
        | SceneFlag.fieldComputed | SceneFlag.fieldInput | SceneFlag.fieldFocus | SceneFlag.fieldBlur
    )
    s.fonts[2] = 18
    s.colours[2] = ExactSceneTextColour(light: 0x112233FF, dark: 0x112233FF)
    s.hints[2] = ExactSceneFieldHints(capitalization: 1, keyboard: 0, returnkey: 0, coloured: 1, light: 0x8899AAFF, dark: 0x8899AAFF)
    s.insets[2] = ExactSceneFieldInsets(top: 3, right: 7, bottom: 5, left: 19)
    s.placeholders[2] = "Write, then fold"
    s.texts[2] = ""
    host.fieldFace(2)
    area.layoutIfNeeded()
    check(area.font?.pointSize == 18, "textarea font size must sync to 18pt")

    s.hints[2]!.content_sizing = 1
    area.setNeedsLayout()
    area.layoutIfNeeded()
    check(!area.isScrollEnabled, "a fitting composer must leave scrolling to its parent")
    area.text = Array(repeating: "line", count: 14).joined(separator: "\n")
    area.setNeedsLayout()
    area.layoutIfNeeded()
    check(area.isScrollEnabled, "an overflowing composer must scroll to keep its caret visible")
    area.contentOffset.y = 24
    area.text = ""
    area.setNeedsLayout()
    area.layoutIfNeeded()
    check(!area.isScrollEnabled && area.contentOffset == .zero, "a cleared composer must return to its origin")
    s.hints[2]!.content_sizing = 0
    area.setNeedsLayout()
    area.layoutIfNeeded()
    check(area.isScrollEnabled, "a fixed textarea keeps native scrolling")

    let placeholderLabel = area.subviews.compactMap { $0 as? UILabel }.first
    check(placeholderLabel != nil, "SceneTextArea must host placeholder UILabel")
    check(placeholderLabel?.isHidden == false, "placeholder must be visible when textarea text is empty")
    check(placeholderLabel?.text == "Write, then fold", "placeholder text mismatch")

    check(area.textContainerInset == UIEdgeInsets(top: 3, left: 19, bottom: 5, right: 7)
      && area.textContainer.lineFragmentPadding == 0, "textarea must edit inside its scene content box")
    check(placeholderLabel?.frame.origin == CGPoint(x: 19, y: 3), "placeholder must use the same content origin")
    s.insets[2] = nil
    host.fieldFace(2)
    area.layoutIfNeeded()
    check(area.textContainerInset == .zero && placeholderLabel?.frame.origin == .zero,
      "removing the scene insets must clear the editor and placeholder together")

    s.texts[2] = "Line 1\nLine 2"
    host.fieldFace(2)
    check(area.text == "Line 1\nLine 2", "textarea must preserve embedded newlines; got \(String(describing: area.text))")
    check(placeholderLabel?.isHidden == true, "placeholder must hide when textarea has text")

    host.textFieldDidBeginEditing(single)
    host.textFieldDidEndEditing(single)
    check(host.focus.isEmpty, "unsubscribed field must not post")
    s.nodes[1]!.flags |= SceneFlag.fieldFocus
    host.textFieldDidBeginEditing(single)
    host.textFieldDidEndEditing(single)
    check(host.focus.count == 1 && host.focus[0].0 == 1 && host.focus[0].1 == .focus,
      "single-line field must deliver only the subscribed focus event")
    s.nodes[1]!.flags |= SceneFlag.fieldBlur
    s.inertIds.insert(1)
    host.textFieldDidBeginEditing(single)
    s.inertIds.remove(1)
    s.nodes[1]!.flags |= SceneFlag.disabled
    host.textFieldDidBeginEditing(single)
    s.nodes[1]!.flags &= ~SceneFlag.disabled
    let stale = UITextField()
    stale.tag = 1
    host.textFieldDidEndEditing(stale)
    check(host.focus.count == 1, "stale, disabled and inert editors must not post")
    host.textFieldDidEndEditing(single)
    check(host.focus.count == 2 && host.focus.last?.1 == .blur,
      "subscribed field must deliver blur once")

    host.textViewDidBeginEditing(area)
    check(host.focus.count == 3 && host.focus.last?.0 == 2 && host.focus.last?.1 == .focus, "textarea focus event must post")
    area.text = "Line 1\nLine 2\nLine 3"
    host.textViewDidChange(area)
    check(
      host.posts.last?.0.node == 2 && host.posts.last?.1 == "Line 1\nLine 2\nLine 3",
      "textarea edit must post full multiline string; got \(host.posts)"
    )
    host.textViewDidEndEditing(area)
    check(host.focus.count == 4 && host.focus.last?.0 == 2 && host.focus.last?.1 == .blur, "textarea blur event must post")

    // A different engine value must wait until the mark clears.
    s.texts[2] = "Line 1\nLine 2\nLine 3"
    let observer = NotificationCenter.default.addObserver(
      forName: NSTextStorage.didProcessEditingNotification, object: area.textStorage, queue: nil
    ) { _ in check(false, "echoing a multiline edit rewrote text storage") }
    host.fieldFace(2)
    NotificationCenter.default.removeObserver(observer)
    host.settleFields()
    check(area.becomeFirstResponder(), "textarea refused focus")
    area.setMarkedText("nihao", selectedRange: NSRange(location: 5, length: 0))
    check(area.markedTextRange != nil, "UITextView must have active markedTextRange for IME guard check")
    // Drain the edit turn produced by `setMarkedText` (mirrors engine answering the composition edit).
    host.settleFields()
    let markedSnapshot = area.text ?? ""
    s.texts[2] = "EngineOverwrite"
    host.fieldFace(2)
    host.settleFields()
    check(
      area.text == markedSnapshot,
      "IME markedTextRange != nil MUST block engine overwrite during composition; got \(String(describing: area.text))"
    )
    func settleComposition(_ id: UInt32) {
      let deadline = Date().addingTimeInterval(10)
      while host.composingFields[id] != nil && Date() < deadline {
        if !RunLoop.main.run(mode: .default, before: deadline) { break }
      }
      check(host.composingFields[id] == nil, "composition did not settle")
    }
    area.unmarkText()
    host.textViewDidChangeSelection(area)
    settleComposition(2)
    check(
      area.text == "EngineOverwrite",
      "after IME composition ends, postponed engine value must settle; got \(String(describing: area.text))"
    )

    // The emoji occupies two UTF-16 units. The middle Hebrew letter starts at offset four.
    let rtl = ExactSceneTextStyle(direction: SceneKernelDirection.rtl.rawValue + 1)
    s.styles[2] = rtl
    s.hints[2]!.content_sizing = 1
    s.texts[2] = "A😀Z"
    host.fieldFace(2)
    check(area.semanticContentAttribute == .forceRightToLeft, "textarea lost its RTL direction")
    area.selectedRange = NSRange(location: 3, length: 0)
    let beforeBidi = host.posts.count
    let areaWrites = host.writes[2]
    let mixed = "A😀אבגZ"
    area.setMarkedText("אבג", selectedRange: NSRange(location: 1, length: 1))
    func checkBidi(_ step: String) {
      check(host.posts.count == beforeBidi + 1 && host.posts.last?.0.node == 2
        && host.posts.last?.1 == mixed, "expected one mixed textarea edit \(step)")
      check(area.text == mixed && area.markedTextRange.flatMap { area.text(in: $0) } == "אבג",
        "mixed text or marked range changed \(step)")
      check(area.selectedRange == NSRange(location: 4, length: 1),
        "bidi selection \(step) expected {4, 1}, got \(area.selectedRange)")
    }
    checkBidi("before echo")
    func lineHeight() -> CGFloat? {
      (area.textStorage.attribute(.paragraphStyle, at: 4, effectiveRange: nil) as? NSParagraphStyle)?.minimumLineHeight
    }
    let markedHeight = lineHeight()
    s.header.revision += 1
    s.texts[2] = host.posts.last?.1
    s.styles[2]!.line_height_set = 1
    s.styles[2]!.line_height = 36
    host.fieldFace(2)
    host.settleFields()
    checkBidi("after echo")
    check(markedHeight != 36 && lineHeight() == markedHeight, "restyled marked textarea text")
    area.unmarkText()
    host.textViewDidChangeSelection(area)
    host.textViewDidChange(area)
    settleComposition(2)
    func checkCommittedArea() {
      check(host.writes[2] == areaWrites, "rewrote the mixed textarea value on commit")
      check(area.markedTextRange == nil && area.text == mixed, "textarea commit changed the text or mark")
      check(area.selectedRange == NSRange(location: 4, length: 0),
        "textarea commit expected caret {4, 0}, got \(area.selectedRange)")
      check(host.posts.count == beforeBidi + 1, "commit repeated the mixed textarea edit")
    }
    checkCommittedArea()
    host.fieldFace(2)
    checkCommittedArea()
    check(lineHeight() == 36, "the next style pass missed the new line height")
    s.styles[2] = nil
    host.fieldFace(2)

    s.styles[1] = rtl
    s.texts[1] = "א😀ז"
    host.fieldFace(1)
    check(single.semanticContentAttribute == .forceRightToLeft, "field lost its RTL direction")
    check(single.becomeFirstResponder(), "single-line editor refused focus")
    // The standalone probe has no UIApplication to route UIControl actions.
    let edit = NSStringFromSelector(#selector(SessionView.edit(_:)))
    check(single.actions(forTarget: host, forControlEvent: .editingChanged) == [edit],
      "single-line edit handler was not installed")
    func singleSelection() -> NSRange? {
      single.selectedTextRange.map {
        NSRange(location: single.offset(from: single.beginningOfDocument, to: $0.start),
          length: single.offset(from: $0.start, to: $0.end))
      }
    }
    guard let middle = single.position(from: single.beginningOfDocument, offset: 3),
      let range = single.textRange(from: middle, to: middle)
    else {
      check(false, "missing single-line position after the emoji")
      return
    }
    single.selectedTextRange = range
    let beforeSingle = host.posts.count
    let singleWrites = host.writes[1]
    single.setMarkedText("abc", selectedRange: NSRange(location: 1, length: 1))
    host.edit(single)
    func checkSingle(_ step: String) {
      check(host.posts.count == beforeSingle + 1 && host.posts.last?.0.node == 1
        && host.posts.last?.1 == "א😀abcז", "expected one mixed single-line edit \(step)")
      check(single.text == "א😀abcז" && single.markedTextRange.flatMap { single.text(in: $0) } == "abc",
        "single-line text or mark changed \(step)")
      check(singleSelection() == NSRange(location: 4, length: 1), "single-line selection changed \(step)")
    }
    checkSingle("before echo")
    s.header.revision += 1
    s.texts[1] = host.posts.last?.1
    host.fieldFace(1)
    host.settleFields()
    checkSingle("after echo")
    single.unmarkText()
    host.textFieldDidChangeSelection(single)
    host.edit(single)
    settleComposition(1)
    check(host.writes[1] == singleWrites, "rewrote the mixed single-line value on commit")
    check(single.markedTextRange == nil && single.text == "א😀abcז",
      "single-line commit changed the text or mark")
    guard let caret = singleSelection() else {
      check(false, "single-line commit lost the selection")
      return
    }
    check(caret == NSRange(location: 4, length: 0),
      "single-line commit expected caret {4, 0}, got \(caret)")
    check(host.posts.count == beforeSingle + 1, "commit repeated the mixed single-line edit")
    check(area.becomeFirstResponder(), "textarea refused focus")

    // Drive UIKit's own edit callbacks through overflow and back. The mock
    // scene acknowledges each accepted value before the next keystroke.
    s.hints[2]!.content_sizing = 1
    area.frame.size.height = 100
    for insets: ExactSceneFieldInsets in [
      .init(top: 3, right: 7, bottom: 5, left: 19),
      .init(top: 0, right: 0, bottom: 0, left: 0),
    ] {
      s.insets[2] = insets
      s.texts[2] = "A"
      host.fieldFace(2)
      area.selectedRange = NSRange(location: 1, length: 0)
      let original = area.frame
      for lines in [2, 3, 4, 5, 6, 5, 4, 3, 2, 1] {
        let count = host.posts.count
        if lines > area.text.count { area.insertText("\n") } else { area.deleteBackward() }
        let expected = "A" + String(repeating: "\n", count: lines - 1)
        check(host.posts.count == count + 1 && host.posts.last?.1 == expected,
          "each insert or delete must deliver the complete value once")
        s.header.revision += 1
        s.texts[2] = host.posts.last?.1
        host.fieldFace(2)
        host.settleFields()
        area.setNeedsLayout()
        area.layoutIfNeeded()
        check(area.selectedRange == NSRange(location: lines, length: 0),
          "acknowledging a growing edit moved the caret")
        check(area.frame == original, "the editor must leave frame ownership to layout")
        if lines == 6 { check(area.isScrollEnabled, "editing through the cap must enable scrolling") }
        if lines == 1 {
          check(!area.isScrollEnabled && area.contentOffset == .zero,
            "deleting back to one line must return scrolling to the parent")
        }
      }
    }
    s.hints[2]!.content_sizing = 0

    s.nodes[2] = ExactSceneNode(
      node: 2, generation: 5,
      flags: SceneFlag.editable | SceneFlag.fieldMultiline | SceneFlag.fieldPolicy
        | SceneFlag.fieldComputed | SceneFlag.fieldReadonly
    )
    area.textInputApplyEnabled(true, editable: true, readonly: true)
    check(area.isEditable == false, "readonly textarea must set UITextView.isEditable = false")
    check(
      host.textView(area, shouldChangeTextIn: NSRange(location: 0, length: 0), replacementText: "x") == false,
      "readonly textarea must refuse text changes in delegate"
    )
    area.textInputApplyEnabled(false, editable: true, readonly: false)
    check(area.isEditable == false && area.isUserInteractionEnabled == false, "disabled textarea must disable editing and interaction")

    let changeArea = SceneTextArea(frame: CGRect(x: 16, y: 220, width: 300, height: 100))
    changeArea.tag = 3
    host.views[3] = changeArea
    host.addSubview(changeArea)
    host.installTextArea(changeArea)
    s.nodes[3] = ExactSceneNode(
      node: 3, generation: 1,
      flags: SceneFlag.editable | SceneFlag.fieldMultiline | SceneFlag.fieldPolicy
        | SceneFlag.fieldComputed | SceneFlag.fieldChange
    )
    s.texts[3] = "Initial"
    host.fieldFace(3)
    let countBefore = host.posts.count
    host.textViewDidBeginEditing(changeArea)
    changeArea.text = "Initial\nEdited"
    host.textViewDidChange(changeArea)
    check(host.posts.count == countBefore, "change-only textarea must defer post until blur")
    s.header.revision += 1
    host.textViewDidEndEditing(changeArea)
    check(
      host.posts.count == countBefore + 1 && host.posts.last?.0.node == 3
        && host.posts.last?.0.revision == s.header.revision
        && host.posts.last?.1 == "Initial\nEdited",
      "change-only textarea must flush draft on blur; got \(host.posts)"
    )

    for replace in [false, true] {
      host.textViewDidBeginEditing(changeArea)
      changeArea.text += "!"
      host.textViewDidChange(changeArea)
      check(host.textInputChangeDraftPending(UInt32(3)), "draft must exist before the scene changes")
      s.header.revision += 1
      if replace { s.nodes[3]?.generation += 1 } else { s.inertIds.insert(3) }
      host.textViewDidEndEditing(changeArea)
      check(host.posts.count == countBefore + 1, "inert and replaced fields must drop drafts")
      s.inertIds.remove(3)
    }

    host.resetRecycledInput(3, changeArea)
    check(changeArea.text == "", "resetRecycledInput must clear SceneTextArea text")
    check(host.fieldValues[3] == nil && host.dirtyFields[3] == nil, "resetRecycledInput must clear session field maps")

    _ = window
    print("S2_TEXTAREA_SIM_PASSED")
    exit(0)
  }
}
"#;

#[test]
#[ignore = "runs on a reserved iOS simulator in the textarea defect unit"]
fn textarea_shared_protocol_ime_readonly_and_w1_seeds_on_simulator_1245_s2() {
    let swift = Path::new(env!("CARGO_MANIFEST_DIR")).join("../swift");
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let harness = dir.join("Harness.swift");
    fs::write(&harness, TEXTAREA_HARNESS_SWIFT).unwrap();
    let sdk = sdk_tool(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )
    .unwrap();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let target = format!("{arch}-apple-ios16.0-simulator");
    let compile = |name: &str, canvas: bool, sources: &[PathBuf]| {
        let bin = dir.join(name);
        let mut args = strings(&[
            "swiftc",
            "-parse-as-library",
            "-whole-module-optimization",
            "-sdk",
            &sdk,
            "-target",
            &target,
            "-swift-version",
            "5",
            "-D",
            "FIELD",
            "-D",
            "FIELD_POLICY",
            "-D",
            "FIELD_INPUT",
            "-D",
            "FIELD_CHANGE",
            "-D",
            "CAPTURED_SHOWN",
            "-D",
            "TEXT_STYLES",
            "-D",
            "TYPOGRAPHY",
        ]);
        if canvas {
            args.extend(strings(&["-D", "CANVAS_FIELD_EVENTS"]));
        }
        args.extend(sources.iter().map(|path| path.display().to_string()));
        args.extend([
            harness.display().to_string(),
            "-o".to_owned(),
            bin.display().to_string(),
        ]);
        run_swift_in(dir, &args, dir).unwrap();
        bin
    };
    let mut sources = [
        "Field.swift",
        "TextArea.swift",
        "InsetTextField.swift",
        "GrowingTextArea.swift",
        "Typography.swift",
        "TextStyle.swift",
    ]
    .map(|file| swift.join(file))
    .to_vec();
    let mut sim =
        Simulator::named_for_automation(&format!("textarea-{}", std::process::id())).unwrap();
    let unobserved = compile("unobserved", false, &sources);
    sources.push(swift.join("FieldEvents.swift"));
    let canvas = compile("canvas", true, &sources);
    let core = compile("core", false, &sources);
    let seed = |name: &str, file: &str, anchor: &str, replacement: &str| {
        let mut inputs = sources.clone();
        let source = inputs.iter_mut().find(|path| path.ends_with(file)).unwrap();
        let text = fs::read_to_string(&*source).unwrap();
        *source = dir.join(file);
        fs::write(&*source, mutate(&text, anchor, replacement)).unwrap();
        compile(name, true, &inputs)
    };
    let marked_area = "let replacesDraft = !fieldCompletion(input, .assignment)\n    if input.markedTextRange != nil {";
    let marked_field = "let replacesDraft = !fieldCompletion(field, .assignment)\n        if field.markedTextRange != nil {";
    let overwritten = seed(
        "overwrite",
        "Field.swift",
        marked_area,
        "let replacesDraft = !fieldCompletion(input, .assignment)\n    if false {",
    );
    let seeds = [
        (
            seed(
                "direction", "Typography.swift",
                "return raw - 1 == SceneKernelDirection.rtl.rawValue ? .rightToLeft : .leftToRight",
                "return .leftToRight",
            ),
            "textarea lost its RTL direction",
        ),
        (
            seed(
                "field-direction", "Field.swift",
                "case .rightToLeft: field.semanticContentAttribute = .forceRightToLeft",
                "case .rightToLeft: field.semanticContentAttribute = .forceLeftToRight",
            ),
            "field lost its RTL direction",
        ),
        (
            seed(
                "rewrite", "Field.swift",
                "func writeTextInput(_ id: UInt32, _ input: TextInputView, _ live: String, _ value: String) {\n    guard live != value else { return }",
                "func writeTextInput(_ id: UInt32, _ input: TextInputView, _ live: String, _ value: String) {",
            ),
            "rewrote the mixed textarea value on commit",
        ),
        (
            seed(
                "field-rewrite", "Field.swift",
                "private func writeField(_ id: UInt32, _ field: UITextField, _ live: String, _ value: String) {\n    guard live != value else { return }",
                "private func writeField(_ id: UInt32, _ field: UITextField, _ live: String, _ value: String) {",
            ),
            "rewrote the mixed single-line value on commit",
        ),
        (
            unobserved,
            "single-line field must deliver only the subscribed focus event",
        ),
        (
            seed("traits", "TextArea.swift", "area.sceneTraits = traits", "area.accessibilityTraits = traits"),
            "scene replaced native editor traits",
        ),
        (
            seed(
                "readonly", "TextArea.swift",
                "let canEdit = enabled && editable && !readonly",
                "let canEdit = enabled && editable",
            ),
            "readonly textarea must set UITextView.isEditable = false",
        ),
        (
            seed("restyled", "GrowingTextArea.swift", "guard markedTextRange == nil else { return }", ""),
            "restyled marked textarea text",
        ),
        (
            seed("selection", "Field.swift", marked_area,
                &format!("{marked_area}\n      (input as? UITextView)?.selectedRange.length = 0")),
            "bidi selection after echo expected {4, 1}, got {4, 0}",
        ),
        (
            seed("field-selection", "Field.swift", marked_field,
                &format!("{marked_field}\n          if let start = field.selectedTextRange?.start {{\n            field.selectedTextRange = field.textRange(from: start, to: start)\n          }}")),
            "single-line selection changed after echo",
        ),
        (
            seed(
                "field-duplicate", "Field.swift",
                "if !marked { textFieldDidChangeSelection(field) }\n      if repeated { return }",
                "if !marked { textFieldDidChangeSelection(field) }",
            ),
            "commit repeated the mixed single-line edit",
        ),
    ];
    let duplicate = seed(
        "duplicate",
        "Field.swift",
        "if !marked { textInputDidChangeSelection(input) }\n      if repeated { return }",
        "if !marked { textInputDidChangeSelection(input) }",
    );

    let run = |bin: &Path, seconds| {
        simctl_output(
            &["spawn", &sim.id, bin.to_str().unwrap()],
            Duration::from_secs(seconds),
        )
        .unwrap()
    };
    // The first UIKit process also waits for services starting after SpringBoard.
    for (bin, seconds) in [(canvas, 120), (core, 30)] {
        let output = run(&bin, seconds);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.lines().any(|line| line == "S2_TEXTAREA_SIM_PASSED"),
            "{}: {output:?}",
            bin.display()
        );
    }
    let refusal = |bin: &Path| {
        let output = run(bin, 30);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{}: {output:?}",
            bin.display()
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        stderr
            .lines()
            .find_map(|line| line.strip_prefix("FAIL: "))
            .unwrap_or_else(|| panic!("{}: {output:?}", bin.display()))
            .to_owned()
    };
    let ime_failure = refusal(&overwritten);
    assert!(
        ime_failure.starts_with("IME markedTextRange != nil MUST block engine overwrite"),
        "{ime_failure}"
    );
    for (bin, expected) in seeds {
        let observed = refusal(&bin);
        assert_eq!(observed, expected, "{}", bin.display());
        eprintln!(
            "{} refused: {observed}",
            bin.file_name().unwrap().to_string_lossy()
        );
    }
    let reason = refusal(&duplicate);
    assert_eq!(reason, "commit repeated the mixed textarea edit");
    sim.delete().unwrap();
    eprintln!("seed refused: textarea-repeats-bidi-commit :: {reason}");
}
