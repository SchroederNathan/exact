import ExactAppModules
import ExactModules
import UIKit

// The simulator process has no signed-in account or active scene. Keep the host's real
// request and reply channel and supply the presenter and the system's answers.
private final class Presenter: UIViewController {
  let host = ExactSDKHost()

  func retire() {
    host.close()
    Checks().that(Task.isCancelled, "retired task")
  }
}

extension ExactModuleContext {
  func simulate(
    _ call: CallContext,
    start: (UIViewController, ExactSDKReply<AgeRangeResult>) throws -> () -> Void
  ) async throws -> AgeRangeResult {
    let presenter = Presenter()
    let host = presenter.host
    host.begin(call) { true }
    host.bind(self, call, grants: ["device.age-range"])
    defer { host.close() }
    return try await withSDKResult(call, facility: "sheet") { try start(presenter, $0) }
  }
}

struct AgeRangeService {
  static let shared = Self()
  enum Error: Swift.Error {
    case invalidAccount, notAvailable, invalidRequest, declinedOnboarding, network
  }
  enum Feature {
    case declaredAgeRangeRequired, significantAppChangeRequiresParentalConsent,
      significantAppChangeRequiresAdultNotification
  }
  struct Range {
    let lowerBound: Int?
    let upperBound: Int?
  }
  enum Response {
    case sharing(Range)
    case declinedSharing
  }

  var isEligibleForAgeFeatures: Bool { get async throws { false } }
  var requiredRegulatoryFeatures: Set<Feature> {
    get async throws { [.declaredAgeRangeRequired, .significantAppChangeRequiresParentalConsent] }
  }

  func requestAgeRange(
    ageGates first: Int, _ second: Int?, _ third: Int?, in owner: UIViewController
  )
    async throws -> Response
  {
    switch (first, second, third) {
    case (13, 16, 18): return .sharing(.init(lowerBound: 15, upperBound: 17))
    case (13, 15, nil): return .sharing(.init(lowerBound: nil, upperBound: 12))
    case (18, nil, nil): return .sharing(.init(lowerBound: 18, upperBound: nil))
    case (14, nil, nil): return .declinedSharing
    case (15, nil, nil): throw Error.notAvailable
    case (16, nil, nil): throw Error.network
    case (17, nil, nil):
      await (owner as! Presenter).retire()
      return .sharing(.init(lowerBound: 17, upperBound: nil))
    default: fatalError("invalid gates reached the service")
    }
  }
}

@main struct AgeRangeProbe {
  @MainActor static func main() async throws {
    let checks = Checks()
    let module = ExactAgeRangeModule(context: ExactModuleContext())
    let eligibility = try await module.isEligibleForAgeFeatures(context: context(), args: .init())
    let rules = try await module.requiredRegulatoryFeatures(context: context(), args: .init())
    checks.that(eligibility.status == .available && eligibility.eligible == false, "eligibility")
    checks.that(
      rules.status == .available && rules.declaredAgeRangeRequired == true
        && rules.significantAppChangeRequiresParentalConsent == true
        && rules.significantAppChangeRequiresAdultNotification == false, "requirements")
    func ask(_ ages: [Int64]) async throws -> AgeRangeResult {
      try await module.requestAgeRange(context: context(gesture: true), args: .init(ageGates: ages))
    }
    for invalid: [Int64] in [[], [-1], [151], [16, 15], [13, 14], [12, 14, 16, 18]] {
      checks.that(try await ask(invalid).status == .invalidRequest, "invalid gates")
    }
    for (ages, low, high): ([Int64], Int64?, Int64?) in [
      ([13, 16, 18], 15, 17), ([13, 15], nil, 12), ([18], 18, nil),
    ] {
      checks.that(
        try await ask(ages) == .init(status: .shared, lowerBound: low, upperBound: high), "bounds")
    }
    for (age, status): (Int64, AgeRangeStatus) in [
      (14, .declined), (15, .unavailable), (16, .failed),
    ] {
      checks.that(
        try await ask([age]) == .init(status: status, lowerBound: nil, upperBound: nil), "no bounds"
      )
    }
    do {
      _ = try await ask([17])
      checks.that(false, "late answer")
    } catch ModuleCallError.cancelled {}
    checks.finish()
  }
}
