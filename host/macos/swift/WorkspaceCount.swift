extension MacDataTable {
  struct Accessory: Equatable {
    var digits: String?
    var filled = false
    var label = ""

    @MainActor mutating func take(_ id: UInt32, _ text: String, _ snapshot: Snapshot) -> Bool {
      let site: ExactSceneSite? = snapshot.row(id, .site)
      guard let site, site.grouped_edges & (1 << 11) != 0, site.grouped_edges & 256 == 0 else {
        return false
      }
      if let paint: ExactScenePaint = snapshot.row(id, .paint) {
        filled = paint.background_light | paint.background_dark != 0
      }
      digits = text
      return true
    }

    mutating func detail(_ parts: [String], _ title: String) -> String {
      label = title
      if let digits, title == (parts + [digits]).joined(separator: " ") {
        label = parts.first ?? ""
      }
      return MacDataTable.details(parts, label)
    }
  }

  // The title cell keeps the full accessible name. Only its drawing splits the two runs.
  func tableView(_ tableView: NSTableView, dataCellFor tableColumn: NSTableColumn?, row: Int)
    -> NSCell?
  {
    guard tableColumn?.identifier.rawValue == "Title", rows.indices.contains(row),
      rows[row].accessory.digits != nil
    else { return tableColumn?.dataCell as? NSCell }
    let cell = CountCell(textCell: rows[row].title)
    cell.accessory = rows[row].accessory
    return cell
  }

  final class CountCell: NSTextFieldCell {
    var accessory: Accessory?

    override func drawInterior(withFrame frame: NSRect, in view: NSView) {
      guard let accessory, let count = accessory.digits else {
        return super.drawInterior(withFrame: frame, in: view)
      }
      let font = font ?? NSFont.systemFont(ofSize: NSFont.systemFontSize)
      let selected = backgroundStyle == .emphasized
      let ink = selected ? NSColor.alternateSelectedControlTextColor : NSColor.secondaryLabelColor
      let digits = NSAttributedString(
        string: count,
        attributes: [
          .font: NSFont.monospacedDigitSystemFont(ofSize: font.pointSize, weight: .regular),
          .foregroundColor: accessory.filled ? NSColor.white : ink,
        ])
      let rtl = view.userInterfaceLayoutDirection == .rightToLeft
      let height = min(frame.height, ceil(digits.size().height) + 2)
      let width = ceil(digits.size().width)
      let (end, start) = frame.insetBy(dx: 2, dy: 0).divided(
        atDistance: accessory.filled ? max(height, width + 10) : width,
        from: rtl ? .minXEdge : .maxXEdge)
      if accessory.filled {
        let pill = end.insetBy(dx: 0, dy: (end.height - height) / 2)
        NSColor.systemRed.setFill()
        NSBezierPath(roundedRect: pill, xRadius: height / 2, yRadius: height / 2).fill()
      }
      digits.draw(at: NSPoint(x: end.midX - width / 2, y: end.midY - digits.size().height / 2))
      let paragraph = NSMutableParagraphStyle()
      paragraph.lineBreakMode = .byTruncatingTail
      paragraph.alignment = rtl ? .right : .left
      let label = NSAttributedString(
        string: accessory.label,
        attributes: [
          .font: font, .paragraphStyle: paragraph,
          .foregroundColor: selected
            ? NSColor.alternateSelectedControlTextColor : NSColor.labelColor,
        ])
      let titleHeight = label.size().height
      label.draw(
        in: NSRect(
          x: start.minX + (rtl ? 6 : 0), y: start.midY - titleHeight / 2,
          width: max(0, start.width - 6), height: titleHeight))
    }
  }
}
