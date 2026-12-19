import UIKit

private func refreshUnpublishedPadding(_: some UIView) {}
@MainActor @inline(__always)
private func applyKeyboardLayout(_: some UIView, enabled: Bool, _ layout: () -> Void) { layout() }

// Keep the same ordering for a normal frame and a keyboard-driven layout.
@MainActor func observeLayoutFrame(
  _ action: @escaping (CFRunLoopObserver?) -> Void
) -> CFRunLoopObserver? {
  CFRunLoopObserverCreateWithHandler(
    nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 1_500_000
  ) { observer, _ in action(observer) }
}

@MainActor @inline(__always)
private func observePendingFrame(
  _ view: some UIView, _ action: @escaping (CFRunLoopObserver?, Bool) -> Void
) -> CFRunLoopObserver? {
  observeLayoutFrame { action($0, false) }
}

@inline(__always) private func collectingKeyboardLayout(_: some UIView) -> Bool { false }

// A terminal blur may resize the keyboard synchronously. Retire this
// observer first so that the resize can publish the next frame.
@MainActor func releaseLayoutFrame(
  _ view: SessionView, _ observer: CFRunLoopObserver?, afterFrame: (() -> Void)?
) -> Bool {
  guard let observer, view.acknowledgement === observer else { return false }
  view.acknowledgement = nil
  afterFrame?()
  return true
}

extension SessionView {
  @inline(__always)
  func rearmWakeIfClock() {
    #if CLOCK
      wake.rearm(self)
    #endif
  }
  @discardableResult
  private func applyFieldCommands<T>(
    _ session: T, _ ack: ExactSceneAcknowledgement?,
    afterFrame: ((@escaping () -> Void) -> Void)? = nil
  ) -> Bool {
    false
  }
  private func applyAutofocus<T>(_ ids: T, owner: UnsafeMutableRawPointer) {}
  func fieldCompletionAcknowledged<T>(_ accepted: T) {}
  func fieldCompletionDidRun<T>(_ session: T) {}

  #if RESIDENT
    func takeOpening(_ attempt: OpenPresentation) {
      guard acknowledgement == nil else {
        attempt.finish(.refused("present the previous frame before opening a URL"))
        return
      }
      let earlierError = sessionError()
      if !earlierError.isEmpty { refuse(earlierError) }
      nextOpenFrame = attempt
      take()
    }
  #endif

  func take() {
    #if FIELD
      // A trait change can synchronously resize the keyboard during apply.
      // The acknowledgement will take that resize after the field value is current.
      guard !applyingFieldRevision else { return }
    #endif
    if collectingKeyboardLayout(self) { return }
    #if VIEWPORT && DEVELOPMENT
      operationWork["viewport-takes", default: 0] += 1
    #endif
    #if FIELD && DEVELOPMENT
      worked("publication-attempt", 0)
    #endif
    attachAcceptanceSuites()
    #if RESIDENT
      guard hostStarted else { return }
      // A closed session refuses the opening; a take held by an acknowledgement keeps it.
      if acknowledgement == nil, session == nil {
        nextOpenFrame?.finish(.refused(sessionError()))
        nextOpenFrame = nil
      }
    #endif
    guard acknowledgement == nil, let session = session else {
      drainHapticCommands(self)
      drainDeliveryChecks(self)
      drainClipboardWrites(self)
      rearmWakeIfClock()
      return
    }
    beginHatchBorrow(self)
    defer { endHatchBorrow(self) }
    #if RESIDENT
      let opening = nextOpenFrame
      nextOpenFrame = nil
      opening?.attempts += 1
    #endif
    fieldCompletionDidRun(session)
    _ = pumpIbexCarrier(self)
    rearmWakeIfClock()
    #if CANVAS
      let taken = exact_canvas_take(session)
    #else
      let taken = exact_session_take(session)
    #endif
    #if FIELD
      let queuedEdits = fieldEditsQueued(session)
    #endif
    drainHapticCommands(self)
    drainDeliveryChecks(self)
    drainClipboardWrites(self)
    syncScreenRequests(self)
    guard let raw = taken else {
      // A completed take consumes the resize even when it produces no rows.
      applyKeyboardLayout(self, enabled: false) {}
      let error = sessionError()
      completeModuleCommands(self, error.isEmpty)
      guard hatchSessionAlive(self, session) else { return }
      if !error.isEmpty { refuse(error) }
      #if RESIDENT
        #if CANVAS && IMAGES
          if let opening, error.isEmpty, exact_canvas_waiting_on_mount(session) {
            nextOpenFrame = opening
            exerciseDeferredCanvasOpen()
            return
          }
        #endif
        opening?.finish(error.isEmpty ? .presented : .refused(error))
      #endif
      if error.isEmpty {
        settleFoldDisplay(self)
        syncTestIdentifiers(session)
        guard hatchSessionAlive(self, session) else { return }
        // Equal padding can change which safe edge it pays for without moving a row.
        refreshUnpublishedPadding(self)
        drainWorldCommands()
      }
      #if FIELD
        settleFields(queuedEdits)
        if error.isEmpty { fieldCompletionInputsDrained(postedRuns) }
      #endif
      if error.isEmpty { applyFieldCommands(session, nil) }
      return
    }
    #if CANVAS
      let canvasFrame = CanvasFrame(raw)
      var revision = Revision(canvasFrame)
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      defer { CATransaction.commit() }
    #else
      var revision = Revision(raw)
    #endif
    seedCanvasRevision(&revision)
    #if !CANVAS
      let autofocus: [UInt32]
    #endif
    do {
      try loadVectorsIfNeeded()
      #if CANVAS
        if canvasFrame.drawingOnly, let snapshot {
          applyKeyboardLayout(self, enabled: false) {}
          guard exact_canvas_apply_drawing(session, snapshot.raw, revision.raw) else {
            throw NSError(domain: stringBytes { exact_snapshot_error(snapshot.raw, $0) }, code: 1)
          }
          publishShownInputs(snapshot, session)
        } else {
          try withHatchApply(self) { try apply(revision) }
        }
        guard hatchSessionAlive(self, session) else { return }
        canvasFrame.present(self, revision: revision.header.revision)
        failure?.removeFromSuperview()
        failure = nil
        notifyCanvasPublished()
      #else
        autofocus = try withHatchApply(self) { try apply(revision) }
        guard hatchSessionAlive(self, session) else { return }
        #if CAPTURED_SHOWN && !ALERTS && !HREFS && !FIELD_KEYS && !HOVER
          if let raw = exact_session_shown_identity(session) {
            snapshot?.authority = ShownAuthority(raw)
          }
        #endif
      #endif
      #if FIELD
        settleFields(queuedEdits)
      #endif
      guard hatchSessionAlive(self, session) else { return }
    } catch {
      guard hatchSessionAlive(self, session) else { return }
      notifyCanvasRefused(error)
      var ack = ExactSceneAcknowledgement(
        session: revision.header.session, revision: revision.header.revision,
        generation: revision.header.generation)
      #if CANVAS
        if revision.header.whole != 0 {
          var message = String(describing: error)
          if !settleCanvasPublication(session, &ack, refused: true) {
            message += "; " + sessionError()
          }
          #if DEVELOPMENT
            refusedChanges += 1
          #endif
          #if RESIDENT
            opening?.finish(.refused(message))
          #endif
          refuse(message)
          return
        }
      #endif
      #if RESIDENT
        if let opening {
          refusedChanges += 1
          let message = String(describing: error)
          #if CANVAS
            let retry = settleCanvasPublication(session, &ack, refused: true)
          #else
            let retry = revision.header.whole == 0 && exact_session_refuse(session, &ack)
          #endif
          if retry {
            nextOpenFrame = opening
            take()
          } else {
            opening.finish(.refused(message))
            refuse(message)
          }
          return
        }
      #endif
      completeModuleCommands(self, false)
      refuse(String(describing: error))
      #if DEVELOPMENT
        refusedChanges += 1
      #endif
      #if CANVAS
        if settleCanvasPublication(session, &ack, refused: true) { take() }
      #else
        if revision.header.whole == 0 && exact_session_refuse(session, &ack) { take() }
      #endif
      return
    }
    observeLaunchCommit(self, revision.header.revision)
    markDeliveryFirstPixel(self)
    syncTestIdentifiers(session)
    guard hatchSessionAlive(self, session) else { return }
    renewNearbyImagesHook(self)
    captureViewportFrame(revision.header.revision)
    // The acknowledgement is after this turn's layout and before another input turn.
    // A push can receive data and field commands while its bar moves. Acknowledge Back
    // once the outgoing bar items disappear, which can happen after didShow.
    acknowledgement = observePendingFrame(self) { [weak self] observer, keyboard in
      guard let self = self, let session = self.session, let snapshot = self.snapshot else {
        CFRunLoopObserverInvalidate(observer)
        return
      }
      guard self.acknowledgement === observer else { return }
      #if RESIDENT
        if keyboard && opening != nil { return }
      #endif
      beginHatchBorrow(self)
      defer { endHatchBorrow(self) }
      self.layoutIfNeeded()
      self.notifyLateScrollFrame()
      #if ALERTS
        if self.dialogues.moving { return }
      #endif
      #if NAVIGATION
        if self.barsMoving(ignoringPushes: true) { return }
        let takePushLayout = self.isPushing(self.pendingPushOwner)
        self.pendingPushOwner = nil
      #else
        let takePushLayout = false
      #endif
      guard hatchObserverAlive(self, session, snapshot, observer) else {
        CFRunLoopObserverInvalidate(observer)
        return
      }
      CFRunLoopObserverInvalidate(observer)
      let h = snapshot.header
      var ack = ExactSceneAcknowledgement(
        session: h.session, revision: h.revision, generation: h.generation)
      #if CANVAS
        let accepted = settleCanvasPublication(session, &ack, refused: false)
      #elseif DIALOG_COMMANDS
        #if RESIDENT
          let unselectedStart =
            self.dialogWitness != nil && !self.usesDialogCommands ? CACurrentMediaTime() : 0
          let accepted =
            self.usesDialogCommands
            ? self.dialogues.acknowledge(session, &ack)
            : exact_session_acknowledge(session, &ack)
          if accepted, !self.usesDialogCommands {
            if self.usesNativeDialogInvokers { self.dialogues.publishRetiredStack() }
            if let witness = self.dialogWitness {
              self.dialogues.readCommandWork(
                witness, ack.revision, calls: 0,
                micros: (CACurrentMediaTime() - unselectedStart) * 1_000_000)
            }
          }
        #else
          let accepted = self.dialogues.acknowledge(session, &ack)
        #endif
      #else
        let accepted = exact_session_acknowledge(session, &ack)
      #endif
      let refusal = accepted ? nil : self.sessionError()
      #if RESIDENT
        opening?.finish(refusal.map(OpenPresentation.End.refused) ?? .presented)
      #endif
      if let refusal { self.refuse(refusal) }
      // Placement precedes the turn's reveals, which supersede it (LLP 1172.002.001).
      if accepted { applyListPlacementsHook(self) }
      guard hatchObserverAlive(self, session, snapshot, observer) else { return }
      var blur: (() -> Void)?
      #if !CANVAS
        if accepted, !self.applyFieldCommands(session, ack, afterFrame: { blur = $0 }) {
          self.applyAutofocus(autofocus, owner: session)
        }
      #endif
      guard hatchObserverAlive(self, session, snapshot, observer),
        releaseLayoutFrame(self, observer, afterFrame: blur),
        hatchSessionAlive(self, session)
      else { return }
      if accepted {
        settleBarSelection(self, true)
        self.drainWorldCommands()
        sampleScrollGeometry(self)
        _ = sampleViewGeometry(self)
      }
      completeModuleCommands(self, accepted)
      self.fieldCompletionAcknowledged(accepted)
      #if DIALOG_COMMANDS
        let held = self.heldDialogPresses
        self.heldDialogPresses = []
        if accepted { held.forEach { $0() } }
      #endif
      if accepted { self.notifyCanvasImageMountAcknowledged() }
      // Place the measured destination before Core Animation commits this frame.
      let tookLayout = accepted && (takePushLayout || keyboard)
      if tookLayout { self.take() }
      DispatchQueue.main.async { [weak self] in
        #if CANVAS && IMAGES
          if accepted { self?.flushCanvasImageSizes() }
        #endif
        if !tookLayout { self?.take() }
        if let self {
          resumeImageLoadHost(self)
          reconcileRefreshHost(self, 0)
        }
        #if DEVELOPMENT
          if self?.presentationIsSettled == true { self?.afterPresentation?() }
        #endif
      }
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), acknowledgement, .commonModes)
  }

  @objc func press(_ control: UIControl) {
    guard let snapshot = snapshot,
      views[UInt32(clamping: control.tag)] === control,
      let n = snapshot.node(UInt32(control.tag)), !snapshot.inert(n.node),
      n.flags & SceneFlag.disabled == 0
    else { return }
    #if DIALOG_COMMANDS
      #if RESIDENT
        let waitsForDialogCommands = usesDialogCommands
      #else
        let waitsForDialogCommands = true
      #endif
      if waitsForDialogCommands && acknowledgement != nil {
        guard heldDialogPresses.count < 64 else {
          refuse("finish presenting the dialog before pressing again")
          return
        }
        let target = pressTarget(n.node, n.generation, in: snapshot)
        guard let shown = snapshot.shown(target) else { return }
        heldDialogPresses.append { [weak self, weak control] in
          guard let self, let control, control.window != nil else { return }
          if let front = self.dialogues.owner(), front !== self.dialogues.hostController() {
            guard let view = front.viewIfLoaded, control.isDescendant(of: view) else { return }
          }
          let captured = shown.target
          let node = self.snapshot.flatMap { snapshot -> UInt32? in
            guard let node = snapshot.node(captured.node), node.generation == captured.generation,
              !snapshot.inert(node.node), node.flags & SceneFlag.disabled == 0
            else { return nil }
            return node.node
          }
          self.dispatchPress(node, target: captured, shown: shown)
        }
        return
      }
    #endif
    dispatchPress(n.node, generation: n.generation, snapshot: snapshot)
  }

  private func pressTarget(_ node: UInt32, _ generation: UInt32, in snapshot: Snapshot)
    -> ExactSceneTarget
  {
    ExactSceneTarget(revision: snapshot.header.revision, node: node, generation: generation)
  }

  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {
    let target = pressTarget(node, generation, in: snapshot)
    dispatchPress(node, target: target, snapshot: snapshot)
  }

  private func dispatchPress(
    _ node: UInt32?, target: ExactSceneTarget, snapshot: Snapshot? = nil,
    shown: CapturedPress? = nil
  ) {
    if let node {
      if followHref(node) { return }
      #if ALERTS
        if dialogues.activate(node) { return }
      #endif
    }
    #if DEVELOPMENT
      pressSink?(target)
      #if RESIDENT
        hostWitness.delivered()
      #endif
    #endif
    #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
      if let input = shown ?? snapshot?.shown(target) { deliverPress(input) }
    #elseif !CAPTURED_SESSION
      guard let session = session else { return }
      var press = target
      guard exact_session_press(session, &press) else { return refuse(sessionError()) }
      runPosted(activation: true)
    #endif
  }

  #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
    typealias CapturedPress = ShownTarget

    func deliverPress(_ shown: ShownTarget) {
      guard let session else { return }
      var target = shown.target
      var queued = false
      let accepted = exact_session_press(session, &target, shown.authority.raw, &queued)
      if !accepted { refuse(sessionError()) }
      if queued { runPosted(shown: true, activation: true) }
    }
  #else
    typealias CapturedPress = Never
  #endif

  func runPosted(
    shown: Bool = false, activation: Bool = false, menu: UInt64 = 0,
    completion: ((Bool) -> Void)? = nil
  ) {
    #if FIELD || CAPTURED_SHOWN
      postedRuns += 1
    #endif
    let observeClose = listPostsClose()
    let refreshTurn = beginRefreshPostedTurnHook(self)
    DispatchQueue.main.async { [weak self] in
      guard let self = self, let session = self.session else {
        completion?(false)
        return
      }
      let ready = self.acknowledgement == nil
      // A run with no dispatched input can still publish work from a due timer.
      var publish = true
      #if CANVAS_FIELD_EVENTS
        let accepted =
          shown ? exact_session_run_shown(session, &publish) : exact_session_run(session)
        let delivered = accepted && publish
      #elseif CAPTURED_SHOWN
        var delivered = false
        // Resize, wake and scroll drain a prefix. Its callbacks must leave the suffix in place.
        let accepted: Bool
        if !exact_session_has_posted_run(session, self.postedRuns) {
          delivered = menu != 0 && exact_session_take_menu_delivery(session, menu)
          publish = false
          accepted = true
        } else if shown {
          accepted = exact_session_run_shown_with_delivery(session, &publish, &delivered)
        } else {
          accepted = exact_session_run(session)
          delivered = accepted
        }
      #else
        let accepted = exact_session_run(session)
        let delivered = accepted
      #endif
      if !accepted { self.refuse(self.sessionError()) }
      if delivered && activation { activateNativeModules(self) }
      let ibexDelivered = pumpIbexCarrier(self)
      self.worked("input-turn", 0)
      #if CAPTURED_SHOWN || CANVAS_FIELD_EVENTS
        self.fieldCompletionDidRun(session)
      #endif
      #if FIELD
        // A layout report can drain an edit without taking its revision.
        let needsTake = publish || ibexDelivered || !self.dirtyFields.isEmpty
      #else
        let needsTake = publish || ibexDelivered
      #endif
      if needsTake {
        self.take()
      } else {
        drainHapticCommands(self)
        drainDeliveryChecks(self)
        drainClipboardWrites(self)
        if ready && accepted { self.drainWorldCommands() }
      }
      if delivered && observeClose { self.recordListCloseWake() }
      self.drainWindowIntents()
      reconcileRefreshHost(self, refreshTurn)
      completion?(ready && delivered && self.session == session)
      #if FIELD || CAPTURED_SHOWN
        self.postedRuns -= 1
        #if FIELD && (CAPTURED_SHOWN || CANVAS_FIELD_EVENTS)
          if !needsTake { self.settleFields() }
          self.fieldCompletionInputsDrained(self.postedRuns)
        #endif
      #endif
      #if DEVELOPMENT
        if self.presentationIsSettled { self.afterPresentation?() }
      #endif
    }
  }
}

// Without `delivery.json` there is no first-pixel hook; `Links.swift`'s outranks this one.
private func markDeliveryFirstPixel(_: some UIView) {}
private func pumpIbexCarrier(_: some UIView) -> Bool { false }
private func drainDeliveryChecks(_: some UIView) {}
private func drainHapticCommands(_: some UIView) {}
@MainActor private func resumeImageLoadHost(_: some UIView) {}
@MainActor private func beginRefreshPostedTurnHook(_: some UIView) -> UInt64 { 0 }
@MainActor private func reconcileRefreshHost(_: some UIView, _: UInt64) {}
private func sampleScrollGeometry(_: some UIView) {}
private func renewNearbyImagesHook(_: some UIView) {}
private func applyListPlacementsHook(_: some UIView) {}

private func drainClipboardWrites(_: some UIView) {}

private func completeModuleCommands(_: some UIView, _: Bool) {}

private func activateNativeModules(_: some UIView) {}

@MainActor private func syncScreenRequests(_: some UIView) {}
private func sampleViewGeometry(_: some UIView) -> Bool { false }
@MainActor @inline(__always) func settleFoldDisplay<T: UIView>(_: T) {}
@inline(__always) private func beginHatchBorrow<T: UIView>(_: T) {}
@inline(__always) private func endHatchBorrow<T: UIView>(_: T) {}
@inline(__always) private func withHatchApply<T: UIView, R>(
  _: T, _ body: () throws -> R
) rethrows -> R { try body() }
@inline(__always) private func hatchSessionAlive<T: UIView>(
  _: T, _: UnsafeMutableRawPointer
) -> Bool { true }
@inline(__always) private func hatchObserverAlive<T: UIView>(
  _: T, _: UnsafeMutableRawPointer, _: Snapshot, _: CFRunLoopObserver?
) -> Bool { true }
