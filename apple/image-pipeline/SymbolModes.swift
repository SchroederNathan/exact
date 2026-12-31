func symbolModes(
  _ style: ExactSceneImageStyle, _ tint: SymbolInk?, _ paint: SymbolConfig?, _ name: String,
  _ owner: AnyObject?
) -> SymbolConfig? {
  guard #available(iOS 26, macOS 26, tvOS 26, visionOS 26, *) else { return paint }
  let variable = style.symbol_rendering >> 5 & 3
  let color = style.symbol_rendering >> 7 & 3
  guard variable != 0 || color != 0 else { return paint }

  // A template tint applied after drawing would flatten the gradient.
  var config = paint
  if config == nil {
    #if canImport(UIKit)
      if color == 2 { config = .init(hierarchicalColor: tint ?? .tintColor) }
    #else
      if color == 2 {
        config = .init(hierarchicalColor: tint ?? .labelColor)
      } else if owner is SceneImageView {
        config = .preferringMonochrome()
      } else if let tint {
        config = .init(paletteColors: [tint])
      }
    #endif
  }
  if variable != 0 {
    let draw = variable == 2 && SymbolDrawingSupport.check(name, owner).draws
    let mode = SymbolConfig(variableValueMode: draw ? .draw : .color)
    config = config?.applying(mode) ?? mode
  }
  if color != 0 {
    let mode = SymbolConfig(colorRenderingMode: color == 2 ? .gradient : .flat)
    config = config?.applying(mode) ?? mode
  }
  return config
}

#if canImport(UIKit)
  func symbolIsTemplate(_ style: ExactSceneImageStyle?) -> Bool {
    guard let style else { return false }
    return style.symbol_rendering & 3 == 0 && style.symbol_rendering >> 7 & 3 != 2
  }
#else
  func symbolIsTemplate(_ paint: NSImage.SymbolConfiguration?) -> Bool {
    guard let paint else { return true }
    return paint == paint.applying(.preferringMonochrome())
  }
#endif

// A symbol without draw layers ignores the level in draw mode. Neither host exposes
// the layer metadata. Compare the two endpoints once per mounted symbol.
@available(iOS 26, macOS 26, tvOS 26, visionOS 26, *)
private final class SymbolDrawingSupport {
  let source: String
  let draws: Bool

  static func check(_ source: String, _ owner: AnyObject?) -> SymbolDrawingSupport {
    let key = Unmanaged.passUnretained(SymbolDrawingSupport.self as AnyObject).toOpaque()
    // Buttons and menu items share a session. A mounted image owns just one source.
    #if canImport(UIKit)
      if let session = owner as? SessionView {
        typealias Cache = NSCache<NSString, SymbolDrawingSupport>
        let cache: Cache
        if let existing = objc_getAssociatedObject(session, key) as? Cache {
          cache = existing
        } else {
          cache = Cache()
          cache.countLimit = 64
          objc_setAssociatedObject(session, key, cache, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        if let hit = cache.object(forKey: source as NSString) { return hit }
        let support = SymbolDrawingSupport(source)
        cache.setObject(support, forKey: source as NSString)
        return support
      }
    #endif
    if let owner, let last = objc_getAssociatedObject(owner, key) as? SymbolDrawingSupport,
      last.source == source
    {
      return last
    }
    let support = SymbolDrawingSupport(source)
    if let owner {
      objc_setAssociatedObject(owner, key, support, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    return support
  }

  init(_ source: String) {
    self.source = source
    let name = source.hasPrefix("sf/") ? String(source.dropFirst(3)) : source
    let config = SymbolConfig(pointSize: 16, weight: .regular)
      .applying(SymbolConfig(variableValueMode: .draw))
    func pixels(_ level: Double) -> Data? {
      #if canImport(UIKit)
        return symbolNamed(name) {
          UIImage(systemName: $0, variableValue: level, configuration: config)
        }?.pngData()
      #else
        return symbolNamed(name) {
          NSImage(systemSymbolName: $0, variableValue: level, accessibilityDescription: nil)
        }?.withSymbolConfiguration(config)?.tiffRepresentation
      #endif
    }
    draws = pixels(0) != pixels(1)
  }
}
