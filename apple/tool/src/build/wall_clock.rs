//! The account door owns the engine behind a mounted view on both Apple hosts.
pub fn account(header: &mut String, swift: &mut String) {
    *header += "int32_t exact_account_view_refresh_wall_clock(void *, bool);\n";
    *swift += "let refreshSessionWallClock = exact_account_view_refresh_wall_clock\n";
}

pub(super) fn ios_account(header: &mut String, swift: &mut String, localized: bool) {
    account(header, swift);
    ios(swift, localized);
    *swift += include_str!("../../../account-origin/swift/WallClock.swift");
}

pub(super) fn ios(swift: &mut String, localized: bool) {
    *swift += "@MainActor private var wallClockNotifications: [Notification.Name] { [UIApplication.significantTimeChangeNotification, .NSSystemTimeZoneDidChange";
    if localized {
        *swift += ", NSLocale.currentLocaleDidChangeNotification";
    }
    *swift += "] }\n";
    *swift += include_str!("../../../swift/WallClock.swift");
}
