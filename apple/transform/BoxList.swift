import QuartzCore

/// The pivot is relative to the centre on UIKit and to the frame origin on AppKit.
struct MotionList: Equatable {
  var matrix: CGAffineTransform?
  private var tilt: CGPoint?
  var pivot = CGPoint.zero

  init(_ row: ExactSceneTransform? = nil, centre: CGPoint = .zero) {
    guard let row, row.has_list != 0 else { return }
    let (a, b, c, d, x, y) = row.matrix
    if row.has_list == 2 {
      tilt = CGPoint(x: CGFloat(a), y: CGFloat(b))
    } else {
      matrix = CGAffineTransform(
        a: CGFloat(a), b: CGFloat(b), c: CGFloat(c), d: CGFloat(d), tx: CGFloat(x), ty: CGFloat(y))
    }
    pivot = CGPoint(x: centre.x + CGFloat(row.pivot_x), y: centre.y + CGFloat(row.pivot_y))
  }

  var active: Bool { matrix != nil || tilt != nil }

  func applying(to base: CATransform3D, replacing list: MotionList) -> CATransform3D {
    let functions: CATransform3D
    if let m = list.matrix ?? matrix {
      functions = CATransform3DMakeAffineTransform(m)
    } else if let tilt {
      var camera = CATransform3DIdentity
      camera.m34 = -tilt.y
      functions = CATransform3DRotate(camera, tilt.x * .pi / 180, 0, 1, 0)
    } else {
      return base
    }
    let combined = CATransform3DConcat(functions, base)
    let pinned = CATransform3DTranslate(combined, -pivot.x, -pivot.y, 0)
    return CATransform3DConcat(pinned, CATransform3DMakeTranslation(pivot.x, pivot.y, 0))
  }

  init(sample s: [Float]) {
    let v = s.map(CGFloat.init)
    matrix = CGAffineTransform(a: v[1], b: v[2], c: v[3], d: v[4], tx: v[5], ty: v[6])
  }

  init(samples: [[Float]], progress: Double) {
    guard let last = samples.last else { return }
    let p = Float(progress)
    guard let i = samples.firstIndex(where: { $0[0] >= p }) else {
      self = MotionList(sample: last)
      return
    }
    let a = samples[max(0, i - 1)]
    let b = samples[i]
    let t = i == 0 ? 0 : (p - a[0]) / (b[0] - a[0])
    self = MotionList(sample: zip(a, b).map { $0 + ($1 - $0) * t })
  }
}

func boxListMatrix(_ row: ExactSceneTransform, _ base: CATransform3D) -> CATransform3D {
  MotionList(row).applying(to: base, replacing: MotionList())
}
