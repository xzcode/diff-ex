//! Pure release metadata selection. No downloads or executable updates.
use semver::Version;
use serde::{Deserialize, Serialize};
const PREFIX: &str = "https://github.com/xzcode/diff-ex/releases/tag/";
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub prerelease: bool,
}
pub fn select(json: &str, current: &str, include_preview: bool) -> Result<UpdateInfo, String> {
    let current_version =
        Version::parse(current.trim_start_matches('v')).map_err(|e| e.to_string())?;
    let releases: Vec<Release> = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let latest = releases
        .into_iter()
        .filter_map(|r| {
            if r.draft || (!include_preview && r.prerelease) || !r.tag_name.starts_with('v') {
                return None;
            }
            let version = Version::parse(&r.tag_name[1..]).ok()?;
            // Only accept tags/URLs belonging to this repository. A release entry
            // cannot direct the app to an external download or command.
            if r.html_url != format!("{PREFIX}{}", r.tag_name)
                || (!include_preview && !version.pre.is_empty())
            {
                return None;
            }
            Some((version, r.prerelease))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0));
    Ok(UpdateInfo {
        current: current.into(),
        latest: latest.as_ref().map(|(v, _)| format!("v{v}")),
        update_available: latest
            .as_ref()
            .is_some_and(|(v, _)| v.cmp_precedence(&current_version).is_gt()),
        prerelease: latest.is_some_and(|(_, p)| p),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_semver_and_ignores_drafts_and_foreign_urls() {
        let data=serde_json::json!([
            {"tag_name":"v0.1.10-preview.2","html_url":"https://github.com/xzcode/diff-ex/releases/tag/v0.1.10-preview.2","draft":false,"prerelease":true},
            {"tag_name":"v0.1.9","html_url":"https://github.com/xzcode/diff-ex/releases/tag/v0.1.9","draft":false,"prerelease":false},
            {"tag_name":"v9.0.0","html_url":"https://other.invalid/release","draft":false,"prerelease":false},
            {"tag_name":"v8.0.0","html_url":"https://github.com/xzcode/diff-ex/releases/tag/v8.0.0","draft":true,"prerelease":false}
        ]).to_string();
        let preview = select(&data, "0.1.9", true).unwrap();
        assert_eq!(preview.latest.as_deref(), Some("v0.1.10-preview.2"));
        assert!(preview.update_available);
        let stable = select(&data, "0.1.9", false).unwrap();
        assert_eq!(stable.latest.as_deref(), Some("v0.1.9"));
        assert!(!stable.update_available);
        assert!(!select(&data, "0.1.10", true).unwrap().update_available);
    }
}
