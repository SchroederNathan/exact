import DeclaredAgeRange
import ExactAppModules

final class ExactAgeRangeModule: ExactModule {}

@available(iOS 26, *)
func unavailable(_ error: Error) -> Bool {
  guard let error = error as? AgeRangeService.Error else { return false }
  if #available(iOS 27, *), error == .invalidAccount { return true }
  return error == .notAvailable
}
