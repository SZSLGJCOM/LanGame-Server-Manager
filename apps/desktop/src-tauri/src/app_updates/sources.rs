use tauri::Url;

use super::AppUpdateError;

pub(super) const GITHUB_FEED: &str =
    "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/latest/download/latest.json";
const GITHUB_REPOSITORY: &str =
    "https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/";
const PUBLIC_PROXY: &str = "https://gh-proxy.org/";

fn append_unique(urls: &mut Vec<Url>, value: &str) -> Result<(), AppUpdateError> {
    let url = Url::parse(value).map_err(tauri_plugin_updater::Error::from)?;
    if !urls.contains(&url) {
        urls.push(url);
    }
    Ok(())
}

/// An empty release configuration must remain disabled, including local builds.
pub(super) fn check_sources(configured: &[Url]) -> Result<Vec<Url>, AppUpdateError> {
    if configured.is_empty() {
        return Err(tauri_plugin_updater::Error::EmptyEndpoints.into());
    }
    let mut urls = configured.to_vec();
    append_unique(&mut urls, GITHUB_FEED)?;
    append_unique(&mut urls, &format!("{PUBLIC_PROXY}{GITHUB_FEED}"))?;
    Ok(urls)
}

fn stable_version(version: &str) -> bool {
    version.len() <= 64
        && version.split('.').count() == 3
        && version.split('.').all(|part| {
            !part.is_empty()
                && (part == "0" || !part.starts_with('0'))
                && part.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub(super) fn download_sources(primary: &Url, version: &str) -> Result<Vec<Url>, AppUpdateError> {
    if !stable_version(version) {
        return Err(AppUpdateError::InvalidDownloadSource);
    }
    let name = format!("LanGame.Server.Manager_{version}_x64-setup.exe");
    let origin = format!("{GITHUB_REPOSITORY}v{version}/{name}");
    let proxy = format!("{PUBLIC_PROXY}{origin}");
    let secure = primary.scheme() == "https"
        && primary.username().is_empty()
        && primary.password().is_none()
        && primary.port().is_none()
        && primary.query().is_none()
        && primary.fragment().is_none();
    let gitcode_web = format!(
        "https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases/releases/download/v{version}/{name}"
    );
    let gitcode_api = format!(
        "https://api.gitcode.com/api/v5/repos/SZSLGJCOM/LanGame-Server-Manager-Releases/releases/v{version}/attach_files/{name}/download"
    );
    let allowed = primary.as_str() == origin
        || primary.as_str() == proxy
        || primary.as_str() == gitcode_web
        || primary.as_str() == gitcode_api;
    if !secure || !allowed {
        return Err(AppUpdateError::InvalidDownloadSource);
    }
    let mut urls = vec![primary.clone()];
    append_unique(&mut urls, &origin)?;
    append_unique(&mut urls, &proxy)?;
    Ok(urls)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITCODE_API: &str = "https://api.gitcode.com/api/v5/repos/SZSLGJCOM/LanGame-Server-Manager-Releases/releases/v0.0.4/attach_files/LanGame.Server.Manager_0.0.4_x64-setup.exe/download";

    #[test]
    fn local_build_does_not_silently_enable_updates() {
        assert!(check_sources(&[]).is_err());
    }

    #[test]
    fn configured_feeds_keep_their_order_without_repeating_github() {
        let regional = Url::parse("https://langame.cn/updates/server-manager/latest.json")
            .expect("fixture URL");
        let github = Url::parse(GITHUB_FEED).unwrap();
        let proxy = Url::parse(&format!("https://gh-proxy.org/{GITHUB_FEED}")).unwrap();
        let regional_feeds = check_sources(&[regional.clone(), github.clone()]).unwrap();
        assert_eq!(regional_feeds, [regional, github.clone(), proxy.clone()]);
        let github_feeds = check_sources(std::slice::from_ref(&github)).unwrap();
        assert_eq!(github_feeds, [github, proxy]);
    }

    #[test]
    fn downloads_try_the_selected_installer_first_then_each_fallback_once() {
        let github = Url::parse("https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/v0.0.4/LanGame.Server.Manager_0.0.4_x64-setup.exe").unwrap();
        let proxy = Url::parse(&format!("https://gh-proxy.org/{github}")).unwrap();
        let sources = |primary: &Url| download_sources(primary, "0.0.4").unwrap();
        for url in [
            GITCODE_API,
            "https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases/releases/download/v0.0.4/LanGame.Server.Manager_0.0.4_x64-setup.exe",
        ] {
            let primary = Url::parse(url).unwrap();
            assert_eq!(sources(&primary), [primary, github.clone(), proxy.clone()]);
        }
        assert_eq!(sources(&github), [github.clone(), proxy.clone()]);
        assert_eq!(sources(&proxy), [proxy, github]);
    }

    #[test]
    fn unsafe_or_unrelated_downloads_cannot_enter_the_fallback_chain() {
        for url in [
            "https://ghfast.top/https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/v0.0.4/LanGame.Server.Manager_0.0.4_x64-setup.exe",
            "http://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/v0.0.4/LanGame.Server.Manager_0.0.4_x64-setup.exe",
            "https://github.com/other/repository/releases/download/v0.0.4/LanGame.Server.Manager_0.0.4_x64-setup.exe",
            "https://gitcode.com/SZSLGJCOM/LanGame-Server-Manager-Releases/releases/download/v0.0.3/LanGame.Server.Manager_0.0.3_x64-setup.exe",
            "https://localhost/update.exe",
        ] {
            assert!(download_sources(&url.parse().unwrap(), "0.0.4").is_err());
        }
        assert!(download_sources(&GITHUB_FEED.parse().unwrap(), "../0.0.4").is_err());
    }

    #[test]
    fn gitcode_documented_download_endpoint_is_scoped_to_one_official_asset() {
        for invalid in [
            format!("{GITCODE_API}?access_token=example"),
            GITCODE_API.replace("v0.0.4/", "v0.0.3/"),
            GITCODE_API.replace("SZSLGJCOM/", "other/"),
            GITCODE_API.replace("api.gitcode.com", "api.gitcode.com.example.org"),
        ] {
            assert!(download_sources(&invalid.parse().unwrap(), "0.0.4").is_err());
        }
    }
}
