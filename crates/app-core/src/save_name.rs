/// A single file or folder name accepted by native Windows save APIs.
/// Device names stay reserved even with an extension or spaces before the dot.
pub fn is_windows_save_name(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

/// Space Engineers stores session metadata alongside the world directories.
pub fn is_space_engineers_world_name(name: &str) -> bool {
    is_windows_save_name(name)
        && name.trim() == name
        && !name.eq_ignore_ascii_case("LastSession.sbl")
        && !name.eq_ignore_ascii_case("ViewedContent.sbl")
}

#[test]
fn native_save_names_are_single_non_device_components() {
    for name in [
        "",
        "..",
        "A/B",
        r"a\b",
        "dir:stream",
        "x.",
        "x ",
        "x\n",
        "a?b",
        "nul",
        "con.txt",
        "COM1 .sav",
        "LpT².sav",
    ] {
        assert!(!is_windows_save_name(name), "{name:?}");
    }
    for name in ["A B", "AutoSave0.sav", "世界 1", "Comet", "lpt10"] {
        assert!(is_windows_save_name(name), "{name:?}");
    }
}
