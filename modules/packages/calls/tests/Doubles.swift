import Foundation

protocol PKPushRegistryDelegate: AnyObject {}
protocol CXProviderDelegate: AnyObject {}
enum PKPushType { case voIP }
struct PKPushPayload { let dictionaryPayload: [String: Any] }
struct PKPushCredentials { let token: Data }
class PKPushRegistry {
  init(queue: DispatchQueue) {}
  weak var delegate: CallReceiver?
  var desiredPushTypes = Set<PKPushType>()
  @MainActor func send(_ fields: [String: Any], _ done: @escaping () -> Void) {
    delegate!.pushRegistry(
      self, didReceiveIncomingPushWith: PKPushPayload(dictionaryPayload: ["exact-call": fields]),
      for: .voIP, completion: done)
  }
}
class CXProviderConfiguration {
  var supportsVideo = false
  var maximumCallGroups = 1
}
struct CXHandle {
  enum Kind { case generic }
  let type: Kind
  let value: String
}
class CXCallUpdate {
  var localizedCallerName: String?
  var remoteHandle: CXHandle?
  var hasVideo = false
}
class CXProvider {
  enum Reason { case failed }
  init(configuration: CXProviderConfiguration) {}
  func setDelegate(_ receiver: CallReceiver, queue: DispatchQueue) {}
  var reports = [(UUID, CXCallUpdate, (Error?) -> Void)]()
  var ended = [UUID]()
  var updates = [(UUID, CXCallUpdate)]()
  func reportCall(with id: UUID, updated update: CXCallUpdate) { updates.append((id, update)) }
  func reportNewIncomingCall(
    with id: UUID, update: CXCallUpdate, completion: @escaping (Error?) -> Void
  ) {
    reports.append((id, update, completion))
  }
  func reportCall(with id: UUID, endedAt: Date?, reason: Reason) { ended.append(id) }
  func invalidate() {}
}
class CXAnswerCallAction {
  let callUUID: UUID
  init(_ id: UUID) { callUUID = id }
  func fulfill() {}
  func fail() { fatalError() }
}
class CXEndCallAction: CXAnswerCallAction {}
