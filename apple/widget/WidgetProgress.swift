import SwiftUI

/// Only a progress item keeps the dates and the two appearances of its tint.
final class WidgetProgress: Sendable {
  let fraction: Double
  let interval: ClosedRange<Date>?
  let countdown: Bool
  let accent: WidgetColour?

  init(_ session: UnsafeMutableRawPointer, _ node: UInt32, _ value: UInt32) {
    fraction = min(1, Double(value) / 1_000_000)
    var start = 0.0
    var end = 0.0
    var remaining = false
    if exact_widget_interval(session, node, &start, &end, &remaining) {
      let first = Date(timeIntervalSince1970: start / 1000)
      let last = Date(timeIntervalSince1970: end / 1000)
      interval = first < last ? first...last : nil
    } else {
      interval = nil
    }
    countdown = remaining
    var light: UInt32 = 0
    var dark: UInt32 = 0
    accent =
      exact_widget_accent(session, node, &light, &dark)
      ? WidgetColour(light: light, dark: dark) : nil
  }

  @MainActor @ViewBuilder func draw(_ item: WidgetItem) -> some View {
    let side = item.frame.width
    let circular =
      side > 0 && side == item.frame.height
      && item.paint?.radii.allSatisfy { $0.width == $0.height && $0.width >= side / 2 } == true
    if let interval {
      let timer = ProgressView(timerInterval: interval, countsDown: countdown) {
        EmptyView()
      } currentValueLabel: {
        EmptyView()
      }
      if circular {
        timer.progressViewStyle(.circular)
      } else {
        timer.progressViewStyle(.linear)
      }
    } else if circular {
      Gauge(value: fraction) { EmptyView() }
        .gaugeStyle(.accessoryCircularCapacity)
    } else {
      ProgressView(value: fraction)
    }
  }
}
