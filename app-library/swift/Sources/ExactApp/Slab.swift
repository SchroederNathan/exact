// Zero-copy IBSL v1 typed tables (`Table<Row>`, `Rows<Row>`, `TableBuilder<Row>`,
// `TableEditor<Row>`) matching `app-library/slab/src/lib.rs` (LLP 1279 D1, D4).

import CExactLibrary

// Direct-function C ABI error codes (matching `app-library/sdk/src/slab.rs`).
public let exactErrPanic: Int32 = -1
public let exactErrInvalid: Int32 = -2
public let exactErrTable: Int32 = -3
public let exactErrUTF8: Int32 = -4

internal let slabMagic: UInt32 = 0x4C53_4249  // "IBSL"
internal let slabVersion: UInt32 = 1
internal let slabHeaderBytes = 64
internal let slabDirEntryBytes = 24
internal let slabFlagASCIIOnly: UInt32 = 1 << 0
internal let slabFlagStrOffsUTF16: UInt32 = 1 << 1
internal let slabFlagHasNullMask: UInt32 = 1 << 2
internal let slabMaxBytes: Int = 0xFFFF_FFF8

/// Validated IBSL v1 header section bounds.
public struct SlabHeader: Equatable, Sendable {
  public let rowCount: Int
  public let rowsOffset: Int
  public let poolOffset: Int
  public let poolEnd: Int
  public let flags: UInt32

  public static func open(
    _ bytes: UnsafeRawBufferPointer,
    schemaId: UInt64,
    rowStride: Int,
    hasNullMask: Bool
  ) -> SlabHeader? {
    openHeader(
      bytes,
      totalLength: bytes.count,
      schemaId: schemaId,
      rowStride: rowStride,
      hasNullMask: hasNullMask
    )
  }

  public static func openHeader(
    _ bytes: UnsafeRawBufferPointer,
    totalLength: Int,
    schemaId: UInt64,
    rowStride: Int,
    hasNullMask: Bool
  ) -> SlabHeader? {
    guard bytes.count >= slabHeaderBytes, totalLength >= slabHeaderBytes,
      let base = bytes.baseAddress
    else { return nil }
    let magic = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 0, as: UInt32.self))
    let version = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 4, as: UInt32.self))
    guard magic == slabMagic && version == slabVersion else { return nil }
    let gotSchema = UInt64(littleEndian: base.loadUnaligned(fromByteOffset: 8, as: UInt64.self))
    guard gotSchema == schemaId else { return nil }
    let rowCount = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 24, as: UInt32.self)))
    let stride = Int(UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 28, as: UInt32.self)))
    let flags = UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 32, as: UInt32.self))
    guard stride == rowStride else { return nil }
    let allowedFlags = slabFlagASCIIOnly | slabFlagStrOffsUTF16 | slabFlagHasNullMask
    guard (flags & ~allowedFlags) == 0,
      (flags & slabFlagStrOffsUTF16) == 0,
      ((flags & slabFlagHasNullMask) != 0) == hasNullMask
    else { return nil }
    let dirOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 36, as: UInt32.self)))
    let rowsOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 40, as: UInt32.self)))
    let poolOffset = Int(
      UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 44, as: UInt32.self)))
    let poolLen = Int(UInt32(littleEndian: base.loadUnaligned(fromByteOffset: 48, as: UInt32.self)))
    let totalBytes = UInt64(littleEndian: base.loadUnaligned(fromByteOffset: 56, as: UInt64.self))
    let (dirBytes, o1) = rowCount.multipliedReportingOverflow(by: slabDirEntryBytes)
    guard !o1 else { return nil }
    let (expRows, o2) = slabHeaderBytes.addingReportingOverflow(dirBytes)
    guard !o2 else { return nil }
    let (rowsBytes, o3) = rowCount.multipliedReportingOverflow(by: stride)
    guard !o3 else { return nil }
    let (expPool, o4) = rowsOffset.addingReportingOverflow(rowsBytes)
    guard !o4 else { return nil }
    let (poolEnd, o5) = poolOffset.addingReportingOverflow(poolLen)
    guard !o5 else { return nil }
    guard dirOffset == slabHeaderBytes,
      rowsOffset == expRows,
      poolOffset == expPool,
      totalBytes == UInt64(totalLength),
      poolEnd <= totalLength
    else { return nil }
    return SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOffset,
      poolOffset: poolOffset,
      poolEnd: poolEnd,
      flags: flags
    )
  }
}

@inline(__always)
internal func align8(_ n: Int) -> Int {
  (n + 7) & ~7
}

internal func writeSlabHeader(
  to base: UnsafeMutableRawPointer,
  schemaId: UInt64,
  rowCount: UInt32,
  rowStride: UInt32,
  hasNullMask: Bool,
  asciiOnly: Bool,
  rowsOffset: UInt32,
  poolOffset: UInt32,
  poolLen: UInt32,
  totalBytes: UInt64
) {
  let flags: UInt32 = (asciiOnly ? slabFlagASCIIOnly : 0) | (hasNullMask ? slabFlagHasNullMask : 0)
  base.storeBytes(of: slabMagic.littleEndian, toByteOffset: 0, as: UInt32.self)
  base.storeBytes(of: slabVersion.littleEndian, toByteOffset: 4, as: UInt32.self)
  base.storeBytes(of: schemaId.littleEndian, toByteOffset: 8, as: UInt64.self)
  base.storeBytes(of: UInt64(1).littleEndian, toByteOffset: 16, as: UInt64.self)
  base.storeBytes(of: rowCount.littleEndian, toByteOffset: 24, as: UInt32.self)
  base.storeBytes(of: rowStride.littleEndian, toByteOffset: 28, as: UInt32.self)
  base.storeBytes(of: flags.littleEndian, toByteOffset: 32, as: UInt32.self)
  base.storeBytes(of: UInt32(slabHeaderBytes).littleEndian, toByteOffset: 36, as: UInt32.self)
  base.storeBytes(of: rowsOffset.littleEndian, toByteOffset: 40, as: UInt32.self)
  base.storeBytes(of: poolOffset.littleEndian, toByteOffset: 44, as: UInt32.self)
  base.storeBytes(of: poolLen.littleEndian, toByteOffset: 48, as: UInt32.self)
  base.storeBytes(of: UInt32(0), toByteOffset: 52, as: UInt32.self)
  base.storeBytes(of: totalBytes.littleEndian, toByteOffset: 56, as: UInt64.self)
}

/// Low-level IBSL v1 row column readers used by generated `ExactRow` conformances.
@inline(__always)
public func slabIsNull(_ rowBase: UnsafeRawPointer, column: Int) -> Bool {
  let mask = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: 0, as: UInt64.self))
  return (mask & (UInt64(1) << UInt64(column))) != 0
}

@inline(__always)
public func slabReadDouble(_ rowBase: UnsafeRawPointer, offset: Int) -> Double {
  let bits = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt64.self))
  return Double(bitPattern: bits)
}

@inline(__always)
public func slabReadBool(_ rowBase: UnsafeRawPointer, offset: Int) -> Bool {
  UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt32.self)) != 0
}

@inline(__always)
public func slabReadStringBytes(
  _ rowBase: UnsafeRawPointer,
  pool: UnsafeRawBufferPointer,
  offset: Int
) -> UnsafeBufferPointer<UInt8> {
  let start = Int(
    UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset, as: UInt32.self)))
  let length = Int(
    UInt32(littleEndian: rowBase.loadUnaligned(fromByteOffset: offset + 4, as: UInt32.self)))
  guard length > 0, start >= 0, start + length <= pool.count, let base = pool.baseAddress else {
    return UnsafeBufferPointer(start: nil, count: 0)
  }
  return UnsafeBufferPointer(
    start: base.advanced(by: start).assumingMemoryBound(to: UInt8.self),
    count: length
  )
}

@inline(__always)
public func slabReadString(
  _ rowBase: UnsafeRawPointer,
  pool: UnsafeRawBufferPointer,
  offset: Int
) -> String {
  let bytes = slabReadStringBytes(rowBase, pool: pool, offset: offset)
  guard bytes.count > 0 else { return "" }
  return String(decoding: bytes, as: UTF8.self)
}

/// Sink passed to `ExactRow.writeRow(into:)` when encoding rows into IBSL v1.
public struct SlabRowWriter {
  internal enum PoolTarget {
    case direct(
      base: UnsafeMutableRawPointer,
      capacity: Int,
      len: UnsafeMutablePointer<Int>,
      asciiOnly: UnsafeMutablePointer<Bool>
    )
    case array(
      bytes: UnsafeMutablePointer<[UInt8]>,
      asciiOnly: UnsafeMutablePointer<Bool>
    )
  }

  private let rowBase: UnsafeMutableRawPointer
  private let pool: PoolTarget

  internal init(
    rowBase: UnsafeMutableRawPointer,
    rowStride: Int,
    pool: PoolTarget
  ) {
    self.rowBase = rowBase
    self.pool = pool
    rowBase.initializeMemory(as: UInt8.self, repeating: 0, count: rowStride)
  }

  public mutating func setNull(column: Int) {
    let cur = UInt64(littleEndian: rowBase.loadUnaligned(fromByteOffset: 0, as: UInt64.self))
    let next = cur | (UInt64(1) << UInt64(column))
    rowBase.storeBytes(of: next.littleEndian, toByteOffset: 0, as: UInt64.self)
  }

  public mutating func writeDouble(_ value: Double, offset: Int) throws {
    guard value.isFinite else {
      throw ExactError.code("E_TABLE", "table number column must be finite")
    }
    rowBase.storeBytes(of: value.bitPattern.littleEndian, toByteOffset: offset, as: UInt64.self)
  }

  public mutating func writeBool(_ value: Bool, offset: Int) {
    let raw: UInt32 = value ? 1 : 0
    rowBase.storeBytes(of: raw.littleEndian, toByteOffset: offset, as: UInt32.self)
  }

  public mutating func writeString(_ value: String, offset: Int) throws {
    let utf8 = value.utf8
    let len = utf8.count
    let start: Int
    switch pool {
    case .direct(let base, let capacity, let lenPtr, let asciiPtr):
      let cur = lenPtr.pointee
      guard cur + len <= capacity else {
        throw ExactError.code("E_TABLE", "table string pool overflow")
      }
      start = cur
      let dst = base.advanced(by: start).assumingMemoryBound(to: UInt8.self)
      var i = 0
      var ascii = asciiPtr.pointee
      for b in utf8 {
        if b >= 0x80 { ascii = false }
        dst[i] = b
        i += 1
      }
      asciiPtr.pointee = ascii
      lenPtr.pointee = cur + len
    case .array(let bytesPtr, let asciiPtr):
      let cur = bytesPtr.pointee.count
      guard UInt32(exactly: cur + len) != nil else {
        throw ExactError.code("E_TABLE", "table string pool exceeds 4 GiB")
      }
      start = cur
      var ascii = asciiPtr.pointee
      bytesPtr.pointee.reserveCapacity(cur + len)
      for b in utf8 {
        if b >= 0x80 { ascii = false }
        bytesPtr.pointee.append(b)
      }
      asciiPtr.pointee = ascii
    }
    rowBase.storeBytes(of: UInt32(start).littleEndian, toByteOffset: offset, as: UInt32.self)
    rowBase.storeBytes(of: UInt32(len).littleEndian, toByteOffset: offset + 4, as: UInt32.self)
  }
}

/// Generated for every flat Contract record in `ExactTypes`.
public protocol ExactRow: Sendable {
  associatedtype RowRef

  static var contractName: String { get }
  static var schemaId: UInt64 { get }
  static var rowStride: Int { get }
  static var hasNullMask: Bool { get }

  static func readRow(rowBase: UnsafeRawPointer, pool: UnsafeRawBufferPointer) -> RowRef
  static func toOwned(_ row: RowRef) -> Self
  var utf8ByteCount: Int { get }
  func writeRow(into writer: inout SlabRowWriter) throws
}

/// Reference-counted 8-byte-aligned owned IBSL v1 byte image.
///
/// Handed to Exact with zero copies via `EXACT_ANSWER_VIEW` (or direct return `exact_view`), and
/// freed from any thread when Exact invokes `exactDropViewCallback`.
public final class SlabBox: @unchecked Sendable {
  internal var pointer: UnsafeMutableRawPointer
  internal var capacity: Int
  public internal(set) var length: Int
  internal var header: SlabHeader

  internal init(capacity: Int, length: Int, header: SlabHeader) {
    let alloc = max(align8(capacity), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    raw.initializeMemory(as: UInt8.self, repeating: 0, count: alloc)
    self.pointer = raw
    self.capacity = alloc
    self.length = length
    self.header = header
  }

  internal init(copying bytes: [UInt8]) {
    let alloc = max(align8(bytes.count), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    raw.initializeMemory(as: UInt8.self, repeating: 0, count: alloc)
    if !bytes.isEmpty {
      bytes.withUnsafeBytes { src in
        if let base = src.baseAddress {
          raw.copyMemory(from: base, byteCount: bytes.count)
        }
      }
    }
    self.pointer = raw
    self.capacity = alloc
    self.length = bytes.count
    self.header = SlabHeader(rowCount: 0, rowsOffset: 0, poolOffset: 0, poolEnd: 0, flags: 0)
  }

  internal init(copying slice: UnsafeRawBufferPointer, header: SlabHeader) {
    let alloc = max(align8(slice.count), 8)
    let raw = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    raw.initializeMemory(as: UInt8.self, repeating: 0, count: alloc)
    if !slice.isEmpty, let base = slice.baseAddress {
      raw.copyMemory(from: base, byteCount: slice.count)
    }
    self.pointer = raw
    self.capacity = alloc
    self.length = slice.count
    self.header = header
  }

  internal func grow(to newCapacity: Int) {
    let alloc = max(align8(newCapacity), 8)
    guard alloc > capacity else { return }
    let next = UnsafeMutableRawPointer.allocate(byteCount: alloc, alignment: 8)
    next.copyMemory(from: pointer, byteCount: length)
    next.advanced(by: length).initializeMemory(as: UInt8.self, repeating: 0, count: alloc - length)
    pointer.deallocate()
    pointer = next
    capacity = alloc
  }

  public var data: UnsafePointer<UInt8> {
    UnsafePointer(pointer.assumingMemoryBound(to: UInt8.self))
  }

  public var rawBuffer: UnsafeRawBufferPointer {
    UnsafeRawBufferPointer(start: pointer, count: length)
  }

  deinit {
    pointer.deallocate()
  }
}

/// Reference-counted holder for an Exact-owned IBSL v1 table handle.
///
/// Acquires an auto-keep entry on the library's `SharedState`; if dropped in the same turn, zero
/// `EXACT_KEEP`/`EXACT_RELEASE` traffic occurs. If still live at turn end, `buildOutput()` emits
/// `EXACT_KEEP`, and `deinit` schedules `EXACT_RELEASE`.
public final class ExactHoldBox: @unchecked Sendable {
  private let shared: SharedState
  internal let handle: UInt64
  internal let data: UnsafePointer<UInt8>?
  internal let length: Int
  internal let header: SlabHeader

  internal init(shared: SharedState, handle: UInt64, bytes: exact_bytes, header: SlabHeader) {
    self.shared = shared
    self.handle = handle
    self.data = bytes.data
    self.length = bytes.length
    self.header = header
  }

  var rawBuffer: UnsafeRawBufferPointer {
    length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: data, count: length)
  }

  deinit {
    shared.releaseAutoHold(handle: handle)
  }
}

/// Zero-copy read-only random-access view over an IBSL v1 table (used in direct calls and `Table`).
public struct Rows<Row: ExactRow>: RandomAccessCollection {
  private let rowsBase: UnsafeRawPointer?
  private let pool: UnsafeRawBufferPointer
  public let count: Int

  internal init(bytes: UnsafeRawBufferPointer, header: SlabHeader) {
    self.count = header.rowCount
    if header.rowCount > 0, let base = bytes.baseAddress {
      self.rowsBase = base.advanced(by: header.rowsOffset)
    } else {
      self.rowsBase = nil
    }
    let poolLen = header.poolEnd - header.poolOffset
    if poolLen > 0, let base = bytes.baseAddress {
      self.pool = UnsafeRawBufferPointer(start: base.advanced(by: header.poolOffset), count: poolLen)
    } else {
      self.pool = UnsafeRawBufferPointer(start: nil, count: 0)
    }
  }

  /// Opens a direct-call `exact_view` in O(1) without copying.
  public static func openDirect(_ view: exact_view) -> Rows<Row>? {
    guard view.bytes.length >= slabHeaderBytes, let data = view.bytes.data else { return nil }
    let buf = UnsafeRawBufferPointer(start: data, count: view.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else { return nil }
    return Rows(bytes: buf, header: header)
  }

  public var startIndex: Int { 0 }
  public var endIndex: Int { count }
  public var isEmpty: Bool { count == 0 }

  public subscript(index: Int) -> Row.RowRef {
    precondition(index >= 0 && index < count, "row index \(index) out of range 0..<\(count)")
    let rowBase = rowsBase!.advanced(by: index * Row.rowStride)
    return Row.readRow(rowBase: rowBase, pool: pool)
  }

  public func get(_ index: Int) -> Row.RowRef? {
    guard index >= 0 && index < count else { return nil }
    return self[index]
  }

  public func toArray() -> [Row] {
    var result: [Row] = []
    result.reserveCapacity(count)
    for row in self {
      result.append(Row.toOwned(row))
    }
    return result
  }
}

/// An immutable, reference-counted IBSL v1 table of flat Contract `Row` records (LLP 1279 D4).
///
/// `Table<Row>` is `Sendable`: copying shares the underlying buffer with zero row copies. It can be
/// read in place (`for row in table`, `table[i]`, `table.get(i)`), stored on `App`, held across
/// `await` or threads, edited copy-on-write via `table.edit()`, and returned from sources or direct
/// functions without copying.
public struct Table<Row: ExactRow>: @unchecked Sendable, RandomAccessCollection {
  private var ownedBox: SlabBox?
  private var exactHold: ExactHoldBox?

  internal init(slabBox: SlabBox) {
    self.ownedBox = slabBox
    self.exactHold = nil
  }

  internal init(exactHold: ExactHoldBox) {
    self.ownedBox = nil
    self.exactHold = exactHold
  }

  /// Creates an empty table with zero rows.
  public init() {
    let header = SlabHeader(
      rowCount: 0,
      rowsOffset: slabHeaderBytes,
      poolOffset: slabHeaderBytes,
      poolEnd: slabHeaderBytes,
      flags: slabFlagASCIIOnly | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    let box = SlabBox(capacity: slabHeaderBytes, length: slabHeaderBytes, header: header)
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: 0,
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: true,
      rowsOffset: UInt32(slabHeaderBytes),
      poolOffset: UInt32(slabHeaderBytes),
      poolLen: 0,
      totalBytes: UInt64(slabHeaderBytes)
    )
    self.init(slabBox: box)
  }

  /// Builds a table from an array of rows in a single 8-byte-aligned allocation.
  public init(_ rows: [Row]) throws {
    if rows.isEmpty {
      self.init()
      return
    }
    let rowCount = rows.count
    guard UInt32(exactly: rowCount) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    var poolCap = 0
    for row in rows {
      let (next, overflow) = poolCap.addingReportingOverflow(row.utf8ByteCount)
      guard !overflow else {
        throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
      }
      poolCap = next
    }
    guard UInt32(exactly: poolCap) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    let (dirBytes, o1) = rowCount.multipliedReportingOverflow(by: slabDirEntryBytes)
    guard !o1 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let rowsOff = align8(slabHeaderBytes + dirBytes)
    let (rowsBytes, o2) = rowCount.multipliedReportingOverflow(by: Row.rowStride)
    guard !o2 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let poolOff = align8(rowsOff + rowsBytes)
    let (rawTotal, o3) = poolOff.addingReportingOverflow(poolCap)
    guard !o3 else { throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit") }
    let total = align8(rawTotal)
    guard total <= slabMaxBytes, UInt32(exactly: rowsOff) != nil, UInt32(exactly: poolOff) != nil
    else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }

    let placeholderHeader = SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOff,
      poolOffset: poolOff,
      poolEnd: poolOff,
      flags: 0
    )
    let box = SlabBox(capacity: total, length: total, header: placeholderHeader)
    for r in 0..<rowCount {
      box.pointer.storeBytes(
        of: UInt64(1).littleEndian,
        toByteOffset: slabHeaderBytes + r * slabDirEntryBytes + 8,
        as: UInt64.self
      )
    }

    var poolLen = 0
    var asciiOnly = true
    let poolBase = box.pointer.advanced(by: poolOff)
    try withUnsafeMutablePointer(to: &poolLen) { lenPtr in
      try withUnsafeMutablePointer(to: &asciiOnly) { asciiPtr in
        for (r, row) in rows.enumerated() {
          let rowPtr = box.pointer.advanced(by: rowsOff + r * Row.rowStride)
          var writer = SlabRowWriter(
            rowBase: rowPtr,
            rowStride: Row.rowStride,
            pool: .direct(base: poolBase, capacity: poolCap, len: lenPtr, asciiOnly: asciiPtr)
          )
          try row.writeRow(into: &writer)
        }
      }
    }
    let finalTotal = align8(poolOff + poolLen)
    box.length = finalTotal
    box.header = SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOff,
      poolOffset: poolOff,
      poolEnd: poolOff + poolLen,
      flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(rowsOff),
      poolOffset: UInt32(poolOff),
      poolLen: UInt32(poolLen),
      totalBytes: UInt64(finalTotal)
    )
    self.init(slabBox: box)
  }

  public static func builder() -> TableBuilder<Row> {
    TableBuilder()
  }

  public static func withCapacity(_ capacity: Int) -> TableBuilder<Row> {
    TableBuilder(capacity: capacity)
  }

  /// Opens a raw incoming turn table as a typed `Table<Row>`, automatically keeping it if live
  /// past the current turn.
  public static func fromRaw(_ raw: RawTable) throws -> Table<Row> {
    guard let runtime = currentRuntimeOnTurnThread(),
      runtime.opening == raw.opening,
      runtime.turn == raw.turn
    else {
      throw TableError(description: "this table was good for an earlier turn; keep it")
    }
    let buf =
      raw.bytes.length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: raw.bytes.data, count: raw.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else {
      throw ExactError.code("E_TABLE", "table schema or framing does not match \(Row.contractName)")
    }
    runtime.shared.acquireAutoHold(handle: raw.handle)
    let hold = ExactHoldBox(
      shared: runtime.shared,
      handle: raw.handle,
      bytes: raw.bytes,
      header: header
    )
    return Table(exactHold: hold)
  }

  /// Opens an owned `Table<Row>` parameter inside a direct function (O(1) retain when `view.handle`
  /// belongs to this library; single copy when created by JavaScript).
  public static func fromDirect(_ view: exact_view) -> Table<Row>? {
    guard view.bytes.length >= slabHeaderBytes, let data = view.bytes.data else { return nil }
    let buf = UnsafeRawBufferPointer(start: data, count: view.bytes.length)
    guard
      let header = SlabHeader.open(
        buf,
        schemaId: Row.schemaId,
        rowStride: Row.rowStride,
        hasNullMask: Row.hasNullMask
      )
    else { return nil }
    if view.handle != 0, let rawPtr = UnsafeRawPointer(bitPattern: UInt(view.handle)) {
      let box = Unmanaged<SlabBox>.fromOpaque(rawPtr).takeUnretainedValue()
      guard box.length == view.bytes.length && box.data == view.bytes.data else { return nil }
      return Table(slabBox: box)
    }
    return Table(slabBox: SlabBox(copying: buf, header: header))
  }

  /// Transfers one retained `SlabBox` view to Exact for direct-function return (`drop_view` frees).
  public func intoDirectView() -> exact_view {
    let box: SlabBox
    if let owned = ownedBox {
      box = owned
    } else {
      let hold = exactHold!
      box = SlabBox(copying: hold.rawBuffer, header: hold.header)
    }
    let handle = UInt64(UInt(bitPattern: Unmanaged.passRetained(box).toOpaque()))
    return exact_view(handle: handle, bytes: exact_bytes(data: box.data, length: box.length))
  }

  /// Converts this table into an outgoing source answer value (zero copy for both owned and Exact).
  public func intoValue() -> Value {
    if let box = ownedBox {
      return .slabBox(box)
    }
    return .exactHold(exactHold!)
  }

  internal var header: SlabHeader {
    if let box = ownedBox { return box.header }
    return exactHold!.header
  }

  internal var rawBuffer: UnsafeRawBufferPointer {
    if let box = ownedBox { return box.rawBuffer }
    return exactHold!.rawBuffer
  }

  public var startIndex: Int { 0 }
  public var endIndex: Int { header.rowCount }
  public var count: Int { header.rowCount }
  public var isEmpty: Bool { header.rowCount == 0 }
  public var byteCount: Int { rawBuffer.count }

  public var rows: Rows<Row> {
    Rows(bytes: rawBuffer, header: header)
  }

  public subscript(index: Int) -> Row.RowRef {
    rows[index]
  }

  public func get(_ index: Int) -> Row.RowRef? {
    rows.get(index)
  }

  public func toArray() -> [Row] {
    rows.toArray()
  }

  /// Copies the raw IBSL v1 slab bytes.
  public func copyBytes() -> [UInt8] {
    Array(rawBuffer)
  }

  /// Returns an editor for mutating rows; edits in place without copying when this `Table` holds
  /// the sole owned reference.
  public consuming func edit() -> TableEditor<Row> {
    if var owned = ownedBox {
      ownedBox = nil
      if isKnownUniquelyReferenced(&owned) {
        return TableEditor(box: owned, inPlace: true)
      }
      return TableEditor(
        box: SlabBox(copying: owned.rawBuffer, header: owned.header),
        inPlace: false
      )
    }
    let hold = exactHold!
    return TableEditor(
      box: SlabBox(copying: hold.rawBuffer, header: hold.header),
      inPlace: false
    )
  }
}

extension Table: ExactJSONEncodable where Row: ExactJSONEncodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeByte(0x5B)  // [
    for (index, row) in self.enumerated() {
      if index != 0 { writer.writeByte(0x2C) }
      try Row.toOwned(row).encodeJSON(into: &writer)
    }
    writer.writeByte(0x5D)  // ]
  }
}

extension Table: ExactJSONDecodable where Row: ExactJSONDecodable {
  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> Table<Row>
  {
    var builder = TableBuilder<Row>()
    try reader.readArray(path: &path) { _, r, p in
      let row = try Row.decodeJSON(from: &r, path: &p)
      try builder.push(row)
    }
    return builder.finish()
  }
}

/// Incrementally builds a typed IBSL v1 `Table<Row>` on any thread.
public struct TableBuilder<Row: ExactRow> {
  private var rowBytes: [UInt8] = []
  private var poolBytes: [UInt8] = []
  private var rowCount = 0
  private var asciiOnly = true

  public init(capacity: Int = 0) {
    if capacity > 0 {
      rowBytes.reserveCapacity(capacity * Row.rowStride)
    }
  }

  public var count: Int { rowCount }
  public var isEmpty: Bool { rowCount == 0 }

  public mutating func push(_ row: Row) throws {
    let nextCount = rowCount + 1
    guard UInt32(exactly: nextCount) != nil else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    let startOffset = rowBytes.count
    rowBytes.append(contentsOf: repeatElement(UInt8(0), count: Row.rowStride))
    do {
      try rowBytes.withUnsafeMutableBytes { buf in
        let rowPtr = buf.baseAddress!.advanced(by: startOffset)
        try withUnsafeMutablePointer(to: &self.poolBytes) { poolPtr in
          try withUnsafeMutablePointer(to: &self.asciiOnly) { asciiPtr in
            var writer = SlabRowWriter(
              rowBase: rowPtr,
              rowStride: Row.rowStride,
              pool: .array(bytes: poolPtr, asciiOnly: asciiPtr)
            )
            try row.writeRow(into: &writer)
          }
        }
      }
    } catch {
      rowBytes.removeSubrange(startOffset..<rowBytes.count)
      throw error
    }
    rowCount = nextCount
  }

  public mutating func finish() -> Table<Row> {
    if rowCount == 0 {
      return Table<Row>()
    }
    let rowsOff = align8(slabHeaderBytes + rowCount * slabDirEntryBytes)
    let poolOff = align8(rowsOff + rowBytes.count)
    let total = align8(poolOff + poolBytes.count)
    let header = SlabHeader(
      rowCount: rowCount,
      rowsOffset: rowsOff,
      poolOffset: poolOff,
      poolEnd: poolOff + poolBytes.count,
      flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    let box = SlabBox(capacity: total, length: total, header: header)
    for r in 0..<rowCount {
      box.pointer.storeBytes(
        of: UInt64(1).littleEndian,
        toByteOffset: slabHeaderBytes + r * slabDirEntryBytes + 8,
        as: UInt64.self
      )
    }
    rowBytes.withUnsafeBytes { src in
      if let base = src.baseAddress, !rowBytes.isEmpty {
        box.pointer.advanced(by: rowsOff).copyMemory(from: base, byteCount: rowBytes.count)
      }
    }
    poolBytes.withUnsafeBytes { src in
      if let base = src.baseAddress, !poolBytes.isEmpty {
        box.pointer.advanced(by: poolOff).copyMemory(from: base, byteCount: poolBytes.count)
      }
    }
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(rowsOff),
      poolOffset: UInt32(poolOff),
      poolLen: UInt32(poolBytes.count),
      totalBytes: UInt64(total)
    )
    rowBytes.removeAll(keepingCapacity: false)
    poolBytes.removeAll(keepingCapacity: false)
    rowCount = 0
    asciiOnly = true
    return Table(slabBox: box)
  }
}

/// Copy-on-write editor for an existing `Table<Row>`. Mutates in place when sole owner.
public struct TableEditor<Row: ExactRow> {
  private var box: SlabBox
  private var asciiOnly: Bool
  /// Whether this editor took sole ownership of the backing slab without copying.
  public let editedInPlace: Bool

  internal init(box: SlabBox, inPlace: Bool) {
    self.box = box
    self.asciiOnly = (box.header.flags & slabFlagASCIIOnly) != 0
    self.editedInPlace = inPlace
  }

  public var count: Int { box.header.rowCount }
  public var isEmpty: Bool { box.header.rowCount == 0 }

  public mutating func set(_ index: Int, _ row: Row) throws {
    guard index >= 0 && index < box.header.rowCount else {
      throw ExactError.code("E_TABLE", "row index \(index) out of range")
    }
    if !isKnownUniquelyReferenced(&box) {
      box = SlabBox(copying: box.rawBuffer, header: box.header)
    }
    let header = box.header
    var poolLen = header.poolEnd - header.poolOffset
    let neededEnd = align8(header.poolOffset + poolLen + row.utf8ByteCount)
    guard neededEnd <= slabMaxBytes else {
      throw ExactError.code("E_TABLE", "table exceeds 4 GiB IBSL v1 format limit")
    }
    if neededEnd > box.capacity {
      box.grow(to: max(neededEnd, box.capacity * 2))
    }
    let rowPtr = box.pointer.advanced(by: header.rowsOffset + index * Row.rowStride)
    let poolBase = box.pointer.advanced(by: header.poolOffset)
    let poolCapacity = box.capacity - header.poolOffset
    try withUnsafeMutablePointer(to: &poolLen) { lenPtr in
      try withUnsafeMutablePointer(to: &self.asciiOnly) { asciiPtr in
        var writer = SlabRowWriter(
          rowBase: rowPtr,
          rowStride: Row.rowStride,
          pool: .direct(base: poolBase, capacity: poolCapacity, len: lenPtr, asciiOnly: asciiPtr)
        )
        try row.writeRow(into: &writer)
      }
    }
    let newTotal = align8(header.poolOffset + poolLen)
    if newTotal > box.length {
      // Zero padding tail after new pool end.
      let tailStart = header.poolOffset + poolLen
      if newTotal > tailStart {
        box.pointer.advanced(by: tailStart).initializeMemory(
          as: UInt8.self, repeating: 0, count: newTotal - tailStart)
      }
    }
    box.length = newTotal
    box.header = SlabHeader(
      rowCount: header.rowCount,
      rowsOffset: header.rowsOffset,
      poolOffset: header.poolOffset,
      poolEnd: header.poolOffset + poolLen,
      flags: (asciiOnly ? slabFlagASCIIOnly : 0) | (Row.hasNullMask ? slabFlagHasNullMask : 0)
    )
    writeSlabHeader(
      to: box.pointer,
      schemaId: Row.schemaId,
      rowCount: UInt32(header.rowCount),
      rowStride: UInt32(Row.rowStride),
      hasNullMask: Row.hasNullMask,
      asciiOnly: asciiOnly,
      rowsOffset: UInt32(header.rowsOffset),
      poolOffset: UInt32(header.poolOffset),
      poolLen: UInt32(poolLen),
      totalBytes: UInt64(newTotal)
    )
  }

  public func finish() -> Table<Row> {
    Table(slabBox: box)
  }
}

/// Validates and decodes an `exact_bytes` direct-function string argument.
public func readDirectString(_ bytes: exact_bytes) -> String? {
  if bytes.length == 0 { return "" }
  guard let data = bytes.data else { return nil }
  return decodeValidUTF8(UnsafeRawBufferPointer(start: data, count: bytes.length))
}
