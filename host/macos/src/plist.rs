//! `Info.plist` generation for native macOS `.app` bundles (`LLP 1252` D1/D3).

use crate::MacosAppConfig;
use exact_apple_stamp::plist::{language_keys, write_info_keys, write_transport_security};
use exact_apple_tool::build::native_views::local::Packages;
use exact_apple_tool::build::xml_escape;
use std::fmt::Write;

/// The app's icon under `Resources`.
pub(crate) const ICON: &str = "ExactAppIcon.icns";

pub(crate) fn string_entry(xml: &mut String, key: &str, value: &str) {
    let key = xml_escape(key);
    let value = xml_escape(value);
    writeln!(xml, "  <key>{key}</key>\n  <string>{value}</string>").unwrap();
}

/// Render a well-formed Apple XML `Info.plist` for `config`.
pub fn render_info_plist(config: &MacosAppConfig) -> Result<String, String> {
    render_info_plist_with_fonts(config, false)
}

/// Render `Info.plist`, optionally advertising bundled `Resources/assets/fonts` via
/// `ATSApplicationFontsPath` (`LLP 1019`, `LLP 1252` Slice 1c).
pub fn render_info_plist_with_fonts(
    config: &MacosAppConfig,
    has_bundled_fonts: bool,
) -> Result<String, String> {
    config.validate()?;
    let mut titles = String::new();
    menu_titles(&mut titles, "ExactMenuTitles", &config.lang, config);
    render(config, has_bundled_fonts, &titles, &[])
}

/// The standard menu titles in `lang`, unless they are the English ones.
fn menu_titles(xml: &mut String, key: &str, lang: &str, config: &MacosAppConfig) {
    let titles = crate::menu_titles::for_language(lang);
    if !titles.is_empty() {
        writeln!(xml, "  <key>{}</key>\n  <dict>", xml_escape(key)).unwrap();
        for (name, title) in titles {
            if *name != "Zoom" || config.has_ideal_size(None) {
                string_entry(xml, name, title);
            }
        }
        if !config.documents.is_empty() {
            for (name, title) in crate::menu_titles::package_titles(lang) {
                string_entry(xml, name, title);
            }
        }
        xml.push_str("  </dict>\n");
    }
}

/// Preserve full table names for the session's locale match, including Unicode extensions.
fn localized_menu_titles(
    xml: &mut String,
    plan: &exact_plan::Plan,
    tables: &[&str],
    config: &MacosAppConfig,
) {
    let translated = |table: &&str| !crate::menu_titles::for_language(table).is_empty();
    if !tables.iter().any(translated) {
        return;
    }
    xml.push_str("  <key>ExactMenuTables</key>\n  <array>\n");
    for table in tables {
        writeln!(xml, "    <string>{}</string>", xml_escape(table)).unwrap();
    }
    xml.push_str("  </array>\n");
    xml.push_str("  <key>ExactMenuTitles</key>\n  <dict>\n");
    for table in tables {
        menu_titles(xml, table, table, config);
    }
    xml.push_str("  </dict>\n");
    if plan.chooses_locale() {
        string_entry(xml, "ExactLanguageChoice", &plan.app_id);
    }
}

/// Root menu attributes are literals. Stamp each bundle, including clones of
/// the cached development host, without changing the host executable.
/// `languages` are the ones the app's own files declare.
pub(crate) fn render_plan_plist(
    config: &MacosAppConfig,
    has_bundled_fonts: bool,
    plan: &exact_plan::Plan,
    packages: &Packages,
    digest: Option<&str>,
    icon: bool,
    languages: &[String],
) -> Result<String, String> {
    use exact_plan::BindingKind::Prop;
    use exact_schema::PropId;
    let mut menus = String::new();
    if plan.has_restoration_state() {
        menus.push_str("  <key>ExactRestoreWindows</key>\n  <true/>\n");
    }
    if let Some(digest) = digest {
        let key = "ExactPlanSHA256";
        writeln!(menus, "  <key>{key}</key><string>{digest}</string>").unwrap();
    }
    if icon {
        string_entry(&mut menus, "CFBundleIconFile", ICON);
    }
    if !packages.callbacks.is_empty() {
        menus.push_str("  <key>ExactAuthenticationSchemes</key><array>\n");
        for scheme in &packages.callbacks {
            writeln!(menus, "    <string>{}</string>", xml_escape(scheme)).unwrap();
        }
        menus.push_str("  </array>\n");
    }
    if let Some([light, dark]) = exact_core_link::app_accent(plan) {
        writeln!(menus, "  <key>ExactAccentColor</key><array><integer>{light}</integer><integer>{dark}</integer></array>").unwrap();
    }
    for (name, value) in &packages.purposes {
        string_entry(&mut menus, name, value);
    }
    for (name, value) in &config.apple_permissions {
        if !packages.purposes.contains_key(name) {
            string_entry(&mut menus, name, value);
        }
    }
    for binding in plan.bindings.iter().filter(|b| b.kind == Prop) {
        let key = match PropId::from_wire(binding.id) {
            Some(PropId::MenuKeys) => "ExactMenuKeys",
            Some(PropId::MenuRemove) => "ExactMenuRemove",
            _ => continue,
        };
        let value = exact_apple_tool::selection::literal_string(plan, binding.expr)
            .ok_or_else(|| format!("{key} requires a literal"))?;
        if !value.is_empty() {
            string_entry(&mut menus, key, value);
        }
    }
    let mut config = config.clone();
    packages.list_service_types(&mut config.info_keys);
    config.validate()?;
    // A shared development host decides whether to offer Zoom from the bundle.
    for (name, window) in &mut config.named_windows {
        if !window.named_zoom(name, Some(plan)) {
            window.ideal_width = None;
            window.ideal_height = None;
        }
    }
    match crate::menu_titles::languages(plan, &config.lang).as_slice() {
        [lang] => menu_titles(&mut menus, "ExactMenuTitles", lang, &config),
        tables => localized_menu_titles(&mut menus, plan, tables, &config),
    }
    render(&config, has_bundled_fonts, &menus, languages)
}

fn render(
    config: &MacosAppConfig,
    has_bundled_fonts: bool,
    menus: &str,
    languages: &[String],
) -> Result<String, String> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
"#,
    );
    for (key, value) in [
        ("CFBundleDisplayName", config.name.as_str()),
        ("CFBundleExecutable", &config.executable_name()),
        ("CFBundleIdentifier", &config.bundle_id),
        ("CFBundleInfoDictionaryVersion", "6.0"),
        ("CFBundleName", &config.name),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleShortVersionString", &config.version),
        ("CFBundleVersion", &config.build_number),
        ("LSMinimumSystemVersion", &config.minimum_os),
    ] {
        string_entry(&mut xml, key, value);
    }
    xml.push_str("  <key>NSHighResolutionCapable</key>\n  <true/>\n");
    string_entry(&mut xml, "NSPrincipalClass", "NSApplication");
    let flag = |xml: &mut String, key: &str, enabled, pad: &str| {
        if enabled {
            writeln!(xml, "{pad}<key>{key}</key>\n{pad}<true/>").unwrap();
        }
    };
    flag(&mut xml, "LSUIElement", config.accessory, "  ");
    flag(
        &mut xml,
        "ExactAutomaticActivation",
        config.automatic_activation,
        "  ",
    );
    let otp = "NSAutoFillRequiresTextContentTypeForOneTimeCodeOnMac";
    flag(&mut xml, otp, config.explicit_otp_autofill, "  ");
    if has_bundled_fonts {
        string_entry(&mut xml, "ATSApplicationFontsPath", "assets/fonts");
    }
    if let Some(workspace) = &config.workspace {
        let json = serde_json::to_string(workspace).map_err(|e| e.to_string())?;
        string_entry(&mut xml, "ExactWorkspace", &json);
    }
    if config.workspace.is_some() || !config.viewers.is_empty() {
        xml.push_str("  <key>CFBundleDocumentTypes</key>\n  <array>\n");
        if config.workspace.is_some() {
            xml.push_str(
                r#"    <dict>
      <key>CFBundleTypeName</key>
      <string>UTF-8 Text</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>NSDocumentClass</key>
      <string>ExactTextDocument</string>
      <key>LSItemContentTypes</key>
      <array><string>public.plain-text</string><string>net.daringfireball.markdown</string></array>
    </dict>
"#,
            );
        }
        for (ext, viewer) in &config.viewers {
            xml.push_str("    <dict>\n");
            string_entry(&mut xml, "CFBundleTypeName", &viewer.name);
            string_entry(&mut xml, "CFBundleTypeRole", "Viewer");
            string_entry(&mut xml, "LSHandlerRank", "Alternate");
            writeln!(
                xml,
                "      <key>LSItemContentTypes</key><array><string>{}</string></array>",
                xml_escape(&viewer.identifier)
            )
            .unwrap();
            string_entry(&mut xml, "ExactFileExtension", ext);
            string_entry(&mut xml, "ExactFileAction", &viewer.action);
            xml.push_str("    </dict>\n");
        }
        xml.push_str("  </array>\n");
    }
    if !config.documents.is_empty() {
        xml.push_str("  <key>UTExportedTypeDeclarations</key>\n  <array>\n");
        for document in &config.documents {
            document.declare(&mut xml);
        }
        xml.push_str("  </array>\n");
    }
    if !config.url_schemes.is_empty() {
        xml.push_str("  <key>CFBundleURLTypes</key>\n  <array>\n    <dict>\n      <key>CFBundleURLName</key>\n      <string>");
        xml.push_str(&xml_escape(&config.bundle_id));
        xml.push_str("</string>\n      <key>CFBundleURLSchemes</key>\n      <array>\n");
        for scheme in &config.url_schemes {
            writeln!(xml, "        <string>{}</string>", xml_escape(scheme)).unwrap();
        }
        xml.push_str("      </array>\n    </dict>\n  </array>\n");
    }
    xml.push_str(menus);
    write_transport_security(
        &mut xml,
        config.transport_security.allows_local_networking,
        config.transport_security.allows_arbitrary_loads,
        config
            .transport_security
            .allows_arbitrary_loads_in_web_content,
    );
    if languages.is_empty() {
        let region = config
            .info_keys
            .get(exact_module_schema::local::LOCALIZATIONS)
            .and_then(|tags| tags.as_array()?.first()?.as_str())
            .unwrap_or(&config.lang);
        string_entry(&mut xml, "CFBundleDevelopmentRegion", region);
    }
    write_info_keys(&mut xml, &language_keys(languages));
    write_info_keys(&mut xml, &config.info_keys);
    string_entry(&mut xml, "ExactStartURL", &config.start_url);
    xml.push_str("  <key>ExactWindow</key>\n  <dict>\n");
    let window = &config.window;
    flag(&mut xml, "keepRunning", window.keep_running, "    ");
    flag(&mut xml, "compactToolbar", window.compact_toolbar, "    ");
    flag(
        &mut xml,
        "autoHideToolbar",
        window.auto_hide_toolbar,
        "    ",
    );
    flag(&mut xml, "hiddenTitle", window.hidden_title, "    ");
    if !window.traffic_lights {
        xml.push_str("    <key>trafficLights</key><false/>\n");
    }
    if let Some([light, dark]) = window.background {
        writeln!(xml, "    <key>background</key>\n    <array><integer>{light}</integer><integer>{dark}</integer></array>").unwrap();
    }
    if !config.named_windows.is_empty() {
        xml.push_str("    <key>named</key><dict>\n");
        for (name, sizes) in &config.named_windows {
            writeln!(xml, "      <key>{}</key><dict>", xml_escape(name)).unwrap();
            for (key, value) in sizes.dimensions() {
                writeln!(xml, "        <key>{key}</key><real>{value}</real>").unwrap();
            }
            xml.push_str("      </dict>\n");
        }
        xml.push_str("    </dict>\n");
    }
    for (key, value) in window.dimensions() {
        writeln!(xml, "    <key>{key}</key>\n    <real>{value}</real>").unwrap();
    }
    xml.push_str("  </dict>\n</dict>\n</plist>\n");
    Ok(xml)
}

#[cfg(test)]
pub(crate) fn module_entitlements(
    packages: &Packages,
    id: &str,
    development: bool,
    groups: &[&str],
) -> String {
    module_entitlements_with_extra(packages, id, development, groups, &Default::default())
}

pub(crate) fn module_entitlements_with_extra(
    packages: &Packages,
    id: &str,
    development: bool,
    groups: &[&str],
    extra: &std::collections::BTreeMap<String, serde_json::Value>,
) -> String {
    let keychain = packages
        .declared_widgets()
        .is_some_and(|w| w.requires_secrets());
    bundle_entitlements_with_extra(
        packages,
        id,
        development,
        groups,
        keychain.then_some(id),
        extra,
    )
}

pub(crate) fn bundle_entitlements(
    packages: &Packages,
    id: &str,
    development: bool,
    groups: &[&str],
    keychain: Option<&str>,
) -> String {
    bundle_entitlements_with_extra(
        packages,
        id,
        development,
        groups,
        keychain,
        &Default::default(),
    )
}

pub(crate) fn bundle_entitlements_with_extra(
    packages: &Packages,
    id: &str,
    development: bool,
    groups: &[&str],
    keychain: Option<&str>,
    extra: &std::collections::BTreeMap<String, serde_json::Value>,
) -> String {
    let mut xml =
        String::from(r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>"#);
    if let Some(app) = keychain {
        // The external signer substitutes the prefix authorized by both profiles.
        let prefix = "$(AppIdentifierPrefix)";
        string_entry(
            &mut xml,
            "com.apple.application-identifier",
            &format!("{prefix}{id}"),
        );
        write!(
            xml,
            "<key>keychain-access-groups</key><array><string>{prefix}{}</string></array>",
            xml_escape(app)
        )
        .unwrap();
    }
    for name in &packages.entitlements {
        write!(xml, "<key>{name}</key><true/>").unwrap();
    }
    write_info_keys(&mut xml, &packages.macos_icloud(id, development));
    write_info_keys(&mut xml, extra);
    if !groups.is_empty() {
        xml.push_str("<key>com.apple.security.application-groups</key><array>");
        for group in groups {
            write!(xml, "<string>{}</string>", xml_escape(group)).unwrap();
        }
        xml.push_str("</array>");
    }
    if packages.apple_sign_in {
        xml.push_str(
            "<key>com.apple.developer.applesignin</key><array><string>Default</string></array>",
        );
    }
    if let Some(domain) = &packages.passkey_domain {
        write!(xml, "<key>com.apple.developer.associated-domains</key><array><string>webcredentials:{domain}</string></array>").unwrap();
    }
    xml.push_str("</dict></plist>");
    xml
}

#[test]
fn menu_titles_keep_the_whole_table_name_for_language_matching() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let mut xml = String::new();
    let plain_config = MacosAppConfig::defaults_for("sample");
    let mut plain = String::new();
    menu_titles(&mut plain, "ExactMenuTitles", "ja", &plain_config);
    let config = MacosAppConfig::parse_json(
        r#"{"host":{"macos":{
            "document":{"name":"Lesson","type":"org.example.lesson","extension":"lesson"},
            "window":{"idealWidth":900,"idealHeight":700}
        }}}"#,
        "sample",
    )
    .unwrap();
    localized_menu_titles(&mut xml, &plan, &["en", "fr"], &config);
    assert!(xml.is_empty());
    localized_menu_titles(&mut xml, &plan, &["en", "ja-u-hc-h23"], &config);
    assert!(!xml.contains("CFBundleLocalizations"));
    assert!(xml.contains("<string>ja-u-hc-h23</string>"));
    assert!(xml.contains("<key>ja-u-hc-h23</key>"));
    for title in ["新規", "複製", "保存した状態に戻す…", "拡大／縮小"] {
        assert!(!plain.contains(&format!("<string>{title}</string>")));
        assert!(
            xml.contains(&format!("<string>{title}</string>")),
            "{title}"
        );
    }
}

#[test]
fn only_an_app_that_can_open_the_named_window_offers_zoom() {
    let config = MacosAppConfig::parse_json(
        r#"{"lang":"ja","host":{"macos":{"window":{"named":{
            "draft":{"idealWidth":720,"idealHeight":540}
        }}}}}"#,
        "sample",
    )
    .unwrap();
    for (link, zoom) in [
        (r#"text "Hello""#, false),
        (r#"link "Other" href="/" target="other""#, false),
        (
            r#"link "Other" href="https://example.org" target="draft""#,
            false,
        ),
        (r#"link "Draft" href="/" target="draft""#, true),
        (
            r#"link "New" href="/" target=(top(nav).name == "home" ? "draft" : "_blank")"#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "routes nav:\n  home \"/\"\n\ncomponent App:\n  view:\n    {link}\n"
        ))
        .unwrap();
        let selected = crate::select::select_for_plan(&plan, &config, true);
        let xml = render_plan_plist(&config, false, &plan, &Default::default(), None, false, &[])
            .unwrap();
        assert_eq!(selected.ideal_window_size, zoom, "{link}");
        assert_eq!(xml.contains("<key>Zoom</key>"), zoom, "{link}");
        assert_eq!(xml.contains("<key>idealWidth</key>"), zoom, "{link}");
    }
}
