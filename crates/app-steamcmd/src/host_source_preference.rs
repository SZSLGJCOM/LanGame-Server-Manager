use app_network::SourcePreference;

#[cfg(any(windows, test))]
pub(crate) fn preference_for(region: Option<&str>, locale: Option<&str>) -> SourcePreference {
    match region.filter(|iso| {
        iso.len() == 2
            && iso.bytes().all(|c| c.is_ascii_alphabetic())
            && !iso.eq_ignore_ascii_case("XX")
    }) {
        Some(iso) if iso.eq_ignore_ascii_case("CN") => SourcePreference::ChinaFirst,
        Some(_) => SourcePreference::InternationalFirst,
        None => SourcePreference::from_locale(locale),
    }
}

#[cfg(windows)]
pub fn host_source_preference() -> SourcePreference {
    use windows_sys::Win32::Globalization::{
        GEO_ISO2, GEOCLASS_NATION, GEOID_NOT_AVAILABLE, GetGeoInfoW, GetUserDefaultLocaleName,
        GetUserGeoID,
    };
    fn name(read: impl FnOnce(*mut u16, i32) -> i32) -> Option<String> {
        let mut buffer = [0u16; 85]; // LOCALE_NAME_MAX_LENGTH, including the terminating NUL.
        let length = usize::try_from(read(buffer.as_mut_ptr(), buffer.len() as i32)).ok()?;
        let value = buffer.get(..length)?.strip_suffix(&[0])?;
        String::from_utf16(value).ok()
    }
    // These APIs also support early Windows 10 and Windows Server releases.
    let geo = unsafe { GetUserGeoID(GEOCLASS_NATION) };
    let region = (geo != GEOID_NOT_AVAILABLE)
        .then(|| name(|out, count| unsafe { GetGeoInfoW(geo, GEO_ISO2, out, count, 0) }))
        .flatten();
    let locale = name(|out, count| unsafe { GetUserDefaultLocaleName(out, count) });
    preference_for(region.as_deref(), locale.as_deref())
}

#[cfg(not(windows))]
pub fn host_source_preference() -> SourcePreference {
    SourcePreference::InternationalFirst
}
