import CoreFoundation
import Foundation

@MainActor public class ExactModule { func destroy() {} }
public class AVAudioSession {}
struct CallContext {}
enum ModuleCallError: Error { case busy(resource: String) }
struct CallEvent: Sendable {
  let kind, id, displayName: String
  let video: Bool
  let token, registration: String
}

@main struct Probe {
  @MainActor static func expectBusy(_ module: ExactCallsModule) async throws {
    var other = module.callEvents(context: CallContext()).makeAsyncIterator()
    do {
      _ = try await other.next()
      fatalError("A second reader got the stream")
    } catch ModuleCallError.busy(let reason) {
      precondition(reason == "Only one window can read callEvents.")
    }
  }

  @MainActor static func main() async throws {
    let module = ExactCallsModule()
    precondition(module.receiver == nil)
    try await expectBusy(module)
    module.launch()
    let receiver = module.receiver!
    module.launch()
    precondition(module.receiver === receiver)
    let push = receiver.registry
    let kit = receiver.provider
    precondition(push.desiredPushTypes == [.voIP])
    receiver.pushRegistry(push, didUpdate: PKPushCredentials(token: Data([1, 255])), for: .voIP)
    let a = UUID()
    let b = UUID()
    for id in [a, b] {
      push.send(["id": id.uuidString, "displayName": "Caller", "video": true]) {}
    }
    precondition(kit.reports.map { $0.0 } == [a, b])
    precondition(kit.reports.allSatisfy { $0.1.hasVideo && $0.1.localizedCallerName == "Caller" })
    for report in kit.reports.reversed() { report.2(nil) }
    receiver.provider(kit, perform: CXAnswerCallAction(a))
    receiver.provider(kit, perform: CXEndCallAction(b))
    receiver.provider(kit, perform: CXEndCallAction(a))
    var stream = module.callEvents(context: CallContext()).makeAsyncIterator()
    let token = try await stream.next()
    precondition(token?.token == "01ff")
    try await expectBusy(module)
    for (kind, id) in [("incoming", a), ("incoming", b), ("answer", a), ("decline", b), ("end", a)]
    {
      let event = try await stream.next()
      precondition(event?.kind == kind && event?.id == id.uuidString)
    }
    func report(_ fields: [String: Any], rejected: Bool = false) async {
      let count = kit.reports.count
      await withCheckedContinuation { done in
        push.send(fields) { done.resume() }
        precondition(kit.reports.count == count + 1)
        kit.reports[count].2(rejected ? CancellationError() : nil)
      }
    }
    func failed(_ fields: [String: Any]) async {
      let count = kit.ended.count
      await report(fields)
      precondition(kit.ended.count == count + 1 && kit.ended.last == kit.reports.last!.0)
    }
    let id = a.uuidString.lowercased()
    let valid: [String: Any] = ["id": id, "displayName": "Caller", "video": false]
    for (key, value): (String, Any) in [("id", "wrong"), ("displayName", "  "), ("video", 1)] {
      var invalid = valid
      invalid[key] = value
      await failed(invalid)
    }
    await failed([:])
    for rejected in [true, false] {
      await report(valid, rejected: rejected)
      if !rejected {
        await failed(valid)
        precondition(kit.ended.last != a)
        receiver.providerDidReset(kit)
      }
      for kind in ["incoming", "end"] {
        let event = try await stream.next()
        precondition(event?.id == id && event?.kind == kind)
      }
    }
    receiver.pushRegistry(push, didInvalidatePushTokenFor: .voIP)

    let revoked = try await stream.next()
    precondition(revoked?.kind == "token" && revoked?.token == "")
    module.destroy()
    await failed(valid)
    let final = try await stream.next()
    precondition(final == nil && push.desiredPushTypes.isEmpty)
    try await checkCapacityAndCancellation()
    await checkWakeAndAudio()
    try await checkDelayedRefusal()
    try await checkLogin()
  }

  @MainActor static func checkLogin() async throws {
    let module = ExactCallsModule()
    module.launch()
    let receiver = module.receiver!
    let kit = receiver.provider
    var audio = [Bool]()
    var wakes = 0
    configureCallReceiver(
      module,
      open: { _ in
        wakes += 1
        precondition(kit.reports.count >= wakes)
        return true
      }, audio: { _, active in audio.append(active) })
    requireCallRegistration(module)
    func push(_ recipient: String?) async -> UUID {
      let id = UUID()
      var fields: [String: Any] = ["id": id.uuidString, "displayName": "Private", "video": true]
      fields["registration"] = recipient
      await withCheckedContinuation { done in
        receiver.registry.send(fields) { done.resume() }
        let report = kit.reports.last!
        guard report.1.localizedCallerName == nil && !report.1.hasVideo else {
          print("Caller shown before checking the login")
          exit(1)
        }
        report.2(nil)
      }
      return id
    }
    receiver.pushRegistry(
      receiver.registry, didUpdate: PKPushCredentials(token: Data([255])), for: .voIP)
    let old = await push("old")
    receiver.provider(kit, perform: CXAnswerCallAction(old))
    let valid = await push("login")
    receiver.provider(kit, perform: CXAnswerCallAction(valid))
    receiver.provider(kit, didActivate: AVAudioSession())
    precondition(wakes == 2 && kit.updates.isEmpty && audio.isEmpty)
    let first = ExactCallsModule()
    bindCallRegistration(module, reader: first, registration: "login", current: { "login" })
    precondition(kit.ended == [old] && kit.updates.map { $0.0 } == [valid])
    precondition(audio == [true])
    var events = first.callEvents(context: CallContext()).makeAsyncIterator()
    let incoming = try await events.next()
    precondition(incoming?.id == valid.uuidString && incoming?.kind == "incoming")
    for recipient in [nil, "", "old"] as [String?] {
      let id = await push(recipient)
      precondition(kit.ended.last == id)
    }
    // A delayed rejection must not end a retry under the next login.
    let retry = UUID()
    receiver.registry.send([
      "id": retry.uuidString, "displayName": "Private", "video": false, "registration": "login",
    ]) {}
    let rejected = kit.reports.last!.2
    receiver.provider(kit, perform: CXEndCallAction(retry))
    bindCallRegistration(module, reader: nil, registration: "", current: { "" })
    precondition(kit.ended.last == valid)
    do {
      _ = try await events.next()
      fatalError("The retired reader received an answer")
    } catch is CancellationError {}
    precondition(audio == [true, false])
    receiver.provider(kit, didDeactivate: AVAudioSession())
    precondition(audio == [true, false])
    first.destroy()
    let signedOut = await push("login")
    precondition(kit.ended.last == signedOut)
    let next = ExactCallsModule()
    var committed: String? = "new"
    bindCallRegistration(module, reader: next, registration: "new", current: { committed })
    var fresh: CallReceiver.Reader! = next.receiver!.subscribe()!
    let token = try await receiver.next(fresh)
    precondition(token?.token == "ff" && token?.registration == "new")
    await withCheckedContinuation { done in
      receiver.registry.send([
        "id": retry.uuidString, "displayName": "Retry", "video": false, "registration": "new",
      ]) { done.resume() }
      let duplicate = kit.reports.last!
      guard duplicate.0 != retry else {
        print("A retry reused the UUID of an outstanding CallKit report")
        exit(1)
      }
      rejected(CancellationError())
      duplicate.2(nil)
    }
    let stale = await push("login")
    precondition(kit.ended.last == stale)
    committed = nil
    let wrong = await push("login")
    let right = await push("new")
    guard !kit.ended.contains(wrong), !kit.ended.contains(right),
      !kit.updates.contains(where: { $0.0 == right })
    else {
      print("A busy lease decided a call")
      exit(1)
    }
    receiver.provider(kit, perform: CXEndCallAction(wrong))
    receiver.provider(kit, perform: CXAnswerCallAction(right))
    // The reader must suspend on this actor until the next pump verifies the login.
    Task { @MainActor in
      committed = "new"
      bindCallRegistration(module, reader: next, registration: "new", current: { committed })
      receiver.provider(kit, perform: CXEndCallAction(right))
    }
    for kind in ["incoming", "answer", "end"] {
      let event = try await receiver.next(fresh)
      guard event?.kind == kind && event?.id == right.uuidString else {
        print("A busy reader delivered another login's events")
        exit(1)
      }
    }
    let other = await push("new")
    let event = try await receiver.next(fresh)
    precondition(event?.id == other.uuidString && event?.kind == "incoming")
    receiver.provider(kit, perform: CXAnswerCallAction(other))
    receiver.provider(kit, didActivate: AVAudioSession())
    let delayed = UUID()
    await withCheckedContinuation { done in
      receiver.registry.send([
        "id": delayed.uuidString, "displayName": "Private", "video": true, "registration": "new",
      ]) { done.resume() }
      committed = ""
      kit.reports.last!.2(nil)
    }
    guard !kit.updates.contains(where: { $0.0 == delayed }),
      Set(kit.ended.suffix(2)) == [delayed, other]
    else {
      print("A delayed CallKit reply outlived the committed login")
      exit(1)
    }
    precondition(audio == [true, false, true, false])
    receiver.provider(kit, didDeactivate: AVAudioSession())
    precondition(audio == [true, false, true, false])
    fresh = nil
    committed = "new"
    let recovered = await push("new")
    precondition(kit.updates.last?.0 == recovered)
    var resumed = next.callEvents(context: CallContext()).makeAsyncIterator()
    let incomingAgain = try await resumed.next()
    precondition(incomingAgain?.id == recovered.uuidString && incomingAgain?.kind == "incoming")
    receiver.provider(kit, perform: CXEndCallAction(recovered))
    let decline = try await resumed.next()
    precondition(decline?.kind == "decline", "Replayed a consumed token on push recovery")
    committed = ""
    let failed = await push("new")
    precondition(kit.ended.contains(failed))
    receiver.pushRegistry(
      receiver.registry, didUpdate: PKPushCredentials(token: Data([0])), for: .voIP)
    committed = "new"
    receiver.pushRegistry(
      receiver.registry, didUpdate: PKPushCredentials(token: Data([1])), for: .voIP)
    let rotated = try await resumed.next()
    precondition(rotated?.token == "01" && rotated?.registration == "new")
    let following = await push("new")
    let incomingAfterRotation = try await resumed.next()
    precondition(incomingAfterRotation?.id == following.uuidString)
    receiver.pushRegistry(
      receiver.registry, didUpdate: PKPushCredentials(token: Data([2])), for: .voIP)
    committed = ""
    _ = await push("new")
    committed = "new"
    let retryCall = await push("new")
    receiver.provider(kit, perform: CXEndCallAction(retryCall))
    let incomingAfterRetry = try await resumed.next()
    let unread = try await resumed.next()
    precondition(incomingAfterRetry?.id == retryCall.uuidString)
    precondition(unread?.token == "02" && unread?.registration == "new")
    bindCallRegistration(module, reader: nil, registration: nil, current: { "" })
    let cold = await push("restored")
    precondition(kit.ended.last != cold)
    bindCallRegistration(module, reader: nil, registration: "", current: { "" })
    precondition(kit.ended.last == cold)
    let restored = ExactCallsModule()
    bindCallRegistration(
      module, reader: restored, registration: "restored", current: { "restored" })
    var last = restored.callEvents(context: CallContext()).makeAsyncIterator()
    let registration = try await last.next()
    precondition(registration?.kind == "token" && registration?.registration == "restored")
    let active = await push("restored")
    receiver.provider(kit, perform: CXAnswerCallAction(active))
    receiver.provider(kit, didActivate: AVAudioSession())
    module.destroy()
    receiver.provider(kit, didDeactivate: AVAudioSession())
    precondition(audio == [true, false, true, false, true, false], "Audio survived shutdown")
  }

  @MainActor static func checkDelayedRefusal() async throws {
    let module = ExactCallsModule()
    module.launch()
    let receiver = module.receiver!
    let kit = receiver.provider
    var refuse: (@MainActor () -> Void)?
    configureCallReceiver(
      module,
      open: { failed in
        refuse = failed
        return true
      }, audio: { _, _ in })
    for rejected in [false, true] {
      for early in [true, false] {
        let id = UUID()
        let count = kit.ended.count
        await withCheckedContinuation { done in
          receiver.registry.send(["id": id.uuidString, "displayName": "Caller", "video": false]) {
            done.resume()
          }
          receiver.provider(kit, perform: CXAnswerCallAction(id))
          if early { refuse!() }
          precondition(kit.ended.count == count)
          kit.reports.last!.2(rejected ? CancellationError() : nil)
        }
        if !early { refuse!() }
        precondition(kit.ended.count == count + (rejected ? 0 : 1))
        if !rejected { precondition(kit.ended.last == id) }
      }
    }
    // A retry can arrive after End while Answer still awaits the first read.
    let id = UUID()
    func send(_ spelling: String) async {
      await withCheckedContinuation { done in
        receiver.registry.send(["id": spelling, "displayName": "Office", "video": false]) {
          done.resume()
        }
        kit.reports.last!.2(nil)
      }
    }
    await send(id.uuidString)
    receiver.provider(kit, perform: CXAnswerCallAction(id))
    receiver.provider(kit, perform: CXEndCallAction(id))
    await send(id.uuidString.lowercased())
    precondition(kit.ended.last == kit.reports.last!.0 && kit.ended.last != id)
    refuse!()
    receiver.pushRegistry(receiver.registry, didInvalidatePushTokenFor: .voIP)
    var stream = module.callEvents(context: CallContext()).makeAsyncIterator()
    let token = try await stream.next()
    precondition(token?.kind == "token", "A refused session left queued actions")
    module.destroy()
  }

  @MainActor static func checkWakeAndAudio() async {
    let module = ExactCallsModule()
    module.launch()
    let receiver = module.receiver!
    let kit = receiver.provider
    var order = [Int]()
    var audio = [Bool]()
    configureCallReceiver(
      module,
      open: { _ in
        order.append(kit.reports.count)
        return order.count > 2
      }, audio: { _, active in audio.append(active) })
    for rejected in [false, true, false] {
      let id = UUID()
      await withCheckedContinuation { done in
        receiver.registry.send(["id": id.uuidString, "displayName": "Caller", "video": false]) {
          done.resume()
        }
        precondition(kit.ended.count == (order.count == 1 ? 0 : 1), "end before acceptance")
        kit.reports.last!.2(rejected ? CancellationError() : nil)
      }
      guard kit.ended == [kit.reports[0].0] else {
        print("Only the accepted call without a session should end as failed.")
        exit(1)
      }
    }
    precondition(order == [1, 2, 3])
    let session = AVAudioSession()
    receiver.provider(kit, didActivate: session)
    receiver.provider(kit, didDeactivate: session)
    module.destroy()
    receiver.provider(kit, didActivate: session)
    precondition(audio == [true, false])
  }

  @MainActor static func checkCapacityAndCancellation() async throws {
    let module = ExactCallsModule()
    module.launch()
    let receiver = module.receiver!
    let push = receiver.registry
    let kit = receiver.provider
    receiver.pushRegistry(push, didInvalidatePushTokenFor: .voIP)
    let (ready, signal) = AsyncStream<Void>.makeStream()
    let subscription = module.callEvents(context: CallContext())
    let reader = Task { @MainActor in
      var stream = subscription.makeAsyncIterator()
      let token = try await stream.next()
      precondition(token?.kind == "token")
      signal.finish()
      return try await stream.next()
    }
    for await _ in ready {}
    reader.cancel()
    let a = UUID()
    push.send(["id": a.uuidString, "displayName": "Caller", "video": false]) {}
    _ = await reader.result
    kit.reports[0].2(nil)
    for i in 0..<30 {
      receiver.pushRegistry(push, didUpdate: PKPushCredentials(token: Data([UInt8(i)])), for: .voIP)
    }
    await withCheckedContinuation { done in
      push.send(["id": UUID().uuidString, "displayName": "Other", "video": true]) { done.resume() }
      precondition(kit.reports.count == 2)
      kit.reports[1].2(nil)
    }
    precondition(kit.ended == [kit.reports[1].0])
    receiver.provider(kit, perform: CXAnswerCallAction(a))
    receiver.provider(kit, perform: CXEndCallAction(a))
    var stream = module.callEvents(context: CallContext()).makeAsyncIterator()
    withExtendedLifetime(subscription) {}
    let first = try await stream.next()
    precondition(first?.id == a.uuidString)
    for i in Array(0..<28) + [29] {
      let event = try await stream.next()
      precondition(event?.token == String(format: "%02x", i))
    }
    for kind in ["answer", "end"] {
      let event = try await stream.next()
      precondition(event?.kind == kind && event?.id == a.uuidString)
    }
  }
}
