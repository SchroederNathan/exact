import DeclaredAgeRange
import ExactModules

extension ExactAgeRangeModule {
  func requiredRegulatoryFeatures(
    context _: CallContext, args _: ExactAgeRange_RequiredRegulatoryFeaturesArgs
  ) async throws -> AgeRequirements {
    func missing(_ status: AgeCheckStatus) -> AgeRequirements {
      .init(
        status: status, declaredAgeRangeRequired: nil,
        significantAppChangeRequiresParentalConsent: nil,
        significantAppChangeRequiresAdultNotification: nil)
    }
    guard #available(iOS 26.4, *) else { return missing(.unsupported) }
    do {
      let features = try await AgeRangeService.shared.requiredRegulatoryFeatures
      return .init(
        status: .available,
        declaredAgeRangeRequired: features.contains(.declaredAgeRangeRequired),
        significantAppChangeRequiresParentalConsent: features.contains(
          .significantAppChangeRequiresParentalConsent),
        significantAppChangeRequiresAdultNotification: features.contains(
          .significantAppChangeRequiresAdultNotification))
    } catch {
      return missing(unavailable(error) ? .unavailable : .failed)
    }
  }
}
