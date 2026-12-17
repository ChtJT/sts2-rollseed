//! Read the two small release markers only. Never load the game assembly, scan
//! user profiles, or include local paths/identifiers in the HTTP response.
use crate::catalog::{RELEASES, Version};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize, Debug)]
pub struct Installation {
    pub version: Option<String>,
    pub branch: Option<&'static str>,
    pub build: Option<String>,
    pub matched: Option<Version>,
}

#[derive(Deserialize)]
struct ReleaseInfo {
    version: String,
}

fn marker(path: &Path) -> Option<String> {
    const MAX: u64 = 512 * 1024;
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX {
        return None;
    }
    let mut contents = String::new();
    file.take(MAX + 1).read_to_string(&mut contents).ok()?;
    (contents.len() <= MAX as usize).then_some(contents)
}

// Steam's libraryfolders.vdf and appmanifest files have one quoted pair
// per line. Ignore sections and unrecognized fields, including account IDs.
fn pairs<'a>(text: &'a str, field: &'a str) -> impl DoubleEndedIterator<Item = String> + 'a {
    text.lines().filter_map(move |line| {
        let mut tokens = line.trim().strip_prefix('"')?.split('"');
        let key = tokens.next()?;
        if !key.eq_ignore_ascii_case(field) || !tokens.next()?.trim().is_empty() {
            return None;
        }
        Some(tokens.next()?.replace(r"\\", r"\"))
    })
}

fn identify(version: Option<String>, manifest: Option<&str>) -> Option<Installation> {
    let manifest = manifest.filter(|m| pairs(m, "appid").next().as_deref() == Some("2868840"));
    let build = manifest
        .and_then(|m| pairs(m, "buildid").next())
        .filter(|s| !s.is_empty() && s.len() <= 20 && s.bytes().all(|c| c.is_ascii_digit()));
    let version = version
        .map(|v| v.trim().strip_prefix('v').unwrap_or(v.trim()).to_string())
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 32
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        });
    if version.is_none() && build.is_none() {
        return None;
    }
    let by_number = version
        .as_ref()
        .and_then(|v| serde_json::from_value::<Version>(v.clone().into()).ok());
    let by_build = RELEASES
        .iter()
        .find(|r| Some(r.build) == build.as_deref())
        .map(|r| r.version);
    // If both markers exist, agreement is mandatory. This also handles Steam
    // being halfway through an update or a previously unseen hotfix.
    let matched = match (&version, &build) {
        (Some(_), Some(_)) if by_build != by_number => None,
        (Some(_), _) => by_number,
        _ => by_build,
    };
    let branch = manifest
        .map(|m| {
            if pairs(m, "BetaKey").next_back().as_deref() == Some("public-beta") {
                "public-beta"
            } else {
                "public"
            }
        })
        .or_else(|| matched.map(|v| v.release().branch));
    Some(Installation {
        version: version.or_else(|| {
            let label = serde_json::to_value(by_build?).ok()?;
            Some(label.as_str()?.to_string())
        }),
        branch,
        build,
        matched,
    })
}

fn read_version(root: &Path) -> Option<String> {
    [
        "release_info.json",
        "SlayTheSpire2.app/Contents/Resources/release_info.json",
        "Contents/Resources/release_info.json",
    ]
    .iter()
    .find_map(|p| {
        let text = marker(&root.join(p))?;
        serde_json::from_str::<ReleaseInfo>(text.trim_start_matches('\u{feff}'))
            .ok()
            .map(|r| r.version)
    })
}

fn from_library(root: &Path) -> Option<Installation> {
    let apps = root.join("steamapps");
    let acf = marker(&apps.join("appmanifest_2868840.acf"))?;
    if pairs(&acf, "appid").next().as_deref() != Some("2868840") {
        return None;
    }
    let folder = pairs(&acf, "installdir")
        .next()
        .filter(|s| !s.contains(['/', '\\', ':']) && !matches!(s.as_str(), "" | ".." | "."))
        .unwrap_or_else(|| "Slay the Spire 2".into());
    let root = apps.join("common").join(folder);
    identify(read_version(&root), Some(&acf))
}

fn from_steam(steam: &Path) -> Option<Installation> {
    if let Some(found) = from_library(steam) {
        return Some(found);
    }
    let text = marker(&steam.join("steamapps/libraryfolders.vdf"))?;
    pairs(&text, "path")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p != steam)
        .find_map(|p| from_library(&p))
}

pub fn detect() -> Option<Installation> {
    if let Some(dir) = env::var_os("STS2_DIR") {
        return identify(read_version(Path::new(&dir)), None);
    }
    if let Some(dir) = env::var_os("STEAM_DIR") {
        return from_steam(Path::new(&dir));
    }
    let mut roots = Vec::<PathBuf>::new();
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        roots.push(home.join("Library/Application Support/Steam"));
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join(".steam/steam"));
    }
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Some(dir) = env::var_os(var) {
            roots.push(PathBuf::from(dir).join("Steam"));
        }
    }
    roots.into_iter().find_map(|s| from_steam(&s))
}

#[cfg(test)]
mod tests {
    use super::*;
    const ACF: &str = r#""AppState"
    {
        "appid" "2868840"
        "buildid" "26660232"
        "TargetBuildID" "27301894"
        "BetaKey" "public-beta"
    }"#;
    #[test]
    fn matches_installed_build_not_pending_update() {
        let v = identify(Some("v0.113.1".into()), Some(ACF)).unwrap();
        assert_eq!(v.matched, Some(Version::Beta113));
        assert_eq!(v.branch, Some("public-beta"));
        assert_eq!(
            identify(None, Some(ACF)).unwrap().version.as_deref(),
            Some("0.113.1")
        );
        assert_eq!(
            identify(Some("0.115.0".into()), None).unwrap().matched,
            Some(Version::Beta115)
        );
        assert!(identify(None, Some(&ACF.replace("2868840", "1"))).is_none());
    }
    #[test]
    fn unknown_and_conflicting_versions_remain_unmatched() {
        for build in ["0.111.1", "0.113.10", "0.113.1-rc1", "0.999.0"] {
            assert_eq!(
                identify(Some(build.into()), Some(ACF)).unwrap().matched,
                None
            );
        }
        assert_eq!(
            identify(Some("0.113.1".into()), Some(&ACF.replace("26660232", "1")))
                .unwrap()
                .matched,
            None
        );
    }
    #[test]
    fn reads_nested_libraries_on_mac_and_windows() {
        let file =
            "\t\"path\"\t\"/Volumes/External/SteamLibrary\"\n\t\"path\"\t\"D:\\\\Games\\\\Steam\"";
        assert_eq!(
            pairs(file, "path").collect::<Vec<_>>(),
            ["/Volumes/External/SteamLibrary", r"D:\Games\Steam"]
        );
    }
}
