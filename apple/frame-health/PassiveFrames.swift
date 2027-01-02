#if os(macOS) || (os(iOS) && !targetEnvironment(macCatalyst))
  import QuartzCore
  #if os(macOS)
    import AppKit
  #else
    import UIKit
  #endif

  /// Passive commit measurements for one window. The first read starts the interval.
  /// Reading or keeping an interval open never schedules an update.
  @MainActor public enum ExactFrameHealth {
    #if os(macOS)
      /// Call directly from a Swift provider to select AppKit timing. Each sample covers
      /// the outer revision through commit, excluding subsequent layout and drawing.
      public static func readAndReset(in window: NSWindow) -> ExactFrameRollup {
        read(window, hz: refreshRate(window))
      }

      /// Discard the interval and stop collecting until the next read.
      public static func stop(in window: NSWindow) { remove(window) }

      @_spi(FrameHealth) public static func record(
        in window: NSWindow, started: Double, finished: Double
      ) {
        guard let observer = existing(in: window) else { return }
        let hz = refreshRate(window)
        let elapsed = finished - started
        observer.counter.commit(elapsed: elapsed, overrun: elapsed - 1 / Double(hz), hz: hz)
        observer.counter.observerSeconds += CACurrentMediaTime() - finished
      }

      private static func refreshRate(_ window: NSWindow) -> Int {
        let hz = window.screen?.maximumFramesPerSecond ?? 60
        return hz > 0 ? hz : 60
      }
    #else
      @available(iOS 18, *)
      public static func readAndReset(in window: UIWindow) -> ExactFrameRollup {
        read(window, hz: refreshRate(window)) { observer in
          let link = UIUpdateLink(view: window)
          observer.link = link
          link.observeCommits { [weak observer, weak window] finish, info, lowLatency in
            guard let observer, let window else { return }
            let hz = refreshRate(window)
            let model = info.modelTime
            observer.counter.commit(
              elapsed: finish - model, overrun: finish - info.completionDeadlineTime, hz: hz,
              update: model, replacing: lowLatency)
            observer.counter.observerSeconds += CACurrentMediaTime() - finish
          }
        }
      }

      /// Discard the interval and stop observing until the next read.
      @available(iOS 18, *)
      public static func stop(in window: UIWindow) {
        (existing(in: window)?.link as? UIUpdateLink)?.isEnabled = false
        remove(window)
      }

      private static func refreshRate(_ window: UIWindow) -> Int {
        let hz = window.windowScene?.screen.maximumFramesPerSecond ?? 60
        return hz > 0 ? hz : 60
      }
    #endif

    private static func existing(in window: NSObject) -> Observer? {
      objc_getAssociatedObject(window, Observer.key) as? Observer
    }

    private static func remove(_ window: NSObject) {
      objc_setAssociatedObject(window, Observer.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }

    private static func read(
      _ window: NSObject, hz: Int, start: (Observer) -> Void = { _ in }
    ) -> ExactFrameRollup {
      let now = CACurrentMediaTime()
      if let observer = existing(in: window) {
        return observer.counter.readAndReset(at: now, idleHz: hz)
      }
      let observer = Observer(now: now)
      objc_setAssociatedObject(window, Observer.key, observer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      let initial = observer.counter.readAndReset(at: now, idleHz: hz)
      start(observer)
      return initial
    }

    @MainActor private final class Observer {
      static let key = unsafeBitCast(Observer.self, to: UnsafeRawPointer.self)
      var counter: FrameRollupCounter
      #if os(iOS)
        var link: AnyObject?

        isolated deinit {
          if #available(iOS 18, *) { (link as? UIUpdateLink)?.isEnabled = false }
        }
      #endif

      init(now: Double) { counter = FrameRollupCounter(started: now) }
    }
  }
#endif
