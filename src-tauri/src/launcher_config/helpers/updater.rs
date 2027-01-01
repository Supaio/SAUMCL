use serde_json::Value;
use sjmcl_types::error::{SJMCLError, SJMCLResult};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};
use tauri_plugin_http::reqwest;

use crate::launcher_config::models::{BuildType, LauncherConfig, LauncherConfigError};
use crate::tasks::PTaskParam;
use crate::tasks::commands::schedule_progressive_task_group;
use crate::tasks::download::DownloadParam;
#[cfg(target_os = "windows")]
use crate::utils::fs::calculate_sha256;

const UPDATE_FEED_SOURCES: &[&[&str]] = &[
  &[
    "https://github.com/Supaio/SAUMCL/releases/latest/download/updates.json",
    "https://api.github.com/repos/Supaio/SAUMCL/releases?per_page=10",
  ],
  &[
    "https://gitlab.com/Supaio/saumcl/-/releases/permalink/latest/downloads/updates.json",
    "https://gitlab.com/api/v4/projects/88266251/releases/permalink/latest/downloads/updates.json",
  ],
];

pub fn is_indev_version(version: &str) -> bool {
  version.ends_with("-indev") || version.ends_with("-indev.gl")
}

pub fn supports_launcher_updates(build_type: &BuildType, version: &str) -> bool {
  (build_type == &BuildType::Release
    || (build_type == &BuildType::TestBuild && is_indev_version(version)))
    && semver::Version::parse(version).is_ok()
}

fn release_version(release: &Value) -> Option<semver::Version> {
  let tag = release.get("tag_name")?.as_str()?;
  let version = match tag.strip_prefix("indev-") {
    Some(number) => format!("{number}-indev"),
    None => tag.strip_prefix('v').unwrap_or(tag).to_string(),
  };
  semver::Version::parse(&version).ok()
}

// Generate the new version filename on remote origin according to the current os, arch and is_portable
fn build_resource_filename(ver: &str, os: &str, arch: &str, is_portable: bool) -> String {
  let arch = if arch == "x86" { "i686" } else { arch };
  let suffix = match os {
    "windows" => {
      if is_portable {
        "_portable.exe"
      } else {
        "_setup.exe"
      }
    }
    "linux" => "_portable",
    "macos" => ".app.tar.gz",
    _ => "",
  };
  format!("SAUMCL_{}_{}_{}{}", ver, os, arch, suffix)
}

fn release_asset<'a>(
  release: &'a Value,
  version: &semver::Version,
  os: &str,
  arch: &str,
  is_portable: bool,
) -> Option<&'a Value> {
  let legacy_name = build_resource_filename(&version.to_string(), os, arch, is_portable);
  let portable_name = match (os, arch, is_portable) {
    ("windows", "x86_64", true) => Some("SAUMCL.exe"),
    ("linux", "x86_64", _) => Some("SAUMCL"),
    _ => None,
  };
  release.get("assets")?.as_array()?.iter().find(|asset| {
    let name = asset.get("name").and_then(Value::as_str);
    let url = asset
      .get("browser_download_url")
      .and_then(Value::as_str)
      .and_then(|value| url::Url::parse(value).ok());
    (name == Some(legacy_name.as_str()) || portable_name.is_some_and(|value| name == Some(value)))
      && asset.get("state").and_then(Value::as_str) == Some("uploaded")
      && asset.get("size").and_then(Value::as_u64).unwrap_or(0) > 0
      && url.is_some_and(|url| official_asset_url(&url))
  })
}

fn official_asset_url(url: &url::Url) -> bool {
  url.scheme() == "https"
    && url.username().is_empty()
    && url.password().is_none()
    && url.port().is_none()
    && match url.host_str() {
      Some("github.com") => url.path().starts_with("/Supaio/SAUMCL/releases/download/"),
      Some("gitlab.com") => {
        url
          .path()
          .starts_with("/api/v4/projects/88266251/packages/generic/saumcl/")
          || url.path().starts_with("/Supaio/saumcl/-/releases/")
      }
      _ => false,
    }
}

fn valid_sha256(value: &str) -> bool {
  value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn manifest_hash(manifest: &str, filename: &str) -> Option<String> {
  let mut matches = manifest.lines().filter_map(|line| {
    let (hash, name) = line.split_once(char::is_whitespace)?;
    let name = name.trim_start().trim_start_matches('*');
    (name == filename && valid_sha256(hash)).then(|| hash.to_ascii_lowercase())
  });
  let hash = matches.next()?;
  matches.next().is_none().then_some(hash)
}

async fn release_sha256(
  client: &reqwest::Client,
  asset: &Value,
  url: &url::Url,
  filename: &str,
) -> Option<String> {
  if let Some(hash) = asset["digest"]
    .as_str()
    .and_then(|digest| digest.strip_prefix("sha256:"))
    .filter(|hash| valid_sha256(hash))
  {
    return Some(hash.to_ascii_lowercase());
  }
  let manifest = url.join("SHA256SUMS.txt").ok()?;
  if !official_asset_url(&manifest) {
    return None;
  }
  let mut response = client
    .get(manifest)
    .header("User-Agent", "SAUMCL")
    .timeout(Duration::from_secs(10))
    .send()
    .await
    .ok()?
    .error_for_status()
    .ok()?;
  let mut data = Vec::new();
  while let Some(bytes) = response.chunk().await.ok()? {
    if data.len() + bytes.len() > 64 * 1024 {
      return None;
    }
    data.extend_from_slice(&bytes);
  }
  manifest_hash(
    std::str::from_utf8(&data)
      .ok()?
      .trim_start_matches('\u{feff}'),
    filename,
  )
}

fn select_release<'a>(
  releases: &'a Value,
  current: &semver::Version,
  os: &str,
  arch: &str,
  is_portable: bool,
) -> Option<(&'a Value, semver::Version, &'a Value)> {
  releases
    .as_array()?
    .iter()
    .filter(|release| release.get("draft").and_then(Value::as_bool) != Some(true))
    .filter_map(|release| {
      let version = release_version(release)?;
      if current.pre.is_empty()
        && (!version.pre.is_empty()
          || release.get("prerelease").and_then(Value::as_bool) == Some(true))
      {
        return None;
      }
      let asset = release_asset(release, &version, os, arch, is_portable)?;
      Some((release, version, asset))
    })
    .max_by(|(_, left, _), (_, right, _)| left.cmp(right))
}

async fn fetch_releases(client: &reqwest::Client) -> SJMCLResult<Value> {
  fetch_releases_from_sources(client, UPDATE_FEED_SOURCES).await
}

async fn fetch_releases_from_sources(
  client: &reqwest::Client,
  sources: &[&[&str]],
) -> SJMCLResult<Value> {
  let mut combined = Vec::new();
  // Compare both repositories so a reachable, older mirror cannot hide a newer release.
  // Each source tries its public feed first; API calls are only a fallback.
  for endpoints in sources {
    if let Ok(Value::Array(releases)) = fetch_releases_from(client, endpoints).await {
      combined.extend(releases);
    }
  }
  if combined.is_empty() {
    Err(LauncherConfigError::FetchError.into())
  } else {
    Ok(Value::Array(combined))
  }
}

async fn fetch_releases_from(client: &reqwest::Client, endpoints: &[&str]) -> SJMCLResult<Value> {
  for endpoint in endpoints {
    let response = client
      .get(*endpoint)
      .header("Accept", "application/json")
      .header("User-Agent", "SAUMCL")
      .timeout(Duration::from_secs(10))
      .send()
      .await;
    if let Ok(response) = response.and_then(reqwest::Response::error_for_status) {
      if let Ok(releases) = response.json::<Value>().await {
        if releases
          .as_array()
          .is_some_and(|entries| entries.iter().any(|entry| release_version(entry).is_some()))
        {
          return Ok(releases);
        }
      }
    }
  }
  Err(LauncherConfigError::FetchError.into())
}

async fn available_download_url(
  client: &reqwest::Client,
  candidates: &[url::Url],
) -> SJMCLResult<url::Url> {
  for url in candidates {
    if let Ok(response) = client
      .head(url.clone())
      .header("User-Agent", "SAUMCL")
      .timeout(Duration::from_secs(10))
      .send()
      .await
    {
      if response.status().is_success() {
        return Ok(url.clone());
      }
    }
  }
  Err(LauncherConfigError::FetchError.into())
}

// Generate the new filename on the local disk.
// If old_name contains old_version, replace the first occurrence with new_version.
// Otherwise, keep the old_name unchanged.
fn build_local_new_filename(old_name: &str, old_version: &str, new_version: &str) -> String {
  if let Some(idx) = old_name.find(old_version) {
    let mut s = String::with_capacity(old_name.len() - old_version.len() + new_version.len());
    s.push_str(&old_name[..idx]);
    s.push_str(new_version);
    s.push_str(&old_name[idx + old_version.len()..]);
    s
  } else {
    old_name.to_string()
  }
}

pub async fn fetch_latest_version(
  app: &AppHandle,
) -> SJMCLResult<Option<(String, String, String, String)>> {
  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let (current_version, os, arch, is_portable) = {
    let config_state = config_binding.lock()?;
    (
      config_state.basic_info.launcher_version.clone(),
      config_state.basic_info.os_type.clone(),
      config_state.basic_info.arch.clone(),
      config_state.basic_info.is_portable,
    )
  };
  let client = app.state::<reqwest::Client>();
  let current =
    semver::Version::parse(&current_version).map_err(|_| LauncherConfigError::FetchError)?;
  let releases = fetch_releases(&client).await?;
  Ok(
    select_release(&releases, &current, &os, &arch, is_portable).map(
      |(release, version, asset)| {
        (
          version.to_string(),
          asset["name"].as_str().unwrap().to_string(),
          release["body"].as_str().unwrap_or_default().to_string(),
          release["published_at"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        )
      },
    ),
  )
}

pub async fn download_target_version(
  app: &AppHandle,
  version: String,
  fname: String,
) -> SJMCLResult<()> {
  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let (download_cache_dir, os, arch, is_portable) = {
    let config_state = config_binding.lock()?;
    (
      config_state.download.cache.directory.clone(),
      config_state.basic_info.os_type.clone(),
      config_state.basic_info.arch.clone(),
      config_state.basic_info.is_portable,
    )
  };

  let client = app.state::<reqwest::Client>();

  let wanted = semver::Version::parse(&version).map_err(|_| LauncherConfigError::FetchError)?;
  let releases = fetch_releases(&client).await?;
  let candidates: Vec<(&Value, url::Url)> = releases
    .as_array()
    .unwrap()
    .iter()
    .filter(|release| release.get("draft").and_then(Value::as_bool) != Some(true))
    .filter(|release| release_version(release).as_ref() == Some(&wanted))
    .filter_map(|release| release_asset(release, &wanted, &os, &arch, is_portable))
    .filter(|asset| asset["name"].as_str() == Some(fname.as_str()))
    .filter_map(|asset| {
      Some((
        asset,
        url::Url::parse(asset["browser_download_url"].as_str()?).ok()?,
      ))
    })
    .collect();
  let (url, dest, sha256) = if os == "windows" {
    let mut verified = None;
    for (asset, url) in candidates {
      if let Some(hash) = release_sha256(&client, asset, &url, &fname).await
        && available_download_url(&client, std::slice::from_ref(&url))
          .await
          .is_ok()
      {
        verified = Some((url, hash));
        break;
      }
    }
    let (url, hash) = verified.ok_or(LauncherConfigError::UpdateChecksumUnavailable)?;
    let dest = download_cache_dir
      .join("launcher-updates")
      .join(wanted.to_string())
      .join(&fname);
    fs::create_dir_all(dest.parent().unwrap())?;
    fs::write(dest.with_extension("sha256"), &hash)?;
    (url, dest, Some(hash))
  } else {
    let urls = candidates
      .into_iter()
      .map(|(_, url)| url)
      .collect::<Vec<_>>();
    let url = available_download_url(&client, &urls).await?;
    (url, download_cache_dir.join(&fname), None)
  };
  schedule_progressive_task_group(
    app.clone(),
    format!("launcher-update?{fname}&{wanted}"),
    vec![PTaskParam::Download(DownloadParam {
      src: url,
      dest,
      filename: Some(fname),
      sha1: None,
      sha256,
    })],
    true,
  )
  .await?;
  Ok(())
}

#[cfg(target_os = "windows")]
pub async fn install_update_windows(
  app: &AppHandle,
  downloaded_filename: String,
  version: Option<String>,
  restart: bool,
) -> SJMCLResult<()> {
  use std::os::windows::process::CommandExt;

  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let (old_version, cache_dir, arch, is_portable) = {
    let config_state = config_binding.lock()?;
    (
      config_state.basic_info.launcher_version.clone(),
      config_state.download.cache.directory.clone(),
      config_state.basic_info.arch.clone(),
      config_state.basic_info.is_portable,
    )
  };
  let new_version = version
    .and_then(|version| semver::Version::parse(&version).ok())
    .filter(|version| semver::Version::parse(&old_version).is_ok_and(|old| version > &old))
    .ok_or(LauncherConfigError::UpdateChecksumUnavailable)?
    .to_string();
  let expected_name = build_resource_filename(&new_version, "windows", &arch, is_portable);
  if downloaded_filename != expected_name
    && !(is_portable && arch == "x86_64" && downloaded_filename == "SAUMCL.exe")
  {
    return Err(LauncherConfigError::UpdateChecksumUnavailable.into());
  }
  let downloaded_path = cache_dir
    .join("launcher-updates")
    .join(&new_version)
    .join(downloaded_filename);
  let hash = fs::read_to_string(downloaded_path.with_extension("sha256"))
    .ok()
    .filter(|hash| valid_sha256(hash))
    .ok_or(LauncherConfigError::UpdateChecksumUnavailable)?;
  let path_for_check = downloaded_path.clone();
  let actual_hash = tauri::async_runtime::spawn_blocking(move || calculate_sha256(&path_for_check))
    .await
    .map_err(|error| SJMCLError(error.to_string()))??;
  if !actual_hash.eq_ignore_ascii_case(&hash) {
    return Err(LauncherConfigError::UpdateChecksumMismatch.into());
  }
  let cur_exe = std::env::current_exe()?;

  if is_portable {
    // Portable: replace current exe with the newly downloaded one via a temp cmd script.
    let cur_dir = cur_exe
      .parent()
      .ok_or_else(|| SJMCLError("No parent dir for exe".to_string()))?;
    let old_name = cur_exe
      .file_name()
      .and_then(|s| s.to_str())
      .ok_or_else(|| SJMCLError("Invalid exe name".to_string()))?
      .to_string();

    let target_name = build_local_new_filename(&old_name, &old_version, &new_version);
    let target = cur_dir.join(target_name);
    let pid = std::process::id().to_string();
    let restart_flag = if restart { "1" } else { "0" };

    // write and execute a PowerShell script to wait -> replace -> start -> cleanup
    let script_path = app
      .path()
      .resolve::<PathBuf>("update.ps1".into(), BaseDirectory::AppCache)?;
    fs::write(&script_path, include_bytes!("portable-update.ps1"))?;
    let _ = Command::new("powershell.exe")
      .arg("-NoProfile")
      .arg("-ExecutionPolicy")
      .arg("Bypass")
      .arg("-File")
      .arg(&script_path)
      .arg(&pid)
      .arg(&downloaded_path)
      .arg(&target)
      .arg(&cur_exe)
      .arg(restart_flag)
      .arg(&hash)
      .creation_flags(0x08000000)
      .spawn()?;

    if restart {
      app.exit(0);
    }
    Ok(())
  } else {
    // Installed (NSIS): run the downloaded installer directly.
    if restart {
      let _ = Command::new(&downloaded_path)
        .args(["/UPDATE", "/P"])
        .creation_flags(0x08000000)
        .spawn()?;
      app.exit(0);
    }
    Ok(())
  }
}

#[cfg(target_os = "macos")]
pub async fn install_update_macos(
  app: &AppHandle,
  downloaded_filename: String,
  restart: bool,
) -> SJMCLResult<()> {
  use std::ffi::OsStr;

  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let (old_version, downloaded_path, new_version) = {
    let config_state = config_binding.lock()?;
    (
      config_state.basic_info.launcher_version.clone(),
      config_state
        .download
        .cache
        .directory
        .join(&downloaded_filename),
      downloaded_filename
        .clone()
        .split('_')
        .nth(1)
        .map(|s| s.to_string())
        .unwrap_or_else(|| config_state.basic_info.launcher_version.clone()),
    )
  };
  let cur_exe = std::env::current_exe()?;

  // find app bundle folder by walking up from executable
  let app_bundle = cur_exe
    .ancestors()
    .find(|p| p.extension().and_then(OsStr::to_str) == Some("app"))
    .ok_or_else(|| SJMCLError("Not inside .app bundle".to_string()))?
    .to_path_buf();
  let app_dir = app_bundle
    .parent()
    .ok_or_else(|| SJMCLError("No parent dir for .app".to_string()))?
    .to_path_buf();
  let old_name = app_bundle
    .file_name()
    .and_then(|s| s.to_str())
    .ok_or_else(|| SJMCLError("Invalid .app name".to_string()))?
    .to_string();

  let target_name = build_local_new_filename(&old_name, &old_version, &new_version);
  let target_app = app_dir.join(target_name);
  let pid = std::process::id().to_string();
  let restart_flag = if restart { "1" } else { "0" };

  // write and execute a bash script to wait -> replace -> start -> cleanup
  let script_path = app
    .path()
    .resolve::<PathBuf>("update.sh".to_string().into(), BaseDirectory::AppCache)?;

  let script_content = r#"#!/bin/bash
set -e
PID="$1"
DOWNLOADED="$2"
TARGET_APP="$3"
OLD_APP="$4"
RESTART="$5"

# wait until current process exits
while kill -0 $PID 2>/dev/null; do sleep 0.2; done

TMPDIR="$(mktemp -d)"
tar -xzf "$DOWNLOADED" -C "$TMPDIR"
NEW_APP="$(find "$TMPDIR" -maxdepth 1 -name "*.app" | head -n 1)"
if [ -z "$NEW_APP" ]; then
  echo "No .app found in archive" >&2
  exit 1
fi

rm -rf "$TARGET_APP" || true
rm -rf "$OLD_APP" || true
mv "$NEW_APP" "$TARGET_APP"

if [ "$RESTART" = "1" ]; then
  open -a "$TARGET_APP"
fi

rm -rf "$TMPDIR" || true
"#;

  fs::write(&script_path, script_content.as_bytes())?;
  let _ = Command::new("chmod").arg("+x").arg(&script_path).status();
  let _ = Command::new("bash")
    .arg(&script_path)
    .arg(&pid)
    .arg(&downloaded_path)
    .arg(&target_app)
    .arg(&app_bundle)
    .arg(restart_flag)
    .spawn()?;

  if restart {
    app.exit(0);
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  #[test]
  fn release_checksums_must_match_the_exact_filename_and_be_unambiguous() {
    let hash = "a".repeat(64);
    let manifest = format!("{hash}  SAUMCL\n{hash} *SAUMCL.exe\n");
    assert_eq!(super::manifest_hash(&manifest, "SAUMCL.exe"), Some(hash));
    assert_eq!(super::manifest_hash(&manifest, "other.exe"), None);
    assert_eq!(
      super::manifest_hash("12345  SAUMCL.exe", "SAUMCL.exe"),
      None
    );
    assert_eq!(
      super::manifest_hash(&manifest.repeat(2), "SAUMCL.exe"),
      None
    );
  }

  use serde_json::{Value, json};
  use std::io::{Read, Write};
  use std::net::TcpListener;
  use std::thread;
  use std::time::Duration;
  use tauri_plugin_http::reqwest;

  use crate::launcher_config::helpers::updater::{
    available_download_url, build_local_new_filename, build_resource_filename, fetch_releases_from,
    fetch_releases_from_sources, release_asset, release_version, select_release,
    supports_launcher_updates,
  };
  use crate::launcher_config::models::BuildType;

  fn release(tag: &str, prerelease: bool, filename: &str) -> Value {
    json!({
      "tag_name": tag,
      "prerelease": prerelease,
      "draft": false,
      "assets": [{
        "name": filename,
        "state": "uploaded",
        "size": 1024,
        "browser_download_url": format!(
          "https://gitlab.com/Supaio/saumcl/-/releases/{tag}/downloads/{filename}"
        )
      }]
    })
  }

  fn update_server(responses: Vec<(u16, String)>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
      for (index, (status, body)) in responses.into_iter().enumerate() {
        let (mut stream, _) = listener.accept().unwrap();
        stream
          .set_read_timeout(Some(Duration::from_secs(5)))
          .unwrap();
        let mut request = [0; 4096];
        let length = stream.read(&mut request).unwrap();
        let path = if index == 0 { "/" } else { "/fallback" };
        assert!(
          String::from_utf8_lossy(&request[..length]).starts_with(&format!("GET {path} HTTP/"))
        );
        write!(
          stream,
          "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
          body.len()
        )
        .unwrap();
      }
    });
    (address, server)
  }

  #[tokio::test]
  async fn published_feed_works_without_contacting_the_api() {
    let feed = json!([release("v19.2.0-indev", false, "SAUMCL.exe")]);
    let (address, server) = update_server(vec![(200, feed.to_string())]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let releases = fetch_releases_from(&client, &[&address, "http://127.0.0.1:1"])
      .await
      .unwrap();
    let current = semver::Version::parse("19.1.0-indev").unwrap();
    let (_, version, asset) =
      select_release(&releases, &current, "windows", "x86_64", true).unwrap();
    assert_eq!(version.to_string(), "19.2.0-indev");
    assert_eq!(asset["name"], "SAUMCL.exe");
    server.join().unwrap();
  }

  #[tokio::test]
  async fn rate_limited_source_falls_back_to_available_feed() {
    let feed = json!([release("v19.2.0-indev", false, "SAUMCL.exe")]);
    let (address, server) = update_server(vec![
      (
        403,
        json!({"message": "API rate limit exceeded"}).to_string(),
      ),
      (200, feed.to_string()),
    ]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let backup = format!("{address}/fallback");
    let releases = fetch_releases_from(&client, &[&address, &backup])
      .await
      .unwrap();
    assert_eq!(releases, feed);
    server.join().unwrap();
  }

  #[tokio::test]
  async fn invalid_feed_falls_back_instead_of_hiding_updates() {
    for invalid in ["not JSON", "{}", "[]", "[{\"tag_name\":\"not-a-version\"}]"] {
      let feed = json!([release("v19.2.0-indev", false, "SAUMCL.exe")]);
      let (address, server) =
        update_server(vec![(200, invalid.to_string()), (200, feed.to_string())]);
      let client = reqwest::Client::builder().no_proxy().build().unwrap();
      let backup = format!("{address}/fallback");
      assert_eq!(
        fetch_releases_from(&client, &[&address, &backup])
          .await
          .unwrap(),
        feed
      );
      server.join().unwrap();
    }
  }

  #[tokio::test]
  async fn unavailable_sources_report_failure_instead_of_up_to_date() {
    let (address, server) = update_server(vec![(403, "{}".to_string()), (429, "{}".to_string())]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let backup = format!("{address}/fallback");
    assert!(
      fetch_releases_from(&client, &[&address, &backup])
        .await
        .is_err()
    );
    server.join().unwrap();
  }

  #[tokio::test]
  async fn unreachable_source_uses_the_next_endpoint() {
    let feed = json!([release("v19.2.0-indev", false, "SAUMCL.exe")]);
    let (address, server) = update_server(vec![(200, feed.to_string())]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
      fetch_releases_from(&client, &["http://127.0.0.1:1", &address])
        .await
        .unwrap(),
      feed
    );
    server.join().unwrap();
  }

  #[test]
  fn indev_builds_can_check_updates_without_enabling_other_test_builds() {
    assert!(supports_launcher_updates(
      &BuildType::TestBuild,
      "19.3.0-indev.gl"
    ));
    assert!(supports_launcher_updates(
      &BuildType::TestBuild,
      "19.0.1-indev"
    ));
    assert!(supports_launcher_updates(&BuildType::Release, "19.0.1"));
    for build_type in [BuildType::Dev, BuildType::Nightly, BuildType::Beta] {
      assert!(!supports_launcher_updates(&build_type, "19.0.1-indev"));
    }
    assert!(!supports_launcher_updates(&BuildType::TestBuild, "0.0.1"));
    assert!(!supports_launcher_updates(&BuildType::Release, "invalid"));
  }

  #[test]
  fn github_tags_resolve_to_comparable_versions() {
    for tag in ["indev-19.0.1", "v19.0.1-indev", "19.0.1-indev"] {
      assert_eq!(
        release_version(&release(tag, true, "SAUMCL.exe"))
          .unwrap()
          .to_string(),
        "19.0.1-indev"
      );
    }
    assert!(release_version(&release("nightly", true, "SAUMCL.exe")).is_none());
  }

  #[test]
  fn indev_updates_use_semantic_order_and_skip_unavailable_releases() {
    let mut draft = release("indev-99.0.0", true, "SAUMCL.exe");
    draft["draft"] = json!(true);
    let mut uploading = release("indev-98.0.0", true, "SAUMCL.exe");
    uploading["assets"][0]["state"] = json!("new");
    let releases = json!([
      release("indev-19.0.2", true, "SAUMCL.exe"),
      draft,
      uploading,
      release("indev-19.0.10", true, "SAUMCL.exe"),
      release("indev-20.0.0", true, "SHA256SUMS.txt")
    ]);
    let current = semver::Version::parse("19.0.1-indev").unwrap();
    let (_, version, asset) =
      select_release(&releases, &current, "windows", "x86_64", true).unwrap();
    assert_eq!(version.to_string(), "19.0.10-indev");
    assert_eq!(asset["name"], "SAUMCL.exe");
    assert_eq!(
      asset["browser_download_url"],
      "https://gitlab.com/Supaio/saumcl/-/releases/indev-19.0.10/downloads/SAUMCL.exe"
    );
  }

  #[test]
  fn gitlab_migration_updates_sort_after_the_original_indev_version() {
    let releases = json!([
      release("v19.3.0-indev.gl", false, "SAUMCL.exe"),
      release("v19.3.0-indev", false, "SAUMCL.exe")
    ]);
    let current = semver::Version::parse("19.3.0-indev").unwrap();
    let (_, version, _) = select_release(&releases, &current, "windows", "x86_64", true).unwrap();
    assert!(version > current);
    assert_eq!(version.to_string(), "19.3.0-indev.gl");
  }

  #[test]
  fn own_gitlab_package_downloads_are_accepted() {
    let version = semver::Version::parse("19.3.0-indev.gl").unwrap();
    let mut value = release("v19.3.0-indev.gl", false, "SAUMCL.exe");
    value["assets"][0]["browser_download_url"] = json!(
      "https://gitlab.com/api/v4/projects/88266251/packages/generic/saumcl/19.3.0-indev.gl/SAUMCL.exe"
    );
    assert!(release_asset(&value, &version, "windows", "x86_64", true).is_some());
  }

  #[test]
  fn own_github_downloads_and_new_indev_versions_are_accepted() {
    let version = semver::Version::parse("19.4.0-indev").unwrap();
    let mut value = release("v19.4.0-indev", false, "SAUMCL.exe");
    value["assets"][0]["browser_download_url"] =
      json!("https://github.com/Supaio/SAUMCL/releases/download/v19.4.0-indev/SAUMCL.exe");
    assert!(release_asset(&value, &version, "windows", "x86_64", true).is_some());
    assert!(version > semver::Version::parse("19.3.0-indev.gl").unwrap());
  }

  #[tokio::test]
  async fn older_reachable_mirror_does_not_hide_the_newer_release() {
    let old = json!([release("v19.3.0-indev.gl", false, "SAUMCL.exe")]);
    let new = json!([release("v19.4.0-indev", false, "SAUMCL.exe")]);
    let (first, first_server) = update_server(vec![(200, old.to_string())]);
    let (second, second_server) = update_server(vec![(200, new.to_string())]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let releases = fetch_releases_from_sources(&client, &[&[&first], &[&second]])
      .await
      .unwrap();
    let current = semver::Version::parse("19.3.0-indev.gl").unwrap();
    let (_, version, _) = select_release(&releases, &current, "windows", "x86_64", true).unwrap();
    assert_eq!(version.to_string(), "19.4.0-indev");
    first_server.join().unwrap();
    second_server.join().unwrap();
  }

  #[tokio::test]
  async fn one_failed_repository_still_uses_the_other_repository() {
    let feed = json!([release("v19.4.0-indev", false, "SAUMCL.exe")]);
    let (first, first_server) = update_server(vec![(403, "{}".into())]);
    let (second, second_server) = update_server(vec![(200, feed.to_string())]);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    assert_eq!(
      fetch_releases_from_sources(&client, &[&[&first], &[&second]])
        .await
        .unwrap(),
      feed
    );
    first_server.join().unwrap();
    second_server.join().unwrap();
  }

  #[tokio::test]
  async fn download_probe_uses_the_available_mirror() {
    let (first, first_server) = head_server(404);
    let (second, second_server) = head_server(200);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let candidates = [
      url::Url::parse(&first).unwrap(),
      url::Url::parse(&second).unwrap(),
    ];
    assert_eq!(
      available_download_url(&client, &candidates).await.unwrap(),
      candidates[1]
    );
    first_server.join().unwrap();
    second_server.join().unwrap();
  }

  fn head_server(status: u16) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
      let (mut stream, _) = listener.accept().unwrap();
      stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
      let mut request = [0; 4096];
      let length = stream.read(&mut request).unwrap();
      assert!(String::from_utf8_lossy(&request[..length]).starts_with("HEAD / HTTP/"));
      write!(
        stream,
        "HTTP/1.1 {status} Test\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
      )
      .unwrap();
    });
    (address, server)
  }

  #[test]
  fn stable_clients_skip_prereleases() {
    let releases = json!([
      release("indev-20.0.0", true, "SAUMCL.exe"),
      release("v19.0.2", false, "SAUMCL.exe")
    ]);
    let current = semver::Version::parse("19.0.1").unwrap();
    let (_, version, _) = select_release(&releases, &current, "windows", "x86_64", true).unwrap();
    assert_eq!(version.to_string(), "19.0.2");
  }

  #[test]
  fn portable_assets_are_not_offered_to_other_architectures_or_installers() {
    let release = release("indev-19.0.2", true, "SAUMCL.exe");
    let version = semver::Version::parse("19.0.2-indev").unwrap();
    assert!(release_asset(&release, &version, "windows", "x86_64", true).is_some());
    assert!(release_asset(&release, &version, "windows", "aarch64", true).is_none());
    assert!(release_asset(&release, &version, "windows", "x86_64", false).is_none());
  }

  #[test]
  fn unsafe_or_empty_release_assets_are_rejected() {
    let version = semver::Version::parse("19.0.2-indev").unwrap();
    for url in [
      "https://example.invalid/SAUMCL.exe",
      "http://github.com/Supaio/SAUMCL/releases/download/indev-19.0.2/SAUMCL.exe",
      "https://github.com/other/project/releases/download/indev-19.0.2/SAUMCL.exe",
      "http://gitlab.com/Supaio/saumcl/-/releases/v19.3.0-indev.gl/downloads/SAUMCL.exe",
      "https://gitlab.com/other/project/-/releases/v19.3.0-indev.gl/downloads/SAUMCL.exe",
      "https://gitlab.com/api/v4/projects/1/packages/generic/saumcl/19.3.0-indev.gl/SAUMCL.exe",
    ] {
      let mut value = release("indev-19.0.2", true, "SAUMCL.exe");
      value["assets"][0]["browser_download_url"] = json!(url);
      assert!(release_asset(&value, &version, "windows", "x86_64", true).is_none());
    }
    let mut empty = release("indev-19.0.2", true, "SAUMCL.exe");
    empty["assets"][0]["size"] = json!(0);
    assert!(release_asset(&empty, &version, "windows", "x86_64", true).is_none());
  }

  #[test]
  fn release_filenames_match_saumcl_distribution_artifacts() {
    for (os, arch, portable, expected) in [
      (
        "windows",
        "x86_64",
        true,
        "SAUMCL_0.1.0_windows_x86_64_portable.exe",
      ),
      (
        "windows",
        "x86_64",
        false,
        "SAUMCL_0.1.0_windows_x86_64_setup.exe",
      ),
      ("linux", "x86", true, "SAUMCL_0.1.0_linux_i686_portable"),
      (
        "macos",
        "aarch64",
        false,
        "SAUMCL_0.1.0_macos_aarch64.app.tar.gz",
      ),
    ] {
      assert_eq!(
        build_resource_filename("0.1.0", os, arch, portable),
        expected
      );
    }
  }

  #[test]
  fn portable_update_preserves_the_saumcl_name() {
    assert_eq!(
      build_local_new_filename("SAUMCL_0.1.0_windows_x86_64_portable.exe", "0.1.0", "0.2.0"),
      "SAUMCL_0.2.0_windows_x86_64_portable.exe"
    );
    assert_eq!(
      build_local_new_filename("SAUMCL.exe", "0.1.0", "0.2.0"),
      "SAUMCL.exe"
    );
  }
}
