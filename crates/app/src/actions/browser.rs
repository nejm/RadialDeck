use std::path::{Path, PathBuf};

use radialdeck_core::config::{Browser, BrowserAction, BrowserProfile};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::{HSTRING, PCWSTR};

use super::system::{expand, launch};

struct Known {
    exe: &'static str,
    /// Under %LOCALAPPDATA%.
    user_data: &'static str,
}

fn known(browser: Browser) -> Known {
    match browser {
        Browser::Brave => Known {
            exe: "brave.exe",
            user_data: r"BraveSoftware\Brave-Browser\User Data",
        },
        Browser::Chrome => Known {
            exe: "chrome.exe",
            user_data: r"Google\Chrome\User Data",
        },
        Browser::Edge => Known {
            exe: "msedge.exe",
            user_data: r"Microsoft\Edge\User Data",
        },
    }
}

pub fn run(action: &BrowserAction) -> Result<(), String> {
    let known = known(action.browser);
    let exe = match &action.exe {
        Some(exe) => PathBuf::from(expand(exe)),
        None => {
            check_profile(action.browser, &action.profile)?;
            app_path(known.exe)
                .ok_or_else(|| format!("{} is not installed", action.browser.name()))?
        }
    };
    let mut args = vec![format!("--profile-directory={}", action.profile)];
    args.extend(action.url.clone());
    launch(&exe, &args, None)
}

/// A browser given an unknown profile silently creates an empty one.
fn check_profile(browser: Browser, profile: &str) -> Result<(), String> {
    match user_data(browser) {
        Some(folder) if folder.join("Local State").is_file() && !folder.join(profile).is_dir() => {
            Err(format!("{} has no profile \"{profile}\"", browser.name()))
        }
        _ => Ok(()),
    }
}

fn user_data(browser: Browser) -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(Path::new(&base).join(known(browser).user_data))
}

/// The profiles of every installed browser, in the order the browsers list them.
pub fn installed_profiles() -> Vec<BrowserProfile> {
    Browser::ALL
        .into_iter()
        .filter(|&browser| installed(browser).is_some())
        .flat_map(profiles)
        .collect()
}

fn profiles(browser: Browser) -> Vec<BrowserProfile> {
    let read = || {
        let folder = user_data(browser)?;
        let text = std::fs::read_to_string(folder.join("Local State")).ok()?;
        let mut profiles = parse_profiles(browser, &text)?;
        profiles.retain(|profile| folder.join(&profile.folder).is_dir());
        Some(profiles)
    };
    read().unwrap_or_default()
}

/// Reads `profile.info_cache`, which maps folder names to details.
fn parse_profiles(browser: Browser, local_state: &str) -> Option<Vec<BrowserProfile>> {
    let state: serde_json::Value = serde_json::from_str(local_state).ok()?;
    let mut profiles: Vec<_> = state
        .get("profile")?
        .get("info_cache")?
        .as_object()?
        .iter()
        .map(|(folder, details)| BrowserProfile {
            browser,
            folder: folder.clone(),
            name: details
                .get("name")
                .and_then(|name| name.as_str())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(folder)
                .to_owned(),
        })
        .collect();
    // "Default" first, then "Profile 2" before "Profile 10".
    profiles.sort_by_key(|profile| {
        let number = profile.folder.strip_prefix("Profile ");
        let number = number.and_then(|n| n.parse::<u32>().ok());
        (profile.folder != "Default", number, profile.folder.clone())
    });
    Some(profiles)
}

/// The exe registered under App Paths, for this user first.
/// Where the browser is installed.
pub fn installed(browser: Browser) -> Option<PathBuf> {
    app_path(known(browser).exe)
}

fn app_path(exe: &str) -> Option<PathBuf> {
    let key = HSTRING::from(format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}"
    ));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|root| default_value(root, &key))
        .map(|path| PathBuf::from(expand(path.trim_matches('"'))))
        .find(|path| path.is_file())
}

fn default_value(root: HKEY, key: &HSTRING) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut bytes = size_of_val(&buffer) as u32;
    // SAFETY: `bytes` is the buffer's size. RRF_RT_REG_SZ guarantees a terminated string.
    let status = unsafe {
        RegGetValueW(
            root,
            key,
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let length = (bytes as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..length])).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_profiles_in_order() {
        let state = r#"{"profile":{"info_cache":{
            "Profile 10":{"name":"Ten"},"Profile 2":{"name":" "},"Default":{"name":"Été"}}}}"#;
        let profiles = parse_profiles(Browser::Brave, state).unwrap();
        let names: Vec<_> = profiles
            .iter()
            .map(|p| (p.folder.as_str(), p.name.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Default", "Été"),
                ("Profile 2", "Profile 2"),
                ("Profile 10", "Ten")
            ]
        );
        assert!(parse_profiles(Browser::Brave, "{}").is_none());
        assert!(parse_profiles(Browser::Brave, "oops").is_none());
    }
}
