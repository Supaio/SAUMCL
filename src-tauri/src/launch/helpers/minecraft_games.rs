use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;
use windows::ApplicationModel::Core::AppListEntry;
use windows::Management::Deployment::{PackageManager, PackageTypes};
use windows::core::{HSTRING, h};
use winreg::RegKey;
use winreg::enums::{
  HKEY_CLASSES_ROOT, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Game {
  Dungeons,
  Dungeons2,
  Legends,
  StoryMode,
  StoryMode2,
}

impl Game {
  const ALL: [Self; 5] = [
    Self::Dungeons,
    Self::Dungeons2,
    Self::Legends,
    Self::StoryMode,
    Self::StoryMode2,
  ];

  // Only accept known games from the WebView. Never accept a path, URL or launch arguments.
  fn ids(self) -> (u32, Option<&'static HSTRING>) {
    match self {
      Self::Dungeons => (1672970, Some(h!("Microsoft.Lovika_8wekyb3d8bbwe"))),
      Self::Dungeons2 => (
        1912410,
        Some(h!("Microsoft.MinecraftDungeons2_8wekyb3d8bbwe")),
      ),
      Self::Legends => (1928870, Some(h!("Microsoft.BadgerWin10_8wekyb3d8bbwe"))),
      Self::StoryMode => (
        376870,
        Some(h!(
          "TelltaleGames.MinecraftStoryMode-ATelltaleGamesSer_4p9dzwrngadje"
        )),
      ),
      Self::StoryMode2 => (639170, None),
    }
  }
}

#[derive(Serialize)]
pub struct GameInfo {
  game: Game,
  status: &'static str,
}

enum Installation {
  Store(AppListEntry),
  Steam(u32),
  Incomplete,
  Missing,
  Error,
}

pub(super) fn store_entry(family: &HSTRING) -> windows::core::Result<Option<AppListEntry>> {
  let packages = PackageManager::new()?
    .FindPackagesByUserSecurityIdPackageFamilyNameWithPackageTypes(
      &HSTRING::new(),
      family,
      PackageTypes::Main,
    )?;
  let iter = packages.First()?;
  if !iter.HasCurrent()? {
    return Ok(None);
  }

  // Resolve the registered Start entry instead of assuming an executable path or app ID.
  let entries = iter.Current()?.GetAppListEntriesAsync()?.get()?;
  entries.GetAt(0).map(Some)
}

fn steam_manifest_ready(manifest: &str, app_id: u32, directory: &str) -> bool {
  let value = |key: &str| {
    manifest.lines().find_map(|line| {
      let mut parts = line.split('"');
      if parts.nth(1)? == key {
        parts.nth(1)
      } else {
        None
      }
    })
  };
  // Steam creates the uninstall entry and an empty directory before downloading any files.
  const FULLY_INSTALLED: u32 = 4;
  value("appid").and_then(|s| s.parse().ok()) == Some(app_id)
    && value("installdir").is_some_and(|name| name.eq_ignore_ascii_case(directory))
    && value("StateFlags")
      .and_then(|s| s.parse::<u32>().ok())
      .is_some_and(|flags| flags & FULLY_INSTALLED != 0)
    && value("SizeOnDisk")
      .and_then(|s| s.parse::<u64>().ok())
      .is_some_and(|bytes| bytes > 0)
}

fn steam_installation(app_id: u32) -> Installation {
  let key = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Steam App {app_id}");
  let Some(location) = [KEY_WOW64_64KEY, KEY_WOW64_32KEY]
    .into_iter()
    .find_map(|view| {
      RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(&key, KEY_READ | view)
        .ok()?
        .get_value::<String, _>("InstallLocation")
        .ok()
    })
  else {
    return Installation::Missing;
  };
  let path = Path::new(&location);
  let Some((library, name)) = path
    .parent()
    .and_then(Path::parent)
    .zip(path.file_name().and_then(|s| s.to_str()))
  else {
    return Installation::Incomplete;
  };
  if !path.is_absolute()
    || !fs::read_dir(path).is_ok_and(|mut files| files.next().is_some_and(|file| file.is_ok()))
    || !fs::read_to_string(library.join(format!("appmanifest_{app_id}.acf")))
      .is_ok_and(|manifest| steam_manifest_ready(&manifest, app_id, name))
  {
    return Installation::Incomplete;
  }
  if RegKey::predef(HKEY_CLASSES_ROOT)
    .open_subkey(r"steam\shell\open\command")
    .is_err()
  {
    return Installation::Error;
  }
  Installation::Steam(app_id)
}

fn resolve(game: Game) -> Installation {
  let (app_id, family) = game.ids();
  let store = family.map(store_entry);
  if let Some(Ok(Some(entry))) = store {
    return Installation::Store(entry);
  }
  match steam_installation(app_id) {
    Installation::Missing if matches!(store, Some(Err(_))) => Installation::Error,
    other => other,
  }
}

pub fn list() -> Vec<GameInfo> {
  Game::ALL
    .into_iter()
    .map(|game| GameInfo {
      game,
      status: match resolve(game) {
        Installation::Store(_) => "store",
        Installation::Steam(_) => "steam",
        Installation::Incomplete => "incomplete",
        Installation::Missing => "missing",
        Installation::Error => "error",
      },
    })
    .collect()
}

pub fn launch(app: &AppHandle, game: Game) -> Result<(), &'static str> {
  // Recheck at click time in case the user uninstalled the game with the menu open.
  match resolve(game) {
    Installation::Store(entry) => match entry.LaunchAsync().and_then(|op| op.get()) {
      Ok(true) => Ok(()),
      _ => Err("GAME_LAUNCH_FAILED"),
    },
    Installation::Steam(id) => app
      .opener()
      .open_url(format!("steam://run/{id}"), None::<&str>)
      .map_err(|_| "GAME_LAUNCH_FAILED"),
    Installation::Missing | Installation::Incomplete => Err("GAME_NOT_INSTALLED"),
    Installation::Error => Err("GAME_DETECTION_FAILED"),
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn steam_requires_matching_installed_content() {
    let ready = |state, size| {
      let manifest = format!(
        r#""AppState"
{{
  "appid"        "1912410"
  "installdir"   "Minecraft Dungeons II"
  "StateFlags"   "{state}"
  "SizeOnDisk"   "{size}"
}}"#
      );
      steam_manifest_ready(&manifest, 1912410, "Minecraft Dungeons II")
    };
    assert!(ready(4, 11_498_272_924_u64));
    assert!(!ready(1026, 0));
    assert!(!ready(4, 0));
    assert!(!ready(1026, 100));
    assert!(!steam_manifest_ready("", 1912410, "Minecraft Dungeons II"));
  }

  #[test]
  fn frontend_can_only_select_known_games() {
    for game in Game::ALL {
      let id = serde_json::to_string(&game).unwrap();
      assert_eq!(serde_json::from_str::<Game>(&id).unwrap().ids(), game.ids());
    }
    assert!(serde_json::from_str::<Game>(r#""steam://run/123""#).is_err());
  }
}
