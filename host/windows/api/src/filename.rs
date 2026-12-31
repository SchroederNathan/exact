//! The filename shared by the packager and app variant validation.
pub fn windows_name(name: &str) -> String {
    let name = name
        .trim()
        .replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
    let name = name.trim_start_matches(['-', '@', ' ']);
    let name = name.trim_end_matches(['.', ' ']);
    let (stem, rest) = name.split_at(name.find('.').unwrap_or(name.len()));
    match stem.trim_end() {
        _ if name.is_empty() => "app".into(),
        // A device keeps its name before any extension.
        stem if device(stem) => format!("{stem}-app{rest}"),
        _ => name.into(),
    }
}

pub fn device(stem: &str) -> bool {
    let stem = stem.to_ascii_lowercase();
    let port = stem.strip_prefix("com").or(stem.strip_prefix("lpt"));
    matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
        || port.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        || matches!(port, Some("¹" | "²" | "³"))
}
