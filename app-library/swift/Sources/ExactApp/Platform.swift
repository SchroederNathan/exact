// Native host main-thread handles for Swift app code (LLP 1279 step 5c).
//
// `PlatformHandles` is `~Copyable` so borrowed host handles cannot be copied out of the
// `Platform.mainThread` closure.

import CExactLibrary
import os

#if canImport(UIKit)
  import UIKit
#endif
#if canImport(AppKit)
  import AppKit
#endif

public enum PlatformKind: Sendable, Equatable {
  case hostless
  case ios
  case macos
  case android
  case windows
  case linux
  case web
  case watchos

  internal init(raw: UInt32) {
    switch Int32(raw) {
    case Int32(EXACT_PLATFORM_IOS): self = .ios
    case Int32(EXACT_PLATFORM_MACOS): self = .macos
    case Int32(EXACT_PLATFORM_ANDROID): self = .android
    case Int32(EXACT_PLATFORM_WINDOWS): self = .windows
    case Int32(EXACT_PLATFORM_LINUX): self = .linux
    case Int32(EXACT_PLATFORM_WEB): self = .web
    case Int32(EXACT_PLATFORM_WATCHOS): self = .watchos
    default: self = .hostless
    }
  }
}

/// Borrowed host handles valid strictly while the `Platform.mainThread` closure runs.
public struct PlatformHandles: ~Copyable {
  private let raw: exact_platform_handles

  internal init(raw: exact_platform_handles) {
    self.raw = raw
  }

  public var kind: PlatformKind {
    PlatformKind(raw: raw.platform_kind)
  }

  public var rawIOSWindowScene: UnsafeMutableRawPointer? { raw.ios_window_scene }
  public var rawIOSWindow: UnsafeMutableRawPointer? { raw.ios_window }
  public var rawIOSViewController: UnsafeMutableRawPointer? { raw.ios_view_controller }
  public var rawMacOSWindow: UnsafeMutableRawPointer? { raw.macos_window }
  public var rawWindowsHWND: UnsafeMutableRawPointer? { raw.windows_hwnd }
  public var rawLinuxGtkWindow: UnsafeMutableRawPointer? { raw.linux_gtk_window }
  public var rawAndroidApplication: UnsafeMutableRawPointer? { raw.android_application }
  public var rawAndroidActivity: UnsafeMutableRawPointer? { raw.android_activity }
  public var rawJavaVM: UnsafeMutableRawPointer? { raw.java_vm }
  public var rawClassLoader: UnsafeMutableRawPointer? { raw.class_loader }

  #if canImport(UIKit) && !os(watchOS)
    public var windowScene: UIWindowScene? {
      raw.ios_window_scene.map { Unmanaged<UIWindowScene>.fromOpaque($0).takeUnretainedValue() }
    }

    public var window: UIWindow? {
      raw.ios_window.map { Unmanaged<UIWindow>.fromOpaque($0).takeUnretainedValue() }
    }

    public var viewController: UIViewController? {
      raw.ios_view_controller.map {
        Unmanaged<UIViewController>.fromOpaque($0).takeUnretainedValue()
      }
    }
  #endif

  #if canImport(AppKit) && !targetEnvironment(macCatalyst)
    public var window: NSWindow? {
      raw.macos_window.map { Unmanaged<NSWindow>.fromOpaque($0).takeUnretainedValue() }
    }
  #endif
}

/// Owns an `exact_main_closure` until `buildOutput` transfers ownership into a work batch.
internal final class PendingMainClosure: @unchecked Sendable {
  private var raw: exact_main_closure?

  init(_ raw: exact_main_closure) {
    self.raw = raw
  }

  func takeBytes() -> [UInt8] {
    guard let closure = raw else { return [] }
    raw = nil
    return withUnsafeBytes(of: closure) { Array($0) }
  }

  deinit {
    if let closure = raw, let dropFn = closure.drop_ctx {
      dropFn(closure.user_data)
    }
  }
}

private final class SwiftMainJob: @unchecked Sendable {
  private let body: @Sendable (borrowing PlatformHandles) -> Void

  init(_ body: @escaping @Sendable (borrowing PlatformHandles) -> Void) {
    self.body = body
  }

  func run(_ handles: exact_platform_handles) {
    let borrowed = PlatformHandles(raw: handles)
    body(borrowed)
  }
}

private let swiftMainRunTrampoline: exact_main_fn = { userData, handlesPtr in
  guard let userData else { return }
  let job = Unmanaged<SwiftMainJob>.fromOpaque(userData).takeRetainedValue()
  if let handlesPtr {
    job.run(handlesPtr.pointee)
  }
}

private let swiftMainDropTrampoline: exact_main_drop_fn = { userData in
  guard let userData else { return }
  Unmanaged<SwiftMainJob>.fromOpaque(userData).release()
}

/// Access to the native host's own UI/main-thread handles.
public enum Platform {
  /// Runs `body` on the host's main thread, lending `PlatformHandles` for the duration of the
  /// closure, and returns its result.
  public static func mainThread<R: Sendable>(
    _ body: @escaping @Sendable (borrowing PlatformHandles) throws -> R
  ) async throws -> R {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Platform.mainThread must run on the library's turn thread")
    }
    let resultBox = OSAllocatedUnfairLock<Result<R, any Error>?>(initialState: nil)
    let job = SwiftMainJob { handles in
      let outcome: Result<R, any Error>
      do {
        outcome = .success(try body(handles))
      } catch {
        outcome = .failure(error)
      }
      resultBox.withLock { $0 = outcome }
    }
    let raw = exact_main_closure(
      run: swiftMainRunTrampoline,
      drop_ctx: swiftMainDropTrampoline,
      user_data: Unmanaged.passRetained(job).toOpaque()
    )
    try await runtime.platformMain(PendingMainClosure(raw))
    guard let outcome = resultBox.withLock({ $0 }) else {
      throw ExactError.code("E_CANCELLED", "mainThread closure did not complete")
    }
    return try outcome.get()
  }
}
