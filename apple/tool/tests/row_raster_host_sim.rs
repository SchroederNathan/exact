#![cfg(target_os = "macos")]

//! Automated end-to-end iOS Simulator test for `LLP 1238.000` (`RowRasterHost.swift`,
//! `RowRasterShelf.swift`, `RowRasterPainter.swift`, `SessionView`, and the flat accessibility list):
//! compiles the real Apple Swift session + row-raster sources against an in-memory `Session.h`
//! C fixture and verifies on iOS Simulator:
//! 1. Fail-closed eligibility (`1238.000/fail-closed-eligibility`): static `.box`+`.text` and
//!    pressable-card rows admit; `editable`, `href` side-table, and `gesture` side-table rows
//!    stay on native `RowRecycle` views.
//! 2. Atomic off-main swap + non-interactive static `RasterRowHostView` + per-descendant
//!    accessibility projection & object identity (`1238.000/atomic-handoff-and-a11y`).
//! 3. Synchronous stale-tile native restore before revision acknowledgement when a tiled row
//!    mutates (`1238.000/presentation-epoch-and-stale-restore`).
//! 4. Clean teardown via `SessionView.dispose()`.

use exact_apple_tool::{build::emit_list_links, root, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const STUB_C: &str = include_str!("row_raster/Scene.c");

const HARNESS_SWIFT: &str = r#"
import Foundation
import UIKit

@_silgen_name("test_change_revision")
func test_change_revision() -> UInt64
@_silgen_name("test_changes")
func test_changes() -> UInt32
@_silgen_name("test_latest")
func test_latest() -> Double
@_silgen_name("test_renew_scroll")
func test_renew_scroll()
@_silgen_name("test_scroll_ends")
func test_scroll_ends() -> UInt32
@_silgen_name("test_scroll_offset")
func test_scroll_offset() -> Double
@_silgen_name("test_resting_offset")
func test_resting_offset() -> Double

final class TestScroll: CompletionScroll {
  var cachedImages: [UInt32: CGImage] = [:]
  var warmRequests: [UInt32] = []
  var warmReplies: [UInt32: (CGImage?) -> Void] = [:]
  var imageReads = 0
  var source = "image"
  override var animatingOffset: Bool { requestedAnimation }
  var simulatedTrack = false
  override var isTracking: Bool { simulatedTrack }
  var simulatedDrag = false
  override var isDragging: Bool { simulatedDrag }
}

@_silgen_name("test_scene_reset")
func test_scene_reset()
@_silgen_name("test_scene_stack")
func test_scene_stack(_ array: UInt32, _ table: UInt32, _ node: UInt32, _ rank: Int64)
@_silgen_name("test_scene_set_node")
func test_scene_set_node(
  _ id: UInt32, _ gen: UInt32, _ kind: UInt32, _ flags: UInt32,
  _ x: Float, _ y: Float, _ w: Float, _ h: Float,
  _ parent: Int64, _ role: UInt32, _ text: UnsafePointer<CChar>?
)
@_silgen_name("test_scene_move")
func test_scene_move(_ id: UInt32, _ parent: Int64)
@_silgen_name("test_scene_promote")
func test_scene_promote(_ id: UInt32, _ children: UInt32)
@_silgen_name("test_scene_remove_leaf")
func test_scene_remove_leaf(_ id: UInt32)
@_silgen_name("test_scene_set_inert")
func test_scene_set_inert(_ id: UInt32, _ inert: Bool)
@_silgen_name("test_scene_set_side_flags")
func test_scene_set_side_flags(_ id: UInt32, _ hasHref: Bool, _ hasGesture: Bool)
@_silgen_name("test_scene_commit_revision")
func test_scene_commit_revision(
  _ revision: UInt64, _ whole: UInt32, _ touched: UnsafePointer<UInt32>?, _ count: Int
)
@_silgen_name("test_scene_ack_calls")
func test_scene_ack_calls() -> UInt32
@_silgen_name("test_scene_last_ack_revision")
func test_scene_last_ack_revision() -> UInt64

func check(_ cond: Bool, _ msg: String) {
  if !cond {
    fputs("FAIL: \(msg)\n", stderr)
    exit(2)
  }
}

func setNode(
  _ id: UInt32, gen: UInt32 = 1, kind: SceneKind, flags: UInt32 = 0,
  frame: CGRect, parent: Int64, role: SceneRole = .none, text: String? = nil
) {
  if let text {
    text.withCString { cstr in
      test_scene_set_node(
        id, gen, kind.rawValue, flags,
        Float(frame.minX), Float(frame.minY), Float(frame.width), Float(frame.height),
        parent, role.rawValue, cstr
      )
    }
  } else {
    test_scene_set_node(
      id, gen, kind.rawValue, flags,
      Float(frame.minX), Float(frame.minY), Float(frame.width), Float(frame.height),
      parent, role.rawValue, nil
    )
  }
}

func collectRasterHostViews(in root: UIView) -> [RasterRowHostView] {
  var result: [RasterRowHostView] = []
  func walk(_ v: UIView) {
    if let r = v as? RasterRowHostView, !r.isHidden { result.append(r) }
    for child in v.subviews { walk(child) }
  }
  walk(root)
  return result
}

// The list contains a pressable, so select the flat presenter's caption filter.
func hasButtonCaptions(_: Snapshot) -> Bool { true }

func rowRasterCachedAsset(
  _ view: SessionView, _ asset: RowRasterPendingAsset
) -> (CGImage, CGSize)? {
  guard let scroll = view.views[2] as? TestScroll, let image = scroll.cachedImages[asset.nodeId]
  else { return nil }
  return (image, asset.pixels)
}

func rowRasterPendingAsset(
  _ view: SessionView, _ scene: Snapshot, _ id: UInt32, _ generation: UInt32,
  _ rect: CGRect, _ scale: CGFloat
) -> RowRasterPendingAsset? {
  guard id == 61 || id == 62, let scroll = view.views[2] as? TestScroll else { return nil }
  scroll.imageReads += 1
  return RowRasterPendingAsset(nodeId: id, nodeGeneration: generation, kind: id == 61 ? 0 : 1,
    name: "\(scroll.source)-\(id)", pixels: rect.size, fit: 3, scale: scale, style: 0)
}

func rowRasterWarmAsset(
  _ view: SessionView, _ asset: RowRasterPendingAsset, onScreen: Bool, _ done: @escaping (CGImage?) -> Void
) -> (NSString, UUID)? {
  guard let scroll = view.views[2] as? TestScroll else { return nil }
  scroll.warmRequests.append(asset.nodeId)
  if let image = scroll.cachedImages[asset.nodeId] {
    done(image)
    return nil
  }
  scroll.warmReplies[asset.nodeId] = done
  return (asset.name as NSString, UUID())
}

@main
struct RowRasterHostSimTests {
  @MainActor
  static func checkDeferredRows(_ view: SessionView, _ scroll: TestScroll) {
    let scene = view.snapshot!
    func apply(_ ids: Set<UInt32>, removing: [UInt32] = [], moving: [UInt32] = []) -> Set<UInt32> {
      var touched = ids, gates = ids
      var geometry = moving, replaced = [UInt32](), reordered = [UInt32](), moved = moving
      for id in removing { test_scene_remove_leaf(id) }
      RowRasterHost.prepareApply(view, snapshot: scene, touched: &touched, gates: &gates,
        geometry: &geometry, replaced: &replaced, reordered: &reordered, moved: &moved, removed: removing)
      if !removing.isEmpty {
        check(touched.isEmpty && gates.isEmpty && geometry.isEmpty && replaced.isEmpty,
          "a row selected for rasterization also scheduled native descendants")
      }
      check(gates == touched, "native row restoration skipped interaction checks")
      return touched
    }
    // Stay on the main thread until the rows return, before a worker can install a tile.
    func deferRows(_ ids: Set<UInt32>) -> RowRasterHost {
      RowRasterHost.detach(from: view)
      scroll.contentOffset.y = 300
      let host = RowRasterHost.ensure(on: view)
      check(apply(ids).isEmpty && host.activeTiles.isEmpty, "offscreen rows must be deferred")
      return host
    }
    func changeAppearance(_ host: RowRasterHost) {
      let epoch = host.shelf.envEpoch
      view.overrideUserInterfaceStyle = view.traitCollection.userInterfaceStyle == .dark ? .light : .dark
      if #available(iOS 17.0, *) { view.updateTraitsIfNeeded() }
      RowRasterHost.refreshTraits(view)
      check(host.shelf.envEpoch != epoch, "the appearance change must reach the row host")
    }
    scroll.contentInset = .zero
    scroll.contentSize.height = 6000
    let first = deferRows([10, 20])
    scroll.contentOffset.y = 5000
    _ = apply([])
    scroll.contentOffset.y = 0
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(Set(first.activeTiles.keys) == [10, 20], "returning rows need tiles after pruning")

    let second = deferRows([10])
    changeAppearance(second)
    scroll.contentOffset.y = 0
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(second.activeTiles[10]?.key.envEpoch == second.shelf.envEpoch,
      "the returning row must use the new appearance")

    _ = deferRows([10])
    test_scene_set_side_flags(11, true, false)
    check(apply([11]) == [10, 11], "a new link must restore the entire deferred native row")
    test_scene_set_side_flags(11, false, false)

    let overlap = CGRect(x: 16, y: 20, width: 90, height: 24)
    for id: UInt32 in [12, 13] {
      setNode(id, kind: .pressable, flags: SceneFlag.pressable, frame: overlap, parent: 10)
    }
    setNode(14, kind: .pressable, flags: SceneFlag.pressable | SceneFlag.disabled,
      frame: overlap.offsetBy(dx: 100, dy: 0), parent: 10)
    setNode(15, kind: .pressable, flags: SceneFlag.pressable,
      frame: overlap.offsetBy(dx: 200, dy: 0), parent: 10)
    test_scene_set_inert(15, true)
    let third = deferRows([10, 20])
    scroll.contentOffset.y = 0
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(third.activeTiles.count == 2, "both rows must start tiled")
    test_scene_set_side_flags(11, true, false)
    changeAppearance(third)
    check(third.activeTiles[10] == nil && third.activeTiles[20] != nil
      && (view.views[11] as? UILabel)?.text == "Next Row Title"
      && view.views[11]?.isDescendant(of: scroll) == true,
      "failed recapture must restore native text before the next publication")
    let point = CGPoint(x: overlap.midX, y: overlap.midY)
    let hierarchy = scroll.subviews.map(\.tag).filter { (11...15).contains($0) }
    check(hierarchy == [11, 12, 13, 14, 15], "restoring a flat row reversed sibling order")
    check(view.views[13] != nil && scroll.hitTest(point, with: nil) === view.views[13],
      "restoring overlapping controls must keep the last sibling on top")
    check((view.views[14] as? UIControl)?.isEnabled == false
      && view.views[14]?.isUserInteractionEnabled == false,
      "native row restoration enabled a disabled control")
    check(view.views[15]?.isUserInteractionEnabled == false
      && view.views[15]?.accessibilityElementsHidden == true,
      "native row restoration exposed an inert control")
    test_scene_set_side_flags(11, false, false)

    let atRow = overlap.offsetBy(dx: 0, dy: 620)
    setNode(59, kind: .pressable, flags: SceneFlag.pressable, frame: atRow, parent: 2)
    setNode(60, kind: .box, frame: CGRect(x: 0, y: 620, width: 390, height: 72),
      parent: 2, role: .listitem)
    for id: UInt32 in [61, 62, 63] {
      setNode(id, kind: .text, frame: overlap, parent: 60, role: .text, text: "Item \(id)")
    }
    scroll.bounds.size.height = 180
    let partial = deferRows([60])
    _ = apply([60], removing: [62])
    check(partial.activeTiles.isEmpty, "an offscreen row should remain deferred")
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(partial.activeTiles[60]?.subtree == [60, 61, 63], "stale deferred children")
    _ = apply([60], removing: [63])
    check(partial.activeTiles[60]?.subtree == [60, 61], "stale tiled children")

    let growing = deferRows([20, 60])
    changeAppearance(growing)
    RowRasterHost.finishApply(view, snapshot: scene)
    check(growing.activeTiles.isEmpty, "offscreen rows were drawn before the viewport grew")
    scroll.bounds.size.height = 460
    check(scroll.contentOffset.y == 300, "the growing viewport must keep its scroll origin")
    RowRasterHost.finishApply(view, snapshot: scene)
    check(growing.activeTiles[60]?.key.envEpoch == growing.shelf.envEpoch
      && growing.activeTiles[20] == nil,
      "viewport growth left a newly visible row blank")

    // A warm completion can change the tile key without publishing another scene.
    scroll.bounds.size.height = 180
    setNode(61, kind: .text, frame: overlap, parent: 60, role: .text, text: "Ready")
    guard let row = scene.node(60), let fresh = growing.captureRowIfEligible(
      rowId: 60, rowNode: row, view: view, snapshot: scene, scale: growing.currentScale(view)),
      let image = RowRasterPainter.render(fresh.snapshot)
    else { return check(false, "expected a cacheable replacement tile") }
    growing.shelf.storeRendered(key: fresh.snapshot.key, image: image)
    growing.deferredAssetRepaints[60] = (2, row.generation, .viewport)
    RowRasterHost.finishApply(view, snapshot: scene)
    check(growing.activeTiles[60]?.key != fresh.snapshot.key && growing.deferredAssetRepaints[60] != nil,
      "an offscreen tile repainted outside the lookahead window")
    scroll.bounds.size.height = 460
    RowRasterHost.finishApply(view, snapshot: scene)
    check(scroll.contentOffset.y == 300 && growing.activeTiles[60]?.key == fresh.snapshot.key
      && growing.deferredAssetRepaints.isEmpty, "viewport growth left a placeholder in a visible row")

    scroll.bounds.size.height = 180
    let changing = deferRows([20, 60])
    scroll.bounds.size.height = 460
    changeAppearance(changing)
    check(changing.activeTiles[60]?.key.envEpoch == changing.shelf.envEpoch
      && changing.activeTiles[20] == nil,
      "the trait callback missed a newly visible row")

    // No worker completion can run between the new child and the link.
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
    setNode(62, gen: 2, kind: .text, frame: overlap, parent: 60, role: .text, text: "Added")
    let added = apply([62])
    test_scene_set_side_flags(61, true, false)
    let restored = apply([61])
    check(added.union(restored) == [60, 61, 62] && changing.activeTiles[60] == nil,
      "a child added during scrolling disappeared on native fallback")
    test_scene_set_side_flags(61, false, false)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)

    scroll.bounds.size.height = 180
    let shared = deferRows([60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
    setNode(61, kind: .text, frame: overlap, parent: 60, role: .text, text: "Changed")
    guard let node = scene.node(60), let next = shared.captureRowIfEligible(
      rowId: 60, rowNode: node, view: view, snapshot: scene, scale: shared.currentScale(view)),
      case .admitted(let stamp) = shared.shelf.reserve(
        node: 20, nodeGeneration: 1, key: next.snapshot.key)
    else { return check(false, "a sibling must reserve the updated tile first") }
    check(shared.activeTiles[60] != nil && apply([61]) == [60, 61, 62]
      && shared.activeTiles[60] == nil, "an unowned redraw left the old text on screen")
    shared.shelf.finishWorker(stamp: stamp, image: nil, currentNodeGeneration: 1)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)

    setNode(57, kind: .pressable, flags: SceneFlag.pressable, frame: overlap, parent: 60)
    setNode(58, kind: .text, frame: atRow, parent: 2, role: .text, text: "After")
    let between = deferRows([60])
    for id: UInt32 in [59, 58] {
      view.update(id)
      view.mount(id, ordering: false)
    }
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(between.activeTiles[60] != nil && view.views[59]?.superview === scroll
      && view.views[58]?.superview === scroll, "expected a tile between native siblings")
    func precedes(_ earlier: UIView?, _ later: UIView?) -> Bool {
      guard let earlier, let later, let a = scroll.subviews.firstIndex(of: earlier),
        let b = scroll.subviews.firstIndex(of: later) else { return false }
      return a < b
    }
    let middle = between.activeTiles[60]?.view
    check(precedes(view.views[59], middle) && precedes(middle, view.views[58]),
      "the raster tile covered a later native sibling")
    test_scene_set_side_flags(61, true, false)
    changeAppearance(between)
    let order = scroll.subviews.map(\.tag).filter { [59, 61, 62, 57, 58].contains($0) }
    check(order == [59, 61, 62, 57, 58], "a restored row moved behind earlier siblings")
    check(view.views[57] != nil
      && scroll.hitTest(CGPoint(x: atRow.midX, y: atRow.midY), with: nil) === view.views[57],
      "the earlier sibling intercepted a restored control")

    test_scene_set_side_flags(61, false, false)
    setNode(59, kind: .box, frame: CGRect(x: 0, y: 620, width: 390, height: 72),
      parent: 2, role: .listitem)
    setNode(54, kind: .text, frame: overlap, parent: 59, role: .text, text: "Before")
    let pair = deferRows([59, 60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    let firstTile = pair.activeTiles[59]?.view
    let secondTile = pair.activeTiles[60]?.view
    check(firstTile?.superview === scroll && secondTile?.superview === scroll,
      "both neighboring rows must be tiled")
    check(precedes(firstTile, secondTile), "the earlier tile covered a later tile")
    check(precedes(secondTile, view.views[58]), "the later tile covered subsequent native text")
    test_scene_set_side_flags(61, true, false)
    changeAppearance(pair)
    check(precedes(firstTile, view.views[61]) && precedes(view.views[57], view.views[58]),
      "a restored control lost its position after an active tile")
    test_scene_set_side_flags(61, false, false)
    _ = apply([60])
    RowRasterHost.finishApply(view, snapshot: scene)
    check(pair.activeTiles[60]?.view === secondTile && precedes(firstTile, secondTile)
      && precedes(secondTile, view.views[58]), "a pooled tile kept its old sibling position")

    let other = TestScroll(frame: scroll.bounds)
    other.tag = 56
    other.contentSize = scroll.contentSize
    setNode(56, kind: .box, flags: SceneFlag.scrolls, frame: other.frame, parent: 1)
    view.views[56] = other
    let moved = deferRows([60])
    scroll.contentOffset.y = 5000
    _ = apply([])
    test_scene_move(60, 56)
    check(apply([], moving: [60]).isEmpty, "a deferred move mounted native views")
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(moved.activeTiles[60] == nil, "the old scroll still owns the row")
    other.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: other)
    check(moved.activeTiles[60]?.view.superview === other, "the destination scroll left a moved row blank")
    test_scene_move(60, 1)
    check(apply([], moving: [60]) == [60, 61, 62, 57] && moved.activeTiles[60] == nil,
      "a row leaving the list did not return to native views")
    test_scene_move(60, 2)
    let pending = deferRows([60])
    test_scene_move(60, 1)
    check(apply([], moving: [60]) == [60, 61, 62, 57] && pending.activeTiles.isEmpty,
      "a pending row leaving the list lost its native descendants")
    view.views[56] = nil

    test_scene_move(60, 2)
    let active = deferRows([60])
    let shelf = active.shelf
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    func waitUntil(_ ready: () -> Bool) -> Bool {
      let deadline = Date().addingTimeInterval(2)
      while !ready() && Date() < deadline {
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
      return ready()
    }
    func startFling(_ from: CGFloat, _ to: CGFloat) -> RowRasterHost {
      RowRasterHost.detach(from: view)
      let host = RowRasterHost.ensure(on: view)
      let time = CACurrentMediaTime()
      RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
      scroll.contentOffset.y = from
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: time)
      scroll.contentOffset.y = to
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: time + 0.001)
      check(host.currentScrollVelocity(2) >= 20_000, "expected a draft-speed scroll")
      return host
    }
    func updateText(_ text: String) -> RowRasterKey? {
      setNode(61, kind: .text, frame: overlap, parent: 60, role: .text, text: text)
      return active.captureRowIfEligible(
        rowId: 60, rowNode: scene.node(60)!, view: view, snapshot: scene,
        scale: active.currentScale(view))?.snapshot.key
    }
    check(waitUntil { shelf.inFlightCount == 0 } && active.activeTiles[60] != nil,
      "expected a completed tile before the in-place updates")
    let now = CACurrentMediaTime()
    RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: now)
    scroll.contentOffset.y += 60
    RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: now + 0.001)
    let fastKey = updateText("New while scrolling")
    check(active.currentScrollVelocity(2) >= 20_000 && active.currentScale(view) > 1
      && fastKey != nil && apply([61]).isEmpty, "expected a high-speed Retina redraw")
    check(waitUntil { shelf.inFlightCount == 0 } && active.activeTiles[60]?.key == fastKey,
      "a fast active redraw kept stale text")

    RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: now + 0.3)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
    shelf.trimRestingTo(targetBytes: 0)
    // Occupy the remaining budget with a reservation, without allocating a large image.
    var pressure: RowRasterKey {
      RowRasterKey(contentDigest: 42, envEpoch: shelf.envEpoch, widthPx: 4,
        heightPx: Int32((shelf.maxBytes - shelf.totalChargedBytes) / 16))
    }
    guard case .admitted(let charge) = shelf.reserve(node: 20, nodeGeneration: 1, key: pressure),
      let readyKey = updateText("Photo ready"),
      case .refusedPinnedBudget = shelf.reserve(node: 60, nodeGeneration: 1, key: readyKey)
    else { return check(false, "expected the active tile to pin the remaining space") }
    active.deferredAssetRepaints[60] = (2, 1, .raster)
    active.flushDeferredAssetRepaints(view: view, scroll: scroll)
    check(waitUntil { active.activeTiles[60]?.key == readyKey },
      "a pinned shelf dropped the active image repaint")
    shelf.finishWorker(stamp: charge, image: nil, currentNodeGeneration: 1)

    shelf.trimRestingTo(targetBytes: 0)
    guard case .admitted(let busy) = shelf.reserve(node: 20, nodeGeneration: 1, key: pressure),
      let scrollingKey = updateText("New while full")
    else { return check(false, "expected a full shelf during the drag") }
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
    check(shelf.reserve(node: 60, nodeGeneration: 1, key: scrollingKey) == .refusedBudgetDuringScroll,
      "the shelf must reject ordinary work under scroll pressure")
    check(apply([61]).isEmpty && waitUntil { active.activeTiles[60]?.key == scrollingKey },
      "scroll pressure displaced a visible tile instead of redrawing it")
    check(shelf.cachedImage(for: scrollingKey) == nil && shelf.inFlightCount == 1,
      "an uncached redraw consumed a second reservation")
    shelf.finishWorker(stamp: busy, image: nil, currentNodeGeneration: 1)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)

    _ = updateText("Resting redraw")
    let native = apply([61])
    check(native == [60, 61, 62, 57] && active.activeTiles[60] == nil && shelf.inFlightCount == 1,
      "a resting redraw should keep native views until the worker finishes")
    for id in [UInt32(60), 61, 62, 57] {
      view.update(id)
      view.mount(id, ordering: false)
    }
    let textView = view.views[61]
    test_scene_move(60, 1)
    _ = apply([], moving: [60])
    check(waitUntil { shelf.inFlightCount == 0 } && active.activeTiles[60] == nil
      && textView != nil && view.views[61] === textView,
      "a worker reclaimed a native row outside its scroll")
    test_scene_move(60, 2)

    let promoted = deferRows([60])
    test_scene_move(60, -1)
    check(apply([60]) == [60, 61, 62, 57] && promoted.activeTiles.isEmpty,
      "a root promotion lost the deferred subtree")
    test_scene_move(60, 2)
    let formerList = deferRows([60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(formerList.activeTiles[60] != nil, "expected a tile before changing the scroll container")
    setNode(2, kind: .box, frame: scroll.frame, parent: 1)
    check(apply([2, 61]) == [2, 60, 61, 62, 57] && formerList.activeTiles[60] == nil,
      "a former scroll container kept its tile")
    setNode(2, kind: .box, flags: SceneFlag.scrolls, frame: scroll.frame, parent: 1)

    let late = startFling(240, 300)
    check(apply([60]).isEmpty && late.shelf.inFlightCount == 1, "expected an offscreen draft worker")
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
    check(waitUntil { late.shelf.inFlightCount == 0 }, "late worker did not finish")
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(late.activeTiles[60]?.view.layer.contentsScale == late.currentScale(view),
      "a draft completed after idle and stayed blurry on reveal")

    view.views[56] = other
    test_scene_move(59, 56)
    other.contentOffset.y = 590
    let split = startFling(530, 590)
    check(apply([59, 60]).isEmpty && split.activeTiles[60]?.view.layer.contentsScale == 1
      && split.activeTiles[59]?.view.layer.contentsScale == split.currentScale(view),
      "two panes shared the first row's scroll velocity")
    RowRasterHost.setScrollerActive(view, scrollId: 56, active: true)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
    check(waitUntil { split.activeTiles[60]?.view.layer.contentsScale == split.currentScale(view) }
      && split.shelf.isScrolling, "a drag in the other pane blocked the resting row upgrade")
    RowRasterHost.setScrollerActive(view, scrollId: 56, active: false)
    test_scene_move(59, 2)
    view.views[56] = nil

    setNode(61, kind: .nativeview, frame: overlap, parent: 60)
    setNode(55, kind: .text, frame: overlap, parent: 60, role: .text, text: "Photo")
    scroll.cachedImages[61] = image
    let photos = deferRows([60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(waitUntil { photos.shelf.inFlightCount == 0 } && photos.activeTiles[60]?.decodedImages[61] != nil,
      "expected the original photo")
    check(photos.reportedNaturalSizes[61]?.name == "image-61", "expected the cached photo's size")
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
    scroll.source = "replacement"
    scroll.cachedImages[61] = nil
    setNode(55, kind: .text, frame: overlap, parent: 60, role: .text, text: "Replacement")
    check(apply([55, 61]).isEmpty && photos.shelf.inFlightCount == 1,
      "expected a pending tile with the replacement text")
    check(photos.reportedNaturalSizes[61] == nil, "an uncached replacement retained the previous source")
    // A second row finishes decoding the image before this worker posts its result.
    scroll.cachedImages[61] = image
    let replacement = photos.captureRowIfEligible(
      rowId: 60, rowNode: scene.node(60)!, view: view, snapshot: scene, scale: photos.currentScale(view))
    check(waitUntil { photos.shelf.inFlightCount == 0 } && replacement != nil
      && photos.activeTiles[60]?.key == replacement?.snapshot.key && view.views[55] == nil,
      "a cache fill during a redraw lost the updated tile")
    scroll.cachedImages.removeAll()
    for mixed in [false, true] {
      if mixed { setNode(62, kind: .nativeview, frame: overlap, parent: 60) }
      scroll.warmRequests.removeAll()
      let images = deferRows([60])
      let start = CACurrentMediaTime()
      func sample(_ offset: CGFloat, _ elapsed: Double) {
        scroll.contentOffset.y = offset
        RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: start + elapsed)
      }
      // At 3000 pt/s the row is inside lookahead, still outside the visible margin.
      sample(300, 0)
      sample(396, 0.016)
      check(images.activeTiles[60] != nil && images.deferredAssetRepaints[60] != nil,
        "the approaching image did not defer")
      let reads = scroll.imageReads
      sample(414, 0.022)
      check(scroll.imageReads == reads, "lookahead recaptured a row still waiting for visibility")
      check(!scroll.warmRequests.contains(61) && images.deferredAssetRepaints[60] != nil,
        "lookahead dropped the deferred remote request")
      sample(465, 0.039)
      sample(475, 0.045)
      check(scroll.warmRequests == (mixed ? [62, 61] : [61]) && images.deferredAssetRepaints.isEmpty,
        "a visible row did not request each image exactly once")
    }
    let mixed = deferRows([60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    check(waitUntil { mixed.shelf.inFlightCount == 0 }, "the mixed row never finished")
    func capture() -> RowRasterHost.CapturedRow? {
      mixed.captureRowIfEligible(rowId: 60, rowNode: row, view: view, snapshot: scene,
        scale: mixed.currentScale(view))
    }
    guard let pending = capture(), pending.pendingAssets.count == 2 else {
      return check(false, "expected two uncached images")
    }
    scroll.warmReplies[61]?(nil)
    check(mixed.warmingAssets[60]?[61] == nil && mixed.warmingAssets[60]?[62] != nil,
      "a failed photo did not release just its own ticket")
    mixed.cancelWarmAssets(60, view: view)
    scroll.warmRequests.removeAll()
    scroll.cachedImages[62] = image
    guard let ready = capture(), let local = RowRasterPainter.render(ready.snapshot) else {
      return check(false, "expected a cached icon beside a remote photo")
    }
    mixed.shelf.storeRendered(key: ready.snapshot.key, image: local)
    mixed.scheduleAssetWarm(rowId: 60, nodeGeneration: row.generation,
      pendingAssets: pending.pendingAssets, view: view)
    check(waitUntil { mixed.activeTiles[60]?.key == ready.snapshot.key }
      && scroll.warmRequests.sorted() == [61, 62],
      "a synchronous icon hit duplicated the remote request")
    guard let reply = scroll.warmReplies[61] else { return check(false, "expected a photo request") }
    reply(nil)
    check(waitUntil { mixed.warmingAssets[60] == nil } && scroll.warmRequests.count == 2,
      "a failed photo request remained active or retried immediately")
    mixed.repaintTileAfterWarm(rowId: 60, nodeGeneration: row.generation, view: view,
      scene: scene, scale: mixed.currentScale(view))
    check(scroll.warmRequests.count == 3 && scroll.warmRequests.last == 61,
      "a failed photo blocked a later redraw")
    reply(image)
    check(mixed.warmDecodedImages[60]?[61] == nil && mixed.warmingAssets[60]?[61] != nil,
      "an obsolete callback replaced the new photo request")
    scroll.warmReplies[61]?(image)
    check(waitUntil { mixed.warmingAssets.isEmpty && mixed.activeTiles[60]?.decodedImages[61] != nil },
      "the replacement photo never reached the row")
    scroll.warmReplies.removeAll()
    scroll.cachedImages.removeAll()
    let paired = deferRows([60])
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll)
    let budget = paired.shelf
    check(waitUntil { budget.inFlightCount == 0 } && paired.warmingAssets[60]?.count == 2,
      "expected two pending images on one tile")
    budget.trimRestingTo(targetBytes: 0)
    let fill = RowRasterKey(contentDigest: 42, envEpoch: budget.envEpoch, widthPx: 4,
      heightPx: Int32((budget.maxBytes - budget.totalChargedBytes) / 16))
    guard case .admitted(let full) = budget.reserve(node: 20, nodeGeneration: 1, key: fill),
      let tile = paired.activeTiles[60]?.view else { return check(false, "expected a pinned shelf") }
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
    scroll.warmReplies[61]?(image)
    scroll.warmReplies[62]?(image)
    check(paired.deferredAssetRepaints[60]?.wait == .raster,
      "the second image must wait for the active redraw")
    let busyReads = scroll.imageReads
    paired.retryWaitingRasters(view: view, scene: scene)
    paired.flushDeferredAssetRepaints(view: view, scroll: scroll)
    check(scroll.imageReads == busyReads, "a busy redraw slot caused another capture")
    check(waitUntil { paired.activeTiles[60]?.decodedImages.count == 2 }
      && paired.activeTiles[60]?.view === tile && paired.deferredAssetRepaints[60] == nil,
      "a second image under pressure displaced a live tile")
    budget.finishWorker(stamp: full, image: nil, currentNodeGeneration: 1)
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
    paired.deferredAssetRepaints[60] = (2, row.generation, .raster)
    scroll.contentOffset.y = 400
    let waitingReads = scroll.imageReads
    paired.retryWaitingRasters(view: view, scene: scene)
    let fling = CACurrentMediaTime()
    RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: fling)
    scroll.contentOffset.y = 590
    RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: fling + 0.005)
    paired.retryWaitingRasters(view: view, scene: scene)
    check(paired.currentScrollVelocity(2) >= 10_000 && scroll.imageReads == waitingReads
      && paired.deferredAssetRepaints[60]?.wait == .raster,
      "an offscreen or fast-moving tile retried ahead of visible rows")
    RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
    check(scroll.imageReads > waitingReads && paired.deferredAssetRepaints[60] == nil,
      "a visible waiting row did not resume on stop")
    var oversized = row
    oversized.height = 100_000
    check(paired.captureRowIfEligible(rowId: 60, rowNode: oversized, view: view,
      snapshot: scene, scale: paired.currentScale(view)) == nil,
      "an oversized row could enter the redraw queue")
    scroll.warmReplies.removeAll()
    view.views[56] = other
    for besideDrag in [false, true] {
      let stopping = deferRows([60])
      scroll.warmRequests.removeAll()
      RowRasterHost.setScrollerActive(view, scrollId: 2, active: true)
      if besideDrag { RowRasterHost.setScrollerActive(view, scrollId: 56, active: true) }
      let start = CACurrentMediaTime()
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: start)
      scroll.contentOffset.y = 590
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: start + 0.01)
      check(stopping.currentScrollVelocity(2) >= 10_000 && stopping.deferredAssetRepaints[60] != nil
        && scroll.warmRequests == [62], "expected only the local icon during a fast drag")
      RowRasterHost.setScrollerActive(view, scrollId: 2, active: false)
      check(scroll.warmRequests == [62, 61] && stopping.deferredAssetRepaints.isEmpty
        && stopping.shelf.isScrolling == besideDrag, "stopping left a visible photo deferred")
      if besideDrag { RowRasterHost.setScrollerActive(view, scrollId: 56, active: false) }
    }
    for besideDrag in [false, true] {
      let automatic = deferRows([60])
      scroll.warmRequests.removeAll()
      if besideDrag { RowRasterHost.setScrollerActive(view, scrollId: 56, active: true) }
      let start = CACurrentMediaTime()
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: start)
      scroll.contentOffset.y = 590
      RowRasterHost.materializeApproachingRows(view, scroll: scroll, at: start + 0.01)
      check(automatic.shelf.isScrolling && automatic.deferredAssetRepaints[60] != nil,
        "expected programmatic motion to defer the visible photo")
      check(waitUntil { scroll.warmRequests.contains(61) }
        && automatic.shelf.isScrolling == besideDrag && automatic.deferredAssetRepaints.isEmpty,
        "programmatic motion without an end callback left a visible photo deferred")
      if besideDrag { RowRasterHost.setScrollerActive(view, scrollId: 56, active: false) }
    }
    view.views[56] = nil
    scroll.cachedImages = [61: image, 62: image]
    let resync = deferRows([60])
    check(resync.reportedNaturalSizes.count == 2, "expected two reported sizes before resync")
    test_scene_remove_leaf(61)
    test_scene_commit_revision(6, 1, nil, 0)
    _ = apply([])
    check(resync.reportedNaturalSizes[61] == nil && resync.reportedNaturalSizes[62]?.name == "replacement-62",
      "a whole replacement must keep only live image sources")
    let owner = deferRows([60])
    check(view.views[55] == nil && scene.parent(55) == 60, "expected text inside a deferred row")
    test_scene_promote(55, SceneArray.children.rawValue)
    view.take()
    check(scene.parent(55) == -1 && owner.ownsRow(60), "the promotion must leave the row deferred")
    check(view.views[55] is UILabel && view.views[55]?.superview === view,
      "a promoted row descendant lost its native view")
  }

  @MainActor
  static func main() {
    test_scene_reset()

    // Root (1) -> Scrolling List (2, flags = SceneFlag.scrolls) -> 5 rows:
    //   Row 10: eligible static box + text (11)
    //   Row 20: eligible pressable card box + text (21)
    //   Row 30: disqualified editable text (31, SceneFlag.editable)
    //   Row 40: disqualified by SceneTable.href on child (41)
    //   Row 50: disqualified by SceneTable.gesture on child (51)
    setNode(1, kind: .box, frame: CGRect(x: 0, y: 0, width: 390, height: 844), parent: -1)
    setNode(
      2, kind: .scroll, flags: SceneFlag.scrolls | SceneFlag.scrollChanges | SceneFlag.scrollCompletion,
      frame: CGRect(x: 0, y: 0, width: 390, height: 844), parent: 1
    )

    setNode(10, kind: .box, frame: CGRect(x: 0, y: 0, width: 390, height: 72),
      parent: 2, role: .listitem)
    setNode(
      11, kind: .text, frame: CGRect(x: 16, y: 20, width: 358, height: 24),
      parent: 10, role: .text, text: "Static Row Title"
    )

    setNode(
      20, kind: .pressable, flags: SceneFlag.pressable | SceneFlag.focusable,
      frame: CGRect(x: 0, y: 72, width: 390, height: 72), parent: 2,
      role: .button, text: "Pressable Card"
    )
    setNode(
      21, kind: .text, frame: CGRect(x: 16, y: 92, width: 358, height: 24),
      parent: 20, role: .text, text: "Pressable Card"
    )

    setNode(30, kind: .box, frame: CGRect(x: 0, y: 144, width: 390, height: 72), parent: 2)
    setNode(
      31, kind: .text, flags: SceneFlag.editable,
      frame: CGRect(x: 16, y: 164, width: 358, height: 24),
      parent: 30, role: .text, text: "Editable Field"
    )

    setNode(40, kind: .box, frame: CGRect(x: 0, y: 216, width: 390, height: 72), parent: 2)
    setNode(
      41, kind: .text, frame: CGRect(x: 16, y: 236, width: 358, height: 24),
      parent: 40, role: .text, text: "Link Row"
    )
    // Verify raw table IDs match our C stub constants (17 = href, 33 = gesture? check via fallback).
    test_scene_set_side_flags(41, true, false)

    setNode(50, kind: .box, frame: CGRect(x: 0, y: 288, width: 390, height: 72), parent: 2)
    setNode(
      51, kind: .text, frame: CGRect(x: 16, y: 308, width: 358, height: 24),
      parent: 50, role: .text, text: "Swipe Row"
    )
    test_scene_set_side_flags(51, false, true)

    setNode(3, kind: .box, flags: SceneFlag.scrolls | SceneFlag.scrollChanges, frame: .zero, parent: 1)
    setNode(4, kind: .box, flags: SceneFlag.scrolls, frame: .zero, parent: 1)
    let allNodes: [UInt32] = [1, 2, 10, 11, 20, 21, 30, 31, 40, 41, 50, 51, 3, 4]
    allNodes.withUnsafeBufferPointer { ptr in
      test_scene_commit_revision(1, 1, ptr.baseAddress, ptr.count)
    }

    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let view = SessionView(frame: window.bounds, identity: 1, openAtCreation: false)
    view.session = exact_session_create(nil, 0, 1, 390, 844, 17, measureText, nil)
    window.addSubview(view)
    view.take()

    // Immediately after Revision 1 apply (before frame-commit acknowledgement & before async raster):
    // all rows have complete native projections!
    check(view.views[11] is UILabel, "row 10 text must be native before async raster finishes")
    check(view.views[21] is UILabel, "row 20 text must be native before async raster finishes")
    check(view.views[31] is UILabel, "row 30 editable text must be native")

    func waitForTiles(_ revision: UInt64) {
      let deadline = Date().addingTimeInterval(10)
      while test_scene_last_ack_revision() != revision || collectRasterHostViews(in: view).count != 2 {
        check(Date() < deadline, "waiting for both tiles and acknowledgement of revision \(revision)")
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    waitForTiles(1)
    check(test_scene_ack_calls() == 1 && test_scene_last_ack_revision() == 1, "revision 1 must ack, got calls=\(test_scene_ack_calls()) rev=\(test_scene_last_ack_revision())")

    // 1. Fail-closed eligibility: rows 10 & 20 rasterized; rows 30, 40, 50 stayed native!
    let tiles = collectRasterHostViews(in: view)
    check(tiles.count == 2, "expected exactly 2 rasterized rows (10 & 20), got \(tiles.count)")
    check(view.views[10] == nil && view.views[11] == nil, "row 10 native views must be removed after tile install")
    check(view.views[20] == nil && view.views[21] == nil, "row 20 native views must be removed after tile install")
    check(view.views[31] is UILabel, "disqualified editable row 30 MUST stay native")
    check(view.views[41] is UILabel, "disqualified side-table row 40 MUST stay native")
    check(view.views[51] is UILabel, "disqualified side-table row 50 MUST stay native")

    // 2. Non-interactive static tile vs interactive pressable card tile.
    let staticTile = tiles.first { abs($0.frame.minY - 0) < 1 }
    let pressableTile = tiles.first { abs($0.frame.minY - 72) < 1 }
    check(staticTile != nil && pressableTile != nil, "expected tiles at y=0 and y=72")
    check(staticTile!.layer.contents != nil, "static tile must have CGImage contents")
    check(!staticTile!.isUserInteractionEnabled, "static tile MUST be non-interactive (touches pass to UIScrollView)")
    check(!staticTile!.point(inside: CGPoint(x: 20, y: 20), with: nil), "static tile point(inside:) must return false")
    check(pressableTile!.layer.contents != nil, "pressable tile must have CGImage contents")
    check(pressableTile!.isUserInteractionEnabled, "pressable card tile must accept taps on committed hit rects")
    check(pressableTile!.point(inside: CGPoint(x: 20, y: 20), with: nil), "pressable tile must hit inside card bounds")

    #if APPEARANCE
    guard let list = view.views[2] as? SceneScroll, let native = view.views[30],
      let tile = staticTile, tile.superview === list, native.superview === list else {
      return check(false, "expected native and tiled siblings under the styled list")
    }
    let edge = CALayer()
    list.layer.insertSublayer(edge, at: 0)
    list.lowerBarContent()
    let content = (list.layer.sublayers ?? []).filter { [tile.layer, native.layer, edge].contains($0) }
    check(content == [tile.layer, native.layer, edge], "restoring the scroll edge reordered the mixed rows")
    edge.removeFromSuperlayer()
    if #available(iOS 26.0, *) {
      let ranks: [(UInt32, Int64)] = [(10, 1), (10, 0), (11, 1), (11, 0)]
      for (index, (node, rank)) in ranks.enumerated() {
        test_scene_stack(SceneArray.stacking.rawValue, SceneTable.paintorder.rawValue, node, rank)
        test_scene_commit_revision(UInt64(index + 2), 0, nil, 0)
        view.take()
        check(RowRasterHost.attached(to: view)?.activeTiles[10]?.view === tile,
          "a rank-only update retired the tile")
        let top = node == 10 ? CGFloat(rank) : 0
        check(list.topPaintRank == top && tile.layer.zPosition == 0
          && native.layer.zPosition == -top, "a nested rank changed the scroll edge depth")
        waitForTiles(UInt64(index + 2))
      }
    }
    guard let host = RowRasterHost.attached(to: view), let scene = view.snapshot,
      let example = host.activeTiles[10], let pixels = host.shelf.cachedImage(for: example.key)
    else { return check(false, "expected a reusable row image") }
    var previous: UIView?
    for id: UInt32 in [52, 53] {
      list.layer.insertSublayer(edge, at: 0)
      list.lowerBarContent()
      setNode(id, kind: .box, frame: tile.frame.offsetBy(dx: 0, dy: 360), parent: 2, role: .listitem)
      host.installTile(rowId: id, nodeGeneration: 1, snapshotKey: example.key, isOpaque: false,
        image: pixels, scale: tile.layer.contentsScale, subtree: [id], hitRects: [],
        decodedImages: [:], view: view, scene: scene)
      guard let last = host.activeTiles[id]?.view else { return check(false, "expected a trailing tile") }
      if let previous { check(last === previous, "the second row must reuse a pooled view") }
      let layers = (list.layer.sublayers ?? []).filter { [native.layer, last.layer, edge].contains($0) }
      check(layers == [native.layer, last.layer, edge], "a trailing tile covered the restored scroll edge")
      previous = last
      test_scene_remove_leaf(id)
      var touched = Set<UInt32>(), gates = touched
      var geometry: [UInt32] = [], replaced = geometry, reordered = geometry, moved = geometry
      RowRasterHost.prepareApply(view, snapshot: scene, touched: &touched, gates: &gates,
        geometry: &geometry, replaced: &replaced, reordered: &reordered, moved: &moved, removed: [id])
      check(last.isHidden, "retiring the last row should hide its tile")
      edge.removeFromSuperlayer()
    }
    #else
    func tileStops() -> [UIAccessibilityElement] {
      (view.accessibilityElements ?? []).compactMap { $0 as? UIAccessibilityElement }
        .filter { $0.isAccessibilityElement }
    }
    // UIKit can release the array before it queries an element.
    weak var previous: UIAccessibilityElement?
    autoreleasepool {
      previous = tileStops().first
    }
    check(previous != nil, "the tiled row must retain its text element between accessibility reads")
    let stops = tileStops()
    check(stops.map { $0.accessibilityLabel } == ["Static Row Title", "Pressable Card"],
      "the tiled list must expose the text and button once each without an empty row stop")
    check(stops.map { $0.accessibilityIdentifier } == ["11", "20"],
      "the button must speak its own caption after the static text")
    check(previous === stops.first, "a second read must return the same text element")
    let automation = view.accessibleContent(nil, forAutomation: true)
    check(automation.contains { ($0 as? UIAccessibilityElement)?.accessibilityIdentifier == "21" },
      "automation must still expose the button's text node")

    // 4. Synchronous stale-tile native restore BEFORE revision acknowledgement when Row 10 mutates!
    setNode(
      11, gen: 1, kind: .text, frame: CGRect(x: 16, y: 20, width: 358, height: 24),
      parent: 10, role: .text, text: "Updated Row Title"
    )
    let touchedRev2: [UInt32] = [11]
    touchedRev2.withUnsafeBufferPointer { ptr in
      test_scene_commit_revision(2, 0, ptr.baseAddress, ptr.count)
    }
    view.take()

    // IMMEDIATELY upon view.take() returning — BEFORE frame-commit acknowledgement (ack_calls still 1)!
    // Row 10 MUST be restored natively with zero blank frame!
    check(test_scene_ack_calls() == 1, "stale native restore must happen strictly BEFORE revision 2 acknowledgement")
    let restoredLabel = view.views[11] as? UILabel
    check(restoredLabel != nil, "mutated tiled row MUST synchronously restore native UILabel before acknowledgement")
    check(restoredLabel?.text == "Updated Row Title", "restored UILabel must show updated text, got \(String(describing: restoredLabel?.text))")
    let tilesImmediate = collectRasterHostViews(in: view)
    check(tilesImmediate.count == 1, "stale row 10 tile must be retired synchronously while untouched row 20 stays tiled; got \(tilesImmediate.count)")

    waitForTiles(2)
    check(test_scene_ack_calls() == 2 && test_scene_last_ack_revision() == 2, "revision 2 must ack")
    let tilesAfterReRaster = collectRasterHostViews(in: view)
    check(tilesAfterReRaster.count == 2, "updated row 10 must re-rasterize off-main")
    let updated = tileStops().first
    check(updated === stops[0] && updated?.accessibilityLabel == "Updated Row Title",
      "repainting the same generation must refresh its label and preserve its element")
    setNode(11, gen: 2, kind: .text, frame: CGRect(x: 16, y: 20, width: 358, height: 24),
      parent: 10, role: .text, text: "Next Row Title")
    let replacement = tileStops().first
    check(replacement !== stops[0] && replacement?.accessibilityLabel == "Next Row Title",
      "a new generation must get a new accessibility element")

    let saved = view.views[2]
    let scroll = TestScroll(frame: window.bounds)
    scroll.contentSize = CGSize(width: 390, height: 3000)
    scroll.tag = 2
    view.views[2] = scroll
    let before = test_scroll_ends()
    func move(_ y: CGFloat) {
      scroll.contentOffset.y = y
      view.scrollViewDidScroll(scroll)
      view.flushReports()
    }
    view.reports.retire(2)
    scroll.contentInset.top = 40
    move(0)
    check(test_scroll_ends() == before && test_scroll_offset() == 40,
      "raw zero lies 40 points from the adjusted start without completing a jump")
    view.reports.applying = true
    move(-40)
    view.reports.applying = false
    let topEnds = test_scroll_ends()
    scroll.contentInset.top = 65
    move(-65)
    check(test_scroll_offset() == 0 && test_scroll_ends() == topEnds,
      "preserving the adjusted origin must leave scrollTop at zero")
    view.reports.retire(2)
    scroll.contentInset.top = 0
    view.reports.applying = true
    move(30)
    view.reports.applying = false
    view.scrollViewWillBeginDragging(scroll)
    scroll.simulatedDrag = true
    move(220)
    check(test_scroll_offset() == 220, "scroll must not expose a projected offset")
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: true)
    view.flushReports()
    check(test_scroll_ends() == before, "layout and liftoff before deceleration cannot settle")
    view.scrollViewDidEndDecelerating(scroll)
    view.flushReports()
    view.scrollViewDidEndDecelerating(scroll)
    view.flushReports()
    check(test_scroll_ends() == before + 1, "one completion after momentum")
    view.scrollViewWillBeginDragging(scroll)
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    view.flushReports()
    check(test_scroll_ends() == before + 1, "no movement cannot settle")
    scroll.simulatedDrag = true
    move(310)
    view.scrollViewDidEndDecelerating(scroll)
    view.flushReports()
    check(test_scroll_ends() == before + 1, "a new drag interrupted deceleration")
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    view.flushReports()
    check(test_scroll_ends() == before + 2, "the new drag ended without momentum")
    move(400)
    check(test_scroll_ends() == before + 3, "one completion for a direct jump")
    scroll.requestedAnimation = true
    move(420)
    scroll.scrollRectToVisible(CGRect(x: 4, y: 430, width: 10, height: 20), animated: true)
    move(430)
    check(test_scroll_ends() == before + 3, "a visible reveal must not interrupt an animation")
    view.scrollViewDidEndScrollingAnimation(scroll)
    view.flushReports()
    check(test_scroll_ends() == before + 4, "an animation ends on the delegate callback")
    scroll.simulatedDrag = true
    move(500)
    view.resetRecycledScroll(2, scroll)
    scroll.simulatedDrag = false
    view.scrollViewDidEndDecelerating(scroll)
    view.flushReports()
    check(test_scroll_ends() == before + 4, "the replacement cannot inherit a completion")
    move(scroll.contentSize.height - scroll.bounds.height)
    let landed = test_scroll_ends()
    scroll.bounds.size.height += 100
    move(scroll.contentSize.height - scroll.bounds.height)
    check(test_scroll_ends() == landed, "clamping to a shorter range outside apply is not a jump")
    scroll.contentInset.top = 40
    view.scrollViewDidScroll(scroll)
    view.flushReports()
    check(test_scroll_ends() == landed, "inset adjustments outside apply cannot settle")
    scroll.contentSize.height += 500
    move(425)
    check(test_scroll_ends() == landed + 1, "a distinct jump after growth must finish")
    move(scroll.contentSize.height - scroll.bounds.height)
    view.scrollViewWillBeginDragging(scroll)
    scroll.simulatedDrag = true
    let held = test_scroll_ends()
    scroll.bounds.size.height += 80
    move(scroll.contentSize.height - scroll.bounds.height)
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    view.flushReports()
    let stationary = test_scroll_ends() == held

    let jumps = test_scroll_ends()
    scroll.contentOffset.y = 210
    view.scrollViewDidScroll(scroll)
    scroll.requestedAnimation = true
    move(250)
    let firstJump = test_scroll_ends() == jumps + 1 && test_resting_offset() == 250
    move(290)
    view.scrollViewDidEndScrollingAnimation(scroll)
    view.flushReports()
    let lastJump = test_scroll_ends() == jumps + 2 && test_resting_offset() == 330
    check(stationary && firstJump && lastJump,
      "resize while tracking: \(stationary), jump before animation: \(firstJump), animation end: \(lastJump)")
    let changes = TestScroll(frame: window.bounds)
    let prefetch = TestScroll(frame: window.bounds)
    let originals = (view.views[3], view.views[4])
    for (id, scroller) in [(3, changes), (4, prefetch)] {
      scroller.tag = id
      scroller.contentSize = scroll.contentSize
      view.views[UInt32(id)] = scroller
      view.scrollViewWillBeginDragging(scroller)
    }
    for initial in [UIScrollView(frame: window.bounds), TestScroll(frame: window.bounds)] {
      initial.tag = 4
      initial.contentSize = scroll.contentSize
      view.reports.retire(4)
      view.views[4] = initial
      view.recordMountedScrollOrigins([4])
      initial.contentOffset.y = CGFloat(mainAxis(initial).maximum)
      view.scrollViewDidScroll(initial)
      check(view.reports.pending[4]?.view === initial,
        "the first reach-only jump must stay pending until the scene can retire it")
    }
    view.reports.retire(4)
    view.views[4] = prefetch
    view.scrollViewWillBeginDragging(prefetch)
    changes.simulatedDrag = true
    let start = test_changes()
    changes.contentOffset.y = 100
    view.scrollViewDidScroll(changes)
    let firstPending = test_changes() == start
    prefetch.contentOffset.y = 180
    view.scrollViewDidScroll(prefetch)
    let stillPending = test_changes() == start
    scroll.contentOffset.y = 340
    view.scrollViewDidScroll(scroll)
    view.scrollViewWillBeginDragging(scroll)
    let separateJump = test_changes() == start && test_scroll_ends() == jumps + 3
    changes.contentOffset.y = 200
    view.scrollViewDidScroll(changes)
    view.flushReports()
    check(firstPending && stillPending && separateJump && test_changes() == start + 1 && test_latest() == 200,
      "expected one authored offset at 200 despite prefetch, got \(test_changes() - start)")
    scroll.contentInset.top = 100
    move(64.0 / 3)
    let fractional = test_scroll_ends()
    scroll.contentInset.top = 0
    move(64.0 / 3)
    check(test_scroll_ends() == fractional, "removing an inset at a fractional origin cannot finish a scroll")
    move(64.0 / 3 + 0.25)
    check(test_scroll_ends() == fractional + 1, "a fractional jump must still finish")
    scroll.simulatedTrack = true
    move(130)
    scroll.simulatedTrack = false
    let trackedJump = test_scroll_ends() == fractional + 2
    view.scrollViewWillBeginDragging(scroll)
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    view.flushReports()
    check(trackedJump && test_scroll_ends() == fractional + 2,
      "a jump under a resting touch must finish before another gesture")
    let prior = test_scroll_ends()
    view.scrollViewWillBeginDragging(scroll)
    scroll.simulatedDrag = true
    scroll.contentOffset.y = 120
    view.scrollViewDidScroll(scroll)
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    let lifted = test_scroll_ends() == prior + 1 && test_resting_offset() == 120
    move(200)
    check(lifted && test_scroll_ends() == prior + 2 && test_resting_offset() == 200,
      "a direct jump before the run-loop wait cannot replace the lift position")
    scroll.contentOffset.y = 245
    view.scrollViewDidScroll(scroll)
    move(265)
    check(test_scroll_ends() == prior + 3 && test_resting_offset() == 265,
      "consecutive direct jumps without an end callback coalesce to the last offset")
    changes.simulatedDrag = false
    view.scrollViewDidEndDragging(changes, willDecelerate: false)
    view.flushReports()
    let firstChange = test_changes()
    changes.contentOffset.y = 245
    view.scrollViewDidScroll(changes)
    view.scrollViewWillBeginDragging(scroll)
    scroll.simulatedDrag = true
    scroll.contentOffset.y = 365
    view.scrollViewDidScroll(scroll)
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    check(test_changes() == firstChange + 1 && test_latest() == 245,
      "a change-only jump cannot wait behind another scroller's take")
    move(0)
    let atTop = test_scroll_ends()
    scroll.scrollRectToVisible(CGRect(x: 0, y: -120, width: 10, height: 20), animated: true)
    move(90)
    check(test_scroll_ends() == atTop + 1 && test_resting_offset() == 90,
      "an unreachable reveal must not strand the next jump")
    let beforeTop = test_scroll_ends()
    check(view.scrollViewShouldScrollToTop(scroll), "allow the status bar gesture")
    move(310)
    view.scrollViewWillBeginDragging(scroll)
    scroll.simulatedDrag = true
    move(295)
    scroll.simulatedDrag = false
    view.scrollViewDidEndDragging(scroll, willDecelerate: false)
    move(320)
    check(test_scroll_ends() == beforeTop + 2 && test_resting_offset() == 320,
      "an interrupted scroll to top cannot keep later jumps active")
    view.reports.retire(2)
    scroll.bounds.size = CGSize(width: 320, height: 600)
    scroll.contentSize = CGSize(width: 500, height: 450)
    scroll.contentOffset = CGPoint(x: 100, y: 0)
    view.scrollViewDidScroll(scroll)
    view.flushReports()
    let horizontal = test_scroll_ends()
    scroll.bounds.size = CGSize(width: 600, height: 320)
    scroll.contentOffset = .zero
    view.scrollViewDidScroll(scroll)
    view.flushReports()
    check(test_scroll_ends() == horizontal, "axis change settled a stationary view")
    move(80)
    check(test_scroll_ends() == horizontal + 1 && test_resting_offset() == 80,
      "a jump on the new axis must complete")
    scroll.contentSize.height = 2000
    view.reports.retire(2)
    scroll.bounds.size = CGSize(width: 320, height: 400)
    scroll.contentSize = CGSize(width: 320, height: 200)
    scroll.contentInset.top = 40
    move(0)
    let short = test_scroll_ends()
    scroll.contentSize.height = 800
    move(0)
    check(test_scroll_ends() == short && test_scroll_offset() == 40,
      "range expansion at raw zero cannot finish a scroll")
    move(15)
    check(test_scroll_ends() == short + 1 && test_resting_offset() == 55,
      "a real jump after range expansion must finish")
    func jumpToInsetStart() -> Bool {
      let count = test_scroll_ends()
      move(-40)
      move(-40)
      return test_scroll_ends() == count + 1 && test_resting_offset() == 0
    }
    view.reports.retire(2)
    view.resetRecycledScroll(8, scroll)
    view.adoptRecycledViews([(2, scroll, nil)])
    let recycledJump = jumpToInsetStart()
    test_renew_scroll()
    view.resetRenewedViews([2])
    let renewedJump = jumpToInsetStart()
    check(recycledJump && renewedJump,
      "first jump to inset start after adoption \(recycledJump) and renewal \(renewedJump)")
    for start: CGFloat in [0, -40] {
      view.reports.retire(2)
      let fresh = TestScroll(frame: window.bounds)
      fresh.contentSize = CGSize(width: 390, height: 3000)
      fresh.contentInset.top = 40
      fresh.contentOffset.y = start
      fresh.tag = 2
      view.views[2] = fresh
      view.recordMountedScrollOrigins([2])
      let first = test_scroll_ends()
      fresh.contentOffset.y = -40 - start
      view.scrollViewDidScroll(fresh)
      view.flushReports()
      view.scrollViewDidScroll(fresh)
      view.flushReports()
      check(test_scroll_ends() == first + 1 && test_resting_offset() == Double(-start),
        "a first jump from raw \(start) must finish once")
    }
    view.reports.retire(2)
    view.views[2] = scroll
    view.recordMountedScrollOrigins([2])
    let lastFrame = test_scroll_ends()
    scroll.requestedAnimation = true
    move(100)
    scroll.requestedAnimation = false
    scroll.contentOffset.y = 120
    view.scrollViewDidScroll(scroll)
    view.scrollViewDidEndScrollingAnimation(scroll)
    let atRest = test_scroll_ends() == lastFrame + 1 && test_resting_offset() == 160
    move(180)
    check(atRest && test_scroll_ends() == lastFrame + 2 && test_resting_offset() == 220,
      "an inactive final frame must settle before a jump in the same turn")
    let retiredEnds = test_scroll_ends()
    scroll.contentOffset.y = 390
    view.scrollViewDidScroll(scroll)
    check(view.reports.pending[2]?.completed == true, "missing jump before replacement")
    test_scene_commit_revision(3, 0, nil, 0)
    view.reports.applying = true
    view.scrollViewDidScroll(scroll)
    view.reports.applying = false
    view.flushReports()
    check(test_scroll_ends() == retiredEnds, "layout cannot inherit a jump after revision change")
    changes.simulatedDrag = true
    changes.contentOffset.y = 280
    view.scrollViewDidScroll(changes)
    test_scene_commit_revision(4, 0, nil, 0)
    changes.contentOffset.y = 290
    view.flushReports()
    check(test_change_revision() == 4 && test_latest() == 290,
      "read the held view again after a new scene replaces the measured one")
    let delivered = test_changes()
    changes.contentOffset.y = 320
    view.scrollViewDidScroll(changes)
    setNode(3, gen: 2, kind: .box, flags: SceneFlag.scrolls | SceneFlag.scrollChanges, frame: .zero, parent: 1)
    test_scene_commit_revision(5, 0, nil, 0)
    view.flushReports()
    check(test_changes() == delivered, "a recycled view cannot inherit an active offset")
    (view.views[3], view.views[4]) = originals
    checkDeferredRows(view, scroll)
    view.views[2] = saved
    #endif

    // 5. Dispose tears down RowRasterHost cleanly.
    view.dispose()
    check(RowRasterHost.attached(to: view) == nil, "SessionView.dispose must detach RowRasterHost")
    check(collectRasterHostViews(in: view).isEmpty, "dispose must remove all RasterRowHostView subviews")

    print("ROW_RASTER_HOST_SIM_TESTS_PASSED")
  }
}
"#;

struct SimulatorLease {
    udid: String,
    booted_by_us: bool,
}

impl Drop for SimulatorLease {
    fn drop(&mut self) {
        if self.booted_by_us {
            let _ = Command::new("xcrun")
                .args(["simctl", "shutdown", &self.udid])
                .output();
        }
    }
}

fn acquire_simulator() -> Option<SimulatorLease> {
    let out = Command::new("xcrun")
        .args(["simctl", "list", "devices", "available", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let devices = json.get("devices")?.as_object()?;
    let mut fallback_iphone: Option<String> = None;
    for (runtime, list) in devices {
        if !runtime.contains("iOS") {
            continue;
        }
        let Some(arr) = list.as_array() else {
            continue;
        };
        for dev in arr {
            if !dev
                .get("isAvailable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                continue;
            }
            let Some(udid) = dev.get("udid").and_then(|v| v.as_str()) else {
                continue;
            };
            let state = dev.get("state").and_then(|v| v.as_str()).unwrap_or("");
            let name = dev.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if state == "Booted" && name.contains("iPhone") {
                return Some(SimulatorLease {
                    udid: udid.to_owned(),
                    booted_by_us: false,
                });
            }
            if fallback_iphone.is_none() && name.contains("iPhone") {
                fallback_iphone = Some(udid.to_owned());
            }
        }
    }
    let udid = fallback_iphone?;
    let boot = Command::new("xcrun")
        .args(["simctl", "boot", &udid])
        .output()
        .ok()?;
    if !boot.status.success()
        && !String::from_utf8_lossy(&boot.stderr)
            .contains("Unable to boot device in current state: Booted")
    {
        return None;
    }
    let ready = Command::new("xcrun")
        .args(["simctl", "bootstatus", &udid, "-b"])
        .output()
        .ok()?;
    if !ready.status.success() {
        let _ = Command::new("xcrun")
            .args(["simctl", "shutdown", &udid])
            .output();
        return None;
    }
    Some(SimulatorLease {
        udid,
        booted_by_us: true,
    })
}

fn build_simulator_binary(dir: &Path, appearance: bool) -> Result<PathBuf> {
    let scene_swift = dir.join("Scene.swift");
    let links_swift = dir.join("Links.swift");
    let bridge_h = dir.join("Bridge.h");
    let app_swift_copy = dir.join("AppNoMain.swift");
    let stub_c = dir.join("Stub.c");
    let stub_o = dir.join("Stub.o");
    let harness_swift = dir.join("Harness.swift");
    let bin = dir.join(if appearance {
        "styled_rows"
    } else {
        "flat_rows"
    });

    fs::write(&scene_swift, exact_scene::SWIFT).map_err(|e| e.to_string())?;
    fs::write(dir.join("Scene.h"), exact_scene::C_HEADER).map_err(|e| e.to_string())?;
    fs::write(&links_swift, emit_list_links(true, appearance)).map_err(|e| e.to_string())?;
    fs::write(&bridge_h, "#include \"Session.h\"\n#include \"Clock.h\"\n")
        .map_err(|e| e.to_string())?;
    let app_src =
        fs::read_to_string(root().join("apple/swift/App.swift")).map_err(|e| e.to_string())?;
    fs::write(&app_swift_copy, app_src.replacen("@main\n", "", 1)).map_err(|e| e.to_string())?;
    fs::write(&stub_c, STUB_C).map_err(|e| e.to_string())?;
    fs::write(&harness_swift, HARNESS_SWIFT).map_err(|e| e.to_string())?;
    fs::write(dir.join("hello.plan"), b"stub").map_err(|e| e.to_string())?;

    let sdk_out = Command::new("xcrun")
        .args(["--sdk", "iphonesimulator", "--show-sdk-path"])
        .output()
        .map_err(|e| e.to_string())?;
    let sdk = String::from_utf8_lossy(&sdk_out.stdout).trim().to_owned();
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64-apple-ios16.0-simulator"
    } else {
        "x86_64-apple-ios16.0-simulator"
    };

    let cc = Command::new("xcrun")
        .args([
            "--sdk",
            "iphonesimulator",
            "clang",
            "-O2",
            "-isysroot",
            &sdk,
            "-target",
            arch,
            "-I",
        ])
        .arg(root().join("apple/include"))
        .arg("-I")
        .arg(dir)
        .args([
            "-c",
            stub_c.to_str().unwrap(),
            "-o",
            stub_o.to_str().unwrap(),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !cc.status.success() {
        return Err(format!("clang failed:\n{}", String::from_utf8_lossy(&cc.stderr)).into());
    }

    let mut sources = vec![
        scene_swift,
        links_swift,
        app_swift_copy,
        root().join("apple/swift/Applier.swift"),
        root().join("apple/swift/ApplierTake.swift"),
        root().join("apple/swift/ApplierApply.swift"),
        root().join("apple/swift/Snapshot.swift"),
        root().join("apple/scene/SceneReads.swift"),
        root().join("apple/swift/Reports.swift"),
        root().join("apple/swift/RowRecycle.swift"),
        root().join("apple/row-raster/RowRasterShelf.swift"),
        root().join("apple/row-raster/RowRasterPainter.swift"),
        root().join("apple/row-raster/RasterRowHostView.swift"),
        root().join("apple/row-raster/RowRasterHost.swift"),
        harness_swift,
    ];

    let mut swiftc = Command::new("xcrun");
    swiftc.args([
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-O",
        "-parse-as-library",
        "-swift-version",
        "5",
        "-sdk",
        &sdk,
        "-target",
        arch,
        "-D",
        "REPORTS",
        "-D",
        "SCROLL",
    ]);
    if appearance {
        sources.push(root().join("apple/swift/Style.swift"));
        swiftc.args(["-D", "APPEARANCE"]);
    }
    let swiftc = swiftc
        .arg("-I")
        .arg(root().join("apple/include"))
        .arg("-I")
        .arg(dir)
        .arg("-import-objc-header")
        .arg(&bridge_h)
        .arg("-module-cache-path")
        .arg(root().join("target/swift-cache"))
        .args(&sources)
        .arg(&stub_o)
        .args(["-o", bin.to_str().unwrap()])
        .output()
        .map_err(|e| e.to_string())?;
    if !swiftc.status.success() {
        return Err(format!(
            "swiftc failed:\n{}",
            String::from_utf8_lossy(&swiftc.stderr)
        )
        .into());
    }
    Ok(bin)
}

#[test]
fn row_raster_host_eligibility_swap_a11y_and_stale_restore_hold_on_simulator() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let flat = build_simulator_binary(tmp.path(), false)?;
    let styled = build_simulator_binary(tmp.path(), true)?;

    let Some(sim) = acquire_simulator() else {
        eprintln!(
            "no available iPhone Simulator runtime; verified iphonesimulator compilation only"
        );
        return Ok(());
    };
    for bin in [flat, styled] {
        let run = Command::new("xcrun")
            .args(["simctl", "spawn", &sim.udid, bin.to_str().unwrap()])
            .output()
            .map_err(|e| e.to_string())?;
        let stdout = String::from_utf8_lossy(&run.stdout);
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success(),
            "row_raster_host_sim failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stdout.contains("ROW_RASTER_HOST_SIM_TESTS_PASSED"),
            "missing pass sentinel:\n{stdout}"
        );
    }
    Ok(())
}
