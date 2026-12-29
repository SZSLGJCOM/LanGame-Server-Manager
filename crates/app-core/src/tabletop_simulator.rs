/// The dedicated server accepts a single comma-separated argument containing
/// public individual Steam accounts. The player editor stores one ID per line.
pub fn admin_argument(raw: &str) -> Option<String> {
    const INDIVIDUAL: u64 = 76_561_197_960_265_728;
    const MAX_ADMINS: usize = 24;
    if raw.is_empty() {
        return Some(String::new());
    }
    if raw.len() > (17 + 2) * MAX_ADMINS - 2 {
        return None;
    }
    let normalized = raw.replace("\r\n", ",").replace('\n', ",");
    for (index, id) in normalized.split(',').enumerate() {
        if index >= MAX_ADMINS
            || id.len() != 17
            || !id.bytes().all(|byte| byte.is_ascii_digit())
            || !(INDIVIDUAL + 1..=INDIVIDUAL + u64::from(u32::MAX)).contains(&id.parse().ok()?)
        {
            return None;
        }
    }
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_argument_accepts_only_an_explicit_bounded_account_list() {
        let first = "76561197960265729";
        let last = "76561202255233023";
        for separator in [",", "\n", "\r\n"] {
            let value = format!("{first}{separator}{last}");
            assert_eq!(admin_argument(&value).unwrap(), format!("{first},{last}"));
        }
        assert_eq!(admin_argument(""), Some(String::new()));
        assert!(admin_argument(&[first; 24].join("\r\n")).is_some());
        assert!(admin_argument(&[first; 25].join(",")).is_none());
        for invalid in [
            "76561197960265728",
            "76561202255233024",
            "00000000000000001",
            "76561197960265729\r76561197960265730",
            "76561197960265729\n-ttsServerCountry",
            "76561197960265729,",
        ] {
            assert_eq!(admin_argument(invalid), None);
        }
    }
}
