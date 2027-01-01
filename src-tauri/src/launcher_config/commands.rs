use serde_json::{Value, json};
use sjmcl_types::error::SJMCLError;
use sjmcl_types::error::SJMCLResult;
use sjmcl_types::storage::Storage;
use std::fs;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};
use tauri_plugin_http::reqwest;
use tauri_plugin_opener::reveal_item_in_dir;

use crate::instance::helpers::misc::refresh_instances;
use crate::launcher_config::helpers::graphics::supported_graphics_renderers;
use crate::launcher_config::helpers::java::{
  build_mojang_java_download_params, get_java_info_from_command, get_java_info_from_release_file,
  refresh_and_update_javas,
};
use crate::launcher_config::helpers::updater::{
  self, download_target_version, fetch_latest_version, supports_launcher_updates,
};
use crate::launcher_config::models::{
  GameDirectory, GraphicsApi, JavaInfo, LauncherConfig, LauncherConfigError, VersionMetaInfo,
};
use crate::tasks::{commands::schedule_progressive_task_group, monitor::TaskMonitor};
use crate::utils::fs::{generate_unique_filename, get_subdirectories};
use crate::utils::string::camel_to_snake_case;

#[tauri::command]
pub fn retrieve_launcher_config(app: AppHandle) -> SJMCLResult<LauncherConfig> {
  let binding = app.state::<Mutex<LauncherConfig>>();
  let state = binding.lock()?;
  Ok(state.clone())
}

#[tauri::command]
pub fn update_launcher_config(app: AppHandle, key_path: String, value: String) -> SJMCLResult<()> {
  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let mut config_state = config_binding.lock()?;
  let key_path = camel_to_snake_case(key_path.as_str());
  config_state.partial_update(&app, &key_path, &value)?;
  config_state.save()?;
  Ok(())
}

#[tauri::command]
pub fn reset_launcher_config(app: AppHandle) -> SJMCLResult<LauncherConfig> {
  let mut default_config = LauncherConfig::default();
  default_config.setup_with_app(&app)?;

  let binding = app.state::<Mutex<LauncherConfig>>();
  let mut state = binding.lock()?;

  let preserved_fields = &["run_count"];
  state.replace_with_preserved(default_config, preserved_fields);
  state.save()?;
  Ok(state.clone())
}

const PORTABLE_SETTINGS: &[&str] = &[
  "/appearance/theme/primaryColor",
  "/appearance/theme/colorMode",
  "/appearance/theme/useLiquidGlassDesign",
  "/appearance/theme/headNavStyle",
  "/appearance/theme/launchInterface",
  "/appearance/theme/cowSceneCollision",
  "/appearance/theme/showHomeGlobe",
  "/appearance/font/fontSize",
  "/appearance/background/autoDarken",
  "/appearance/accessibility/invertColors",
  "/appearance/accessibility/enhanceContrast",
  "/general/general/language",
  "/general/functionality/discoverPage",
  "/general/functionality/instancesNavType",
  "/general/functionality/launchPageQuickSwitch",
  "/general/functionality/autoDownloadJava",
  "/general/functionality/resourceTranslation",
  "/general/functionality/translatedFilenamePrefix",
  "/general/functionality/skipFirstScreenOptions",
];

fn portable_settings(input: &Value) -> SJMCLResult<Value> {
  let mut settings = json!({});
  for path in PORTABLE_SETTINGS {
    if let Some(value) = input.pointer(path) {
      let mut field = &mut settings;
      for key in path.trim_start_matches('/').split('/') {
        field = &mut field[key];
      }
      *field = value.clone();
    }
  }
  if settings
    .as_object()
    .is_none_or(|settings| settings.is_empty())
  {
    return Err(LauncherConfigError::InvalidImportSettings.into());
  }
  let parsed = serde_json::from_value::<LauncherConfig>(settings.clone())
    .map_err(|_| LauncherConfigError::InvalidImportSettings)?;
  if !(85..=115).contains(&parsed.appearance.font.font_size)
    || !matches!(
      parsed.appearance.theme.color_mode.as_str(),
      "light" | "dark" | "system"
    )
    || !matches!(parsed.appearance.theme.launch_interface.as_str(), "a" | "b")
  {
    return Err(LauncherConfigError::InvalidImportSettings.into());
  }
  Ok(settings)
}

fn merge_portable_settings(
  current: &LauncherConfig,
  imported: &Value,
) -> SJMCLResult<LauncherConfig> {
  let imported = portable_settings(imported)?;
  let mut merged = serde_json::to_value(current).map_err(std::io::Error::other)?;
  for path in PORTABLE_SETTINGS {
    if let Some(replacement) = imported.pointer(path)
      && let Some(current) = merged.pointer_mut(path)
    {
      *current = replacement.clone();
    }
  }
  serde_json::from_value(merged).map_err(|_| LauncherConfigError::InvalidImportSettings.into())
}

#[tauri::command]
pub async fn export_launcher_config_file(app: AppHandle, path: PathBuf) -> SJMCLResult<()> {
  let config = retrieve_launcher_config(app)?;
  let settings = portable_settings(&serde_json::to_value(config).map_err(std::io::Error::other)?)?;
  sjmcl_types::storage::save_json_async(&settings, &path).await?;
  Ok(())
}

#[tauri::command]
pub async fn read_launcher_config_file(path: PathBuf) -> SJMCLResult<Value> {
  use tokio::io::AsyncReadExt;

  const MAX_SETTINGS_BYTES: u64 = 256 * 1024;
  let file = tokio::fs::File::open(path).await?;
  let mut bytes = Vec::new();
  file
    .take(MAX_SETTINGS_BYTES + 1)
    .read_to_end(&mut bytes)
    .await?;
  if bytes.len() as u64 > MAX_SETTINGS_BYTES {
    return Err(LauncherConfigError::InvalidImportSettings.into());
  }
  let settings =
    serde_json::from_slice(&bytes).map_err(|_| LauncherConfigError::InvalidImportSettings)?;
  portable_settings(&settings)
}

#[tauri::command]
pub fn apply_launcher_config_import(
  app: AppHandle,
  settings: Value,
) -> SJMCLResult<LauncherConfig> {
  let binding = app.state::<Mutex<LauncherConfig>>();
  let mut current = binding.lock()?;
  let new_config = merge_portable_settings(&current, &settings)?;
  new_config.save()?;
  *current = new_config;
  Ok(current.clone())
}

#[tauri::command]
pub async fn export_launcher_config(
  app: AppHandle,
  client: tauri::State<'_, reqwest::Client>,
) -> SJMCLResult<String> {
  let config = retrieve_launcher_config(app.clone())?;
  let settings = portable_settings(&serde_json::to_value(config).map_err(std::io::Error::other)?)?;
  match client
    .post("https://mc.sjtu.cn/api-sjmcl/settings")
    .json(&json!({
      "version": app.package_info().version.to_string(),
      "json_data": settings,
    }))
    .send()
    .await
  {
    Ok(response) => {
      let status = response.status();
      let json: Value = response
        .json()
        .await
        .map_err(|_| LauncherConfigError::FetchError)?;
      if status.is_success() {
        let code = json["code"]
          .as_str()
          .ok_or(LauncherConfigError::FetchError)?
          .to_string();

        Ok(code)
      } else {
        Err(LauncherConfigError::FetchError.into())
      }
    }
    Err(_) => Err(LauncherConfigError::FetchError.into()),
  }
}

#[tauri::command]
pub async fn import_launcher_config(
  app: AppHandle,
  client: tauri::State<'_, reqwest::Client>,
  code: String,
) -> SJMCLResult<Value> {
  match client
    .post("https://mc.sjtu.cn/api-sjmcl/validate")
    .json(&json!({
      "version": app.package_info().version.to_string(),
      "code": code,
    }))
    .send()
    .await
  {
    Ok(response) => {
      let status = response.status();
      let json: serde_json::Value = response
        .json()
        .await
        .map_err(|_| LauncherConfigError::FetchError)?;
      if status.is_success() {
        portable_settings(&json)
      } else {
        let message = json["message"]
          .as_str()
          .ok_or(LauncherConfigError::FetchError)?;
        match message {
          "Invalid code" => Err(LauncherConfigError::InvalidCode.into()),
          "Code expired" => Err(LauncherConfigError::CodeExpired.into()),
          "Version mismatch" => Err(LauncherConfigError::VersionMismatch.into()),
          _ => Err(LauncherConfigError::FetchError.into()),
        }
      }
    }
    Err(_err) => Err(LauncherConfigError::FetchError.into()),
  }
}

#[tauri::command]
pub fn reveal_launcher_config() -> SJMCLResult<()> {
  let file_path = LauncherConfig::file_path();
  reveal_item_in_dir(file_path).map_err(SJMCLError::from)
}

#[tauri::command]
pub fn retrieve_custom_background_list(app: AppHandle) -> SJMCLResult<Vec<String>> {
  let custom_bg_dir = app
    .path()
    .resolve::<PathBuf>("UserContent/Backgrounds".into(), BaseDirectory::AppData)?;

  if !custom_bg_dir.exists() {
    return Ok(Vec::new());
  }

  let valid_extensions = ["jpg", "jpeg", "png", "gif", "webp"];

  let file_names: Vec<String> = fs::read_dir(custom_bg_dir)?
    .filter_map(|entry| entry.ok())
    .filter_map(|entry| {
      let file_name = entry.file_name().into_string().ok()?;
      let extension = Path::new(&file_name)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_lowercase());

      if extension.is_some() && valid_extensions.contains(&extension.unwrap().as_str()) {
        Some(file_name)
      } else {
        None
      }
    })
    .collect();

  Ok(file_names)
}

#[tauri::command]
pub fn add_custom_background(app: AppHandle, source_src: String) -> SJMCLResult<String> {
  let source_path = Path::new(&source_src);
  if !source_path.exists() || !source_path.is_file() {
    return Ok(String::new());
  }

  // Copy to custom background dir under tauri's pre-defined app_data dir
  let custom_bg_dir = app
    .path()
    .resolve::<PathBuf>("UserContent/Backgrounds".into(), BaseDirectory::AppData)?;

  if !custom_bg_dir.exists() {
    fs::create_dir_all(&custom_bg_dir)?;
  }

  let file_name = source_path.file_name().unwrap();
  let dest_path = generate_unique_filename(&custom_bg_dir, file_name);
  fs::copy(source_path, &dest_path)?;

  Ok(dest_path.file_name().unwrap().to_string_lossy().to_string())
}

#[tauri::command]
pub fn delete_custom_background(app: AppHandle, file_name: String) -> SJMCLResult<()> {
  let custom_bg_dir = app
    .path()
    .resolve::<PathBuf>("UserContent/Backgrounds".into(), BaseDirectory::AppData)?;
  let file_path = custom_bg_dir.join(file_name);

  if file_path.exists() && file_path.is_file() {
    fs::remove_file(&file_path)?;
  }
  Ok(())
}

#[tauri::command]
pub async fn retrieve_java_list(app: AppHandle) -> SJMCLResult<Vec<JavaInfo>> {
  refresh_and_update_javas(&app).await; // firstly refresh and update
  let binding = app.state::<Mutex<Vec<JavaInfo>>>();
  let state = binding.lock()?;
  Ok(state.clone())
}

#[tauri::command]
pub async fn validate_java(java_path: String) -> SJMCLResult<()> {
  if get_java_info_from_release_file(&java_path)
    .1
    .or_else(|| get_java_info_from_command(&java_path).1)
    .is_some()
  {
    Ok(())
  } else {
    Err(LauncherConfigError::JavaExecInvalid.into())
  }
}

#[tauri::command]
pub async fn download_mojang_java(app: AppHandle, version: String) -> SJMCLResult<()> {
  let download_params = build_mojang_java_download_params(&app, &version).await?;

  schedule_progressive_task_group(
    app,
    format!("mojang-java?{}", version),
    download_params,
    true,
  )
  .await?;

  Ok(())
}

#[tauri::command]
pub async fn check_game_directory(app: AppHandle, dir: String) -> SJMCLResult<String> {
  let local_game_directories: Vec<_>;
  {
    let binding = app.state::<Mutex<LauncherConfig>>();
    let state = binding.lock()?;
    local_game_directories = state.local_game_directories.clone();
  }
  let directory = PathBuf::from(&dir);

  if local_game_directories.iter().any(|d| d.dir == directory) {
    return Err(LauncherConfigError::GameDirAlreadyAdded.into());
  }
  if !directory.exists() {
    return Err(LauncherConfigError::GameDirNotExist.into());
  }

  if !refresh_instances(
    &app,
    &GameDirectory {
      dir: directory.clone(),
      name: "".to_string(),
    },
    false,
  )
  .await
  .unwrap_or_default()
  .is_empty()
  {
    return Ok("".to_string());
  }

  let sub_dirs = get_subdirectories(&directory).unwrap_or_default();
  for sub_dir in sub_dirs.into_iter().filter(|d| {
    matches!(
      d.file_name().and_then(|n| n.to_str()),
      Some(".minecraft") | Some("minecraft")
    )
  }) {
    if !refresh_instances(
      &app,
      &GameDirectory {
        dir: sub_dir.clone(),
        name: "".to_string(),
      },
      false,
    )
    .await
    .unwrap_or_default()
    .is_empty()
    {
      return Ok(sub_dir.to_str().unwrap().to_string());
    }
  }

  Ok("".to_string())
}

#[tauri::command]
pub async fn clear_download_cache(app: AppHandle) -> SJMCLResult<()> {
  let launcher_config = app.state::<Mutex<LauncherConfig>>();
  let monitor = app.state::<Pin<Box<TaskMonitor>>>();

  if monitor.has_active_download_tasks() {
    return Err(LauncherConfigError::HasActiveDownloadTasks.into());
  }

  let cache_path = {
    let config = launcher_config.lock()?;
    config.download.cache.directory.clone()
  };

  std::fs::remove_dir_all(&cache_path).map_err(|_| LauncherConfigError::FileDeletionFailed)?;
  // recreate the cache directory
  std::fs::create_dir_all(&cache_path).map_err(|_| LauncherConfigError::FileDeletionFailed)?;

  Ok(())
}

#[tauri::command]
pub async fn check_launcher_update(app: AppHandle) -> SJMCLResult<VersionMetaInfo> {
  let config_binding = app.state::<Mutex<LauncherConfig>>();
  let (current_version, build_type) = {
    let config_state = config_binding.lock()?;
    (
      config_state.basic_info.launcher_version.clone(),
      config_state.basic_info.build_type.clone(),
    )
  };

  if !supports_launcher_updates(&build_type, &current_version) {
    return Ok(VersionMetaInfo::default());
  }

  let latest_version = match fetch_latest_version(&app).await {
    Ok(None) => {
      return Ok(VersionMetaInfo {
        version: "up2date".to_string(),
        ..Default::default()
      });
    }
    result => result,
  };

  if let Ok(Some((new_version, fname, release_notes, published_at))) = latest_version
    && let (Ok(current), Ok(latest)) = (
      semver::Version::parse(&current_version),
      semver::Version::parse(&new_version),
    )
  {
    return Ok(match latest.cmp(&current) {
      std::cmp::Ordering::Greater => VersionMetaInfo {
        version: new_version,
        file_name: fname,
        release_notes,
        published_at,
      },
      std::cmp::Ordering::Equal | std::cmp::Ordering::Less => VersionMetaInfo {
        version: "up2date".to_string(),
        ..Default::default()
      },
    });
  }

  Ok(VersionMetaInfo::default())
}

#[tauri::command]
pub async fn download_launcher_update(app: AppHandle, version: VersionMetaInfo) -> SJMCLResult<()> {
  if version.version.is_empty() || version.version == "up2date" {
    Ok(())
  } else {
    // TODO: handle already downloaded case
    return download_target_version(&app, version.version, version.file_name).await;
  }
}

#[tauri::command]
pub async fn install_launcher_update(
  app: AppHandle,
  downloaded_filename: String,
  version: Option<String>,
  restart: bool,
) -> SJMCLResult<()> {
  #[cfg(target_os = "windows")]
  {
    updater::install_update_windows(&app, downloaded_filename, version, restart).await
  }
  #[cfg(target_os = "macos")]
  {
    updater::install_update_macos(&app, downloaded_filename, restart).await
  }
  #[cfg(target_os = "linux")]
  {
    Ok(()) // No supported
  }
}

#[tauri::command]
pub fn retrieve_supported_graphics_renderers(api: String) -> SJMCLResult<Vec<String>> {
  let api = match api.trim().to_ascii_lowercase().as_str() {
    "opengl" => GraphicsApi::Opengl,
    "vulkan" => GraphicsApi::Vulkan,
    _ => GraphicsApi::Default,
  };

  Ok(supported_graphics_renderers(&api))
}

#[cfg(test)]
mod tests {
  use serde_json::json;

  use crate::launcher_config::commands::{merge_portable_settings, portable_settings};
  use crate::launcher_config::models::LauncherConfig;

  #[test]
  fn a_legacy_settings_import_cannot_overwrite_local_paths_commands_or_account() {
    let mut original = LauncherConfig::default();
    original.global_game_config.game_java.exec_path = "/local/java".into();
    original
      .global_game_config
      .advanced
      .custom_commands
      .precall_command = "local-command".into();
    original.download.proxy.host = "local-proxy".into();
    original.states.shared.selected_player_id = "local-player".into();
    original.run_count = 42;

    let input = json!({
      "appearance": { "theme": { "colorMode": "dark" } },
      "globalGameConfig": {
        "gameJava": { "execPath": "/foreign/java" },
        "advanced": { "customCommands": { "precallCommand": "foreign-command" } }
      },
      "download": { "proxy": { "host": "foreign-proxy" } },
      "states": { "shared": { "selectedPlayerId": "foreign-player" } },
      "runCount": 0
    });
    assert_eq!(
      portable_settings(&input).unwrap(),
      json!({ "appearance": { "theme": { "colorMode": "dark" } } })
    );
    let mut expected = original.clone();
    expected.appearance.theme.color_mode = "dark".into();
    assert_eq!(
      merge_portable_settings(&original, &input).unwrap(),
      expected
    );
    let exported = portable_settings(&serde_json::to_value(&original).unwrap()).unwrap();
    assert!(exported.get("globalGameConfig").is_none());
    assert!(exported.get("download").is_none());
    assert!(exported.get("states").is_none());
  }

  #[test]
  fn invalid_or_empty_settings_are_rejected_before_application() {
    assert!(portable_settings(&json!({ "appearance": { "font": { "fontSize": 0 } } })).is_err());
    assert!(
      portable_settings(&json!({ "appearance": { "theme": { "colorMode": false } } })).is_err()
    );
    assert!(portable_settings(&json!({ "extraJavaPaths": ["/local/java"] })).is_err());
  }
}
