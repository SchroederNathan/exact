import DeclaredAgeRange
import ExactModules

extension ExactAgeRangeModule {
  func isEligibleForAgeFeatures(
    context _: CallContext, args _: ExactAgeRange_IsEligibleForAgeFeaturesArgs
  ) async throws -> AgeEligibility {
    guard #available(iOS 26.2, *) else { return .init(status: .unsupported, eligible: nil) }
    do {
      let eligible = try await AgeRangeService.shared.isEligibleForAgeFeatures
      return .init(status: .available, eligible: eligible)
    } catch {
      return .init(status: unavailable(error) ? .unavailable : .failed, eligible: nil)
    }
  }
}
