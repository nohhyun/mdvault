//! Preview versions: GitHub pre-releases such as 0.4.0-beta.1.
//!
//! GitHub's "latest release" never is a pre-release, so previews are looked up in the list of
//! releases. The list only says where to look. What is found there has to be signed like any
//! other update.

use semver::Version;
use serde::Deserialize;
use tauri::Url;

#[derive(Debug, Deserialize)]
pub struct Release {
    tag_name: String,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: Url,
}

/// The highest preview and its update information. The list's own order doesn't say which one
/// that is, and a release without the information can't be installed.
pub fn newest(releases: Vec<Release>) -> Option<(Version, Url)> {
    releases
        .into_iter()
        .filter(|release| release.prerelease)
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
            let mut assets = release.assets.into_iter();
            let info = assets.find(|asset| asset.name == "latest.json")?;
            Some((version, info.browser_download_url))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

/// Whether to offer `found` to a copy of version `current`. Goes by the number as well, in case
/// a preview was published as a normal release by mistake.
pub fn offers(current: &Version, found: &Version, previews: bool) -> bool {
    found > current && (previews || found.pre.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn release(tag: &str, prerelease: bool, file: &str) -> String {
        format!(
            r#"{{"tag_name":"{tag}","prerelease":{prerelease},"draft":false,"assets":[
                {{"name":"mdvault.pkg","browser_download_url":"https://x/{tag}/pkg"}},
                {{"name":"{file}","browser_download_url":"https://x/{tag}/{file}"}}]}}"#
        )
    }

    fn newest_of(releases: &[String]) -> Option<String> {
        let list = format!("[{}]", releases.join(","));
        let (version, url) = newest(serde_json::from_str(&list).unwrap())?;
        assert_eq!(url.as_str(), format!("https://x/v{version}/latest.json"));
        Some(version.to_string())
    }

    #[test]
    fn picks_the_highest_preview() {
        let preview = |tag| release(tag, true, "latest.json");
        assert_eq!(newest_of(&[]), None);
        let found = newest_of(&[
            preview("v0.4.0-beta.2"),
            preview("v0.4.0-beta.10"),
            preview("v0.4.0-beta.9"),
            preview("v0.3.0-beta.11"),
        ]);
        assert_eq!(found.as_deref(), Some("0.4.0-beta.10"));
    }

    #[test]
    fn passes_over_what_is_not_an_installable_preview() {
        let found = newest_of(&[
            release("v0.5.0", false, "latest.json"),
            release("v0.5.0-beta.1", true, "other.json"),
            release("nightly", true, "latest.json"),
            release("v0.4.0-beta.1", true, "latest.json"),
        ]);
        assert_eq!(found.as_deref(), Some("0.4.0-beta.1"));
    }

    #[test]
    fn offers_only_newer_versions_and_previews_only_when_included() {
        let offers = |from, to, previews| offers(&version(from), &version(to), previews);
        for previews in [false, true] {
            assert!(offers("0.3.0", "0.4.0", previews));
            assert!(offers("0.4.0-beta.1", "0.4.0", previews));
            assert!(!offers("0.4.0-beta.1", "0.3.0", previews));
            assert!(!offers("0.4.0", "0.4.0-beta.1", previews));
            assert!(!offers("0.4.0-beta.2", "0.4.0-beta.1", previews));
            assert!(!offers("0.4.0-beta.1", "0.4.0-beta.1", previews));
        }
        assert!(offers("0.3.0", "0.4.0-beta.1", true));
        assert!(offers("0.4.0-beta.1", "0.4.0-beta.2", true));
        assert!(!offers("0.3.0", "0.4.0-beta.1", false));
        assert!(!offers("0.4.0-beta.1", "0.4.0-beta.2", false));
    }
}
