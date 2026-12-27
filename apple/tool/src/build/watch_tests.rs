use super::*;

#[test]
fn the_watch_app_names_its_iphone_app() {
    let mut phone = PlistOptions::minimal("dev.exact.workout", "Workout");
    phone.short_version = "2.1".into();
    phone.build_version = "7".into();
    phone.languages = vec!["ja".into(), "en".into()];
    for (simulator, supported) in [(true, "WatchSimulator"), (false, "WatchOS")] {
        let info = info(&phone, &platform(simulator));
        for (key, value) in [
            ("CFBundleIdentifier", "dev.exact.workout.watchkitapp"),
            ("WKCompanionAppBundleIdentifier", "dev.exact.workout"),
            ("CFBundleShortVersionString", "2.1"),
            ("CFBundleVersion", "7"),
            ("CFBundleDevelopmentRegion", "ja"),
        ] {
            assert_eq!(info[key], value, "{key}");
        }
        assert_eq!(info["CFBundleSupportedPlatforms"], json!([supported]));
        assert_eq!(info["CFBundleLocalizations"], json!(phone.languages));
    }
    let bundle = Path::new("out/Workout.app");
    assert_eq!(path(bundle), Path::new("Watch/Workout.app"));
}
