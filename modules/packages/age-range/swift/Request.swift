import DeclaredAgeRange
import ExactAppModules
import ExactModules
import UIKit

extension ExactAgeRangeModule {
  func requestAgeRange(context call: CallContext, args: ExactAgeRange_RequestAgeRangeArgs)
    async throws -> AgeRangeResult
  {
    let gates = args.ageGates
    guard (1...3).contains(gates.count), gates.allSatisfy({ (0...150).contains($0) }),
      zip(gates, gates.dropFirst()).allSatisfy({ $1 - $0 >= 2 })
    else { return .withoutBounds(.invalidRequest) }
    guard #available(iOS 26, *) else { return .withoutBounds(.unsupported) }
    return try await context.present(call) { presenter, reply in
      let task = Task {
        guard !Task.isCancelled else { return }
        let result = await request(gates, in: presenter)
        if !Task.isCancelled { reply.send(result) }
      }
      return { task.cancel() }
    }
  }
}

extension AgeRangeResult {
  fileprivate static func withoutBounds(_ status: AgeRangeStatus) -> Self {
    .init(status: status, lowerBound: nil, upperBound: nil)
  }
}

@available(iOS 26, *)
private func request(_ gates: [Int64], in presenter: UIViewController) async -> AgeRangeResult {
  do {
    let response = try await AgeRangeService.shared.requestAgeRange(
      ageGates: Int(gates[0]), gates.count > 1 ? Int(gates[1]) : nil,
      gates.count > 2 ? Int(gates[2]) : nil, in: presenter)
    switch response {
    case .sharing(let range):
      return .init(
        status: .shared, lowerBound: range.lowerBound.map(Int64.init),
        upperBound: range.upperBound.map(Int64.init))
    case .declinedSharing: return .withoutBounds(.declined)
    @unknown default: return .withoutBounds(.failed)
    }
  } catch {
    if let error = error as? AgeRangeService.Error {
      if error == .invalidRequest { return .withoutBounds(.invalidRequest) }
      if #available(iOS 27, *), error == .declinedOnboarding { return .withoutBounds(.declined) }
    }
    return .withoutBounds(unavailable(error) ? .unavailable : .failed)
  }
}
