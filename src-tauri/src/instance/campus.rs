use serde::Serialize;
use sjmcl_types::storage::load_json_async;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use tauri_plugin_http::reqwest;
use tokio::io::AsyncWriteExt;

use crate::instance::commands::create_instance_with_options;
use crate::instance::helpers::campus_plan::{
  CampusReceipt, MAX_PACK_BYTES, PENDING_FILE, READY_FILE, archive_key, can_prepare_client,
  clean_incomplete, client_key, copy_player_preferences, hash_archive, matches_client,
  read_receipt, validate_archive,
};
use crate::instance::helpers::client_json::McClientInfo;
use crate::instance::helpers::loader::common::execute_processors;
use crate::instance::helpers::loader::forge::InstallProfile;
use crate::instance::helpers::misc::{refresh_and_update_instances, refresh_instance};
use crate::instance::helpers::modpack::curseforge::{
  CurseForgeImport, download_files, safe_component,
};
use crate::instance::helpers::modpack::import::ModpackMetaInfo;
use crate::instance::models::misc::{Instance, ModLoaderStatus};
use crate::launcher_config::helpers::java::refresh_and_update_javas;
use crate::launcher_config::models::LauncherConfig;
use crate::maintenance::storage::{CampusDraft, CampusMod};
use crate::resource::commands::fetch_game_version_specific;
use crate::resource::models::ModLoaderResourceInfo;
use crate::resource::models::OtherResourceSource;
use crate::tasks::PTaskParam;
use crate::tasks::commands::schedule_progressive_task_group;
use crate::tasks::download::DownloadParam;
use crate::tasks::events::GEventStatus;
use crate::tasks::monitor::TaskMonitor;
use crate::utils::fs::validate_sha1;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusInstallStatus {
  pub request_id: String,
  pub phase: String,
  pub current: u64,
  pub total: Option<u64>,
  pub error_code: Option<String>,
}

#[derive(Default)]
pub struct CampusInstallState {
  active: AtomicBool,
  cancelled: AtomicBool,
  status: Mutex<CampusInstallStatus>,
  groups: Mutex<Vec<String>>,
}

fn status(app: &AppHandle, phase: &str, current: u64, total: Option<u64>) {
  let state = app.state::<CampusInstallState>();
  let mut value = state.status.lock().unwrap();
  value.phase = phase.into();
  value.current = current;
  value.total = total;
}

fn check_cancelled(app: &AppHandle) -> Result<(), String> {
  if app
    .state::<CampusInstallState>()
    .cancelled
    .load(Ordering::SeqCst)
  {
    Err("CANCELLED".into())
  } else {
    Ok(())
  }
}

fn instance_matches(profile: &CampusDraft, instance: &Instance) -> bool {
  instance.mod_loader.status == ModLoaderStatus::Installed
    && instance
      .version_path
      .join(format!("{}.json", instance.name))
      .is_file()
    && instance
      .version_path
      .join(format!("{}.jar", instance.name))
      .is_file()
    && matches_client(
      profile,
      &instance.version,
      &instance.mod_loader.loader_type.to_string(),
      &instance.mod_loader.version,
      instance.modpack_version.as_deref(),
    )
}

async fn wait_group(
  app: &AppHandle,
  group_name: String,
  phase: &str,
  owned: bool,
) -> Result<(), String> {
  // A player may also be importing the same ZIP in the normal download view.
  if owned {
    app
      .state::<CampusInstallState>()
      .groups
      .lock()
      .unwrap()
      .push(group_name.clone());
  }
  loop {
    check_cancelled(app)?;
    let group = app
      .state::<Pin<Box<TaskMonitor>>>()
      .state_list()
      .into_iter()
      .find(|group| group.task_group == group_name)
      .ok_or("DOWNLOAD_CANCELLED")?;
    let current = group
      .task_descs
      .iter()
      .map(|task| task.current.max(0) as u64)
      .sum();
    let total = group
      .task_descs
      .iter()
      .map(|task| task.total.max(0) as u64)
      .sum::<u64>();
    status(
      app,
      if group.status == GEventStatus::Stopped {
        "paused"
      } else {
        phase
      },
      current,
      (total > 0).then_some(total),
    );
    match group.status {
      GEventStatus::Completed => return Ok(()),
      GEventStatus::Failed => {
        return Err(
          match phase {
            "extraMods" => "EXTRA_MOD_FAILED",
            "resolvingMods" => "CURSEFORGE_FILES_MISSING",
            _ => "DEPENDENCY_DOWNLOAD_FAILED",
          }
          .into(),
        );
      }
      GEventStatus::Cancelled => return Err("DOWNLOAD_CANCELLED".into()),
      _ => tokio::time::sleep(Duration::from_millis(300)).await,
    }
  }
}

pub(crate) async fn campus_cache(app: &AppHandle) -> Result<PathBuf, String> {
  let cache = {
    app
      .state::<Mutex<LauncherConfig>>()
      .lock()
      .map_err(|_| "INSTALL_FAILED")?
      .download
      .cache
      .directory
      .join("campus")
  };
  tokio::fs::create_dir_all(&cache)
    .await
    .map_err(|_| "PACK_WRITE_FAILED")?;
  Ok(cache)
}

// A cancelled preflight can drop the download future before its normal cleanup.
pub(crate) struct TemporaryPack(pub PathBuf);

impl Drop for TemporaryPack {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.0);
  }
}

// Maintenance inspection uses a separate temporary file and never updates player progress.
pub(crate) async fn download_pack(
  app: &AppHandle,
  profile: &CampusDraft,
  installing: bool,
) -> Result<(PathBuf, String), String> {
  let cache = campus_cache(app).await?;
  let key = if !installing {
    uuid::Uuid::new_v4().to_string()
  } else if profile.modpack_sha256.is_empty() {
    archive_key(profile)
  } else {
    profile.modpack_sha256.to_ascii_lowercase()
  };
  let destination = cache.join(format!("{key}.zip"));
  if destination.is_file() && !profile.modpack_sha256.is_empty() {
    status(app, "verifying", 0, None);
    let path = destination.clone();
    let expected = profile.modpack_sha256.clone();
    let valid = tauri::async_runtime::spawn_blocking(move || {
      hash_archive(&path).is_ok_and(|hash| hash.eq_ignore_ascii_case(&expected))
        && validate_archive(&path).is_ok()
    })
    .await
    .map_err(|_| "PACK_READ_FAILED")?;
    check_cancelled(app)?;
    if valid {
      return Ok((destination, profile.modpack_sha256.to_ascii_lowercase()));
    }
  }
  if profile.local_pack() {
    return Err("LOCAL_FILE_MISSING".into());
  }
  let part = cache.join(format!("{}.part", uuid::Uuid::new_v4()));
  let _cleanup = TemporaryPack(part.clone());
  let result = async {
    if installing { status(app, "downloading", 0, None); }
    let client = app.state::<reqwest::Client>().inner().clone();
    let request = client.get(&profile.modpack_url).timeout(Duration::from_secs(24 * 60 * 60)).send();
    let mut response = tokio::time::timeout(Duration::from_secs(30), request).await
      .map_err(|_| "PACK_DOWNLOAD_FAILED")?.map_err(|_| "PACK_DOWNLOAD_FAILED")?;
    if !response.status().is_success() { return Err("PACK_DOWNLOAD_FAILED".to_string()); }
    let total = response.content_length();
    if total.is_some_and(|length| length > MAX_PACK_BYTES) { return Err("PACK_TOO_LARGE".into()); }
    let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&part).await
      .map_err(|_| "PACK_WRITE_FAILED")?;
    let mut current = 0u64;
    loop {
      if installing { check_cancelled(app)?; }
      let chunk = tokio::select! {
        chunk = tokio::time::timeout(Duration::from_secs(45), response.chunk()) => {
          chunk.map_err(|_| "PACK_DOWNLOAD_FAILED")?.map_err(|_| "PACK_DOWNLOAD_FAILED")?
        },
        _ = async { while check_cancelled(app).is_ok() { tokio::time::sleep(Duration::from_millis(150)).await; } }, if installing => return Err("CANCELLED".into()),
      };
      let Some(chunk) = chunk else { break };
      current += chunk.len() as u64;
      if current > MAX_PACK_BYTES { return Err("PACK_TOO_LARGE".into()); }
      file.write_all(&chunk).await.map_err(|_| "PACK_WRITE_FAILED")?;
      if installing { status(app, "downloading", current, total); }
    }
    file.flush().await.map_err(|_| "PACK_WRITE_FAILED")?;
    drop(file);
    if total.is_some_and(|total| total != current) { return Err("PACK_DOWNLOAD_FAILED".into()); }
    if installing { status(app, "verifying", 0, None); }
    let path = part.clone();
    let hash = tauri::async_runtime::spawn_blocking(move || {
      validate_archive(&path)?;
      hash_archive(&path)
    }).await.map_err(|_| "PACK_READ_FAILED")??;
    if installing { check_cancelled(app)?; }
    if !profile.modpack_sha256.is_empty() && !hash.eq_ignore_ascii_case(&profile.modpack_sha256) {
      return Err("PACK_HASH_MISMATCH".into());
    }
    if destination.exists() { tokio::fs::remove_file(&destination).await.map_err(|_| "PACK_WRITE_FAILED")?; }
    tokio::fs::rename(&part, &destination).await.map_err(|_| "PACK_WRITE_FAILED")?;
    Ok((destination.clone(), hash))
  }.await;
  result
}

async fn prepare_curseforge(
  app: &AppHandle,
  profile: &CampusDraft,
  archive: PathBuf,
) -> Result<CurseForgeImport, String> {
  let release = profile
    .client
    .as_ref()
    .and_then(|client| client.project_id.zip(client.file_id));
  status(app, "resolvingMods", 0, None);
  let result = download_files(app.clone(), archive.clone(), None, release)
    .await
    .map_err(|_| "CURSEFORGE_FILES_MISSING")?;
  if let Some(group) = result.task_group {
    wait_group(app, group, "resolvingMods", !result.reused_group).await?;
  }
  check_cancelled(app)?;
  if result.remaining > 0 {
    return Err("CURSEFORGE_FILES_MISSING".into());
  }
  let handle = app.clone();
  tauri::async_runtime::spawn_blocking(move || {
    let mut import =
      CurseForgeImport::resolve(&handle, archive, None).map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
    import.read_downloads(&handle, true);
    let (found, required) = import.progress();
    if found != required {
      return Err("CURSEFORGE_FILES_MISSING".into());
    }
    Ok(import)
  })
  .await
  .map_err(|_| "PACK_READ_FAILED")?
}

fn extra_mod_download(cache: &Path, item: &CampusMod) -> Result<Option<DownloadParam>, String> {
  let hash = item.sha1.to_ascii_lowercase();
  let path = cache.join(format!("{hash}.jar"));
  if validate_sha1(path.clone(), hash.clone()).is_ok() {
    return Ok(None);
  }
  if item.url.is_empty() {
    return Err("LOCAL_FILE_MISSING".into());
  }
  Ok(Some(DownloadParam {
    src: item.url.parse().map_err(|_| "INVALID_CAMPUS_CONFIG")?,
    dest: path,
    filename: Some(item.file_name.clone()),
    sha1: Some(hash),
    sha256: None,
  }))
}

pub(crate) fn check_extra_mod_targets(mods: &Path, additions: &[CampusMod]) -> Result<(), String> {
  let mut names = std::collections::HashSet::new();
  match std::fs::read_dir(mods) {
    Ok(entries) => {
      for entry in entries {
        let entry = entry.map_err(|_| "PACK_READ_FAILED")?;
        names.insert(entry.file_name().to_string_lossy().to_lowercase());
      }
    }
    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
    Err(_) => return Err("EXTRA_MOD_CONFLICT".into()),
  }
  if additions
    .iter()
    .any(|item| !safe_component(&item.file_name) || !names.insert(item.file_name.to_lowercase()))
  {
    return Err("EXTRA_MOD_CONFLICT".into());
  }
  Ok(())
}

pub(crate) fn copy_extra_mod(source: &Path, target: &Path, hash: String) -> Result<(), String> {
  let mut input = std::fs::File::open(source).map_err(|_| "EXTRA_MOD_FAILED")?;
  let mut output = std::fs::File::options()
    .create_new(true)
    .write(true)
    .open(target)
    .map_err(|_| "EXTRA_MOD_CONFLICT")?;
  std::io::copy(&mut input, &mut output).map_err(|_| "PACK_WRITE_FAILED")?;
  drop(output);
  validate_sha1(target.to_path_buf(), hash).map_err(|_| "EXTRA_MOD_FAILED".into())
}

async fn install_extra_mods(
  app: &AppHandle,
  profile: &CampusDraft,
  root: &Path,
  name: &str,
) -> Result<(), String> {
  if profile.extra_mods().is_empty() {
    return Ok(());
  }
  status(app, "extraMods", 0, None);
  let mods = root.join("mods");
  check_extra_mod_targets(&mods, profile.extra_mods())?;
  tokio::fs::create_dir_all(&mods)
    .await
    .map_err(|_| "PACK_WRITE_FAILED")?;
  let cache = campus_cache(app).await?;
  let mut tasks = Vec::new();
  for item in profile.extra_mods() {
    check_cancelled(app)?;
    let (folder, item) = (cache.clone(), item.clone());
    if let Some(download) =
      tauri::async_runtime::spawn_blocking(move || extra_mod_download(&folder, &item))
        .await
        .map_err(|_| "EXTRA_MOD_FAILED")??
    {
      tasks.push(PTaskParam::Download(download));
    }
  }
  if !tasks.is_empty() {
    let group =
      schedule_progressive_task_group(app.clone(), format!("campus-mods?{name}"), tasks, true)
        .await
        .map_err(|_| "EXTRA_MOD_FAILED")?;
    wait_group(app, group.task_group, "extraMods", true).await?;
  }
  for item in profile.extra_mods() {
    check_cancelled(app)?;
    let hash = item.sha1.to_ascii_lowercase();
    let source = cache.join(format!("{hash}.jar"));
    let target = mods.join(&item.file_name);
    tauri::async_runtime::spawn_blocking(move || copy_extra_mod(&source, &target, hash))
      .await
      .map_err(|_| "EXTRA_MOD_FAILED")??;
  }
  Ok(())
}

fn managed_client_matches(profile: &CampusDraft, instance: &Instance, key: &str) -> bool {
  instance_matches(profile, instance)
    && read_receipt(&instance.version_path).is_some_and(|receipt| receipt.client_key == key)
    && profile.extra_mods().iter().all(|item| {
      let file = instance.version_path.join("mods").join(&item.file_name);
      file.is_file() && validate_sha1(file, item.sha1.to_ascii_lowercase()).is_ok()
    })
}

#[tauri::command]
pub async fn installed_campus_client(
  app: AppHandle,
  profile: CampusDraft,
) -> Result<Option<String>, String> {
  profile.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  let key = client_key(&profile);
  // Read only plausible candidates, releasing the instance lock before touching disk.
  let candidates: Vec<_> = app
    .state::<Mutex<HashMap<String, Instance>>>()
    .lock()
    .map_err(|_| "INSTALL_FAILED")?
    .values()
    .filter(|instance| {
      instance.modpack_version.as_deref() == Some(profile.modpack_version.as_str())
    })
    .cloned()
    .collect();
  tauri::async_runtime::spawn_blocking(move || {
    candidates
      .into_iter()
      .find(|instance| managed_client_matches(&profile, instance, &key))
      .map(|instance| instance.id)
  })
  .await
  .map_err(|_| "INSTALL_FAILED".into())
}

async fn install_client(
  app: &AppHandle,
  profile: &CampusDraft,
  preferred_instance_id: Option<String>,
  local_only: bool,
  target: &mut Option<(PathBuf, PathBuf)>,
) -> Result<String, String> {
  if profile.has_pack() && profile.modpack_version.trim().is_empty() {
    return Err("PACK_VERSION_REQUIRED".into());
  }
  if let Some(id) = installed_campus_client(app.clone(), profile.clone()).await? {
    return Ok(id);
  }
  let key = client_key(profile);
  let instances: Vec<_> = app
    .state::<Mutex<HashMap<String, Instance>>>()
    .lock()
    .map_err(|_| "INSTALL_FAILED")?
    .values()
    .cloned()
    .collect();
  // Keep explicit use of a manually imported compatible instance. A published
  // checksum requires a managed installation with a matching receipt instead.
  if profile.modpack_sha256.is_empty()
    && profile.extra_mods().is_empty()
    && let Some(instance) = instances.iter().find(|instance| {
      Some(&instance.id) == preferred_instance_id.as_ref()
        && !instance.version_path.join(READY_FILE).exists()
        && !instance.version_path.join(PENDING_FILE).exists()
        && instance_matches(profile, instance)
    })
  {
    return Ok(instance.id.clone());
  }
  // A cached notice can reopen a compatible installation, never initiate a stale download.
  if local_only {
    return Err("SYNC_FAILED".into());
  }
  if !profile.has_pack() {
    return Err("MISSING_PACK_URL".into());
  }
  if profile.modpack_version.trim().is_empty() {
    return Err("PACK_VERSION_REQUIRED".into());
  }
  let (directory, mut game_config) = {
    let config_state = app.state::<Mutex<LauncherConfig>>();
    let config = config_state.lock().map_err(|_| "INSTALL_FAILED")?;
    (
      config
        .local_game_directories
        .first()
        .cloned()
        .ok_or("NO_GAME_DIRECTORY")?,
      config.global_game_config.clone(),
    )
  };
  let (archive, archive_sha256) = download_pack(app, profile, true).await?;
  check_cancelled(app)?;
  status(app, "preparing", 0, None);
  let metadata = ModpackMetaInfo::from_archive(
    app,
    &std::fs::File::open(&archive).map_err(|_| "PACK_READ_FAILED")?,
  )
  .await
  .map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
  let loader = metadata.mod_loader.clone().unwrap_or_default();
  if !matches_client(
    profile,
    &metadata.client_version,
    &loader.loader_type.to_string(),
    &loader.version,
    Some(&profile.modpack_version),
  ) {
    return Err("PACK_VERSION_MISMATCH".into());
  }
  let (pack_path, curseforge, loader) =
    if metadata.modpack_source == OtherResourceSource::CurseForge {
      let pack = prepare_curseforge(app, profile, archive).await?;
      let loader = if metadata.mod_loader.is_some() {
        loader
          .with_branch(app, metadata.client_version.clone())
          .await
          .map_err(|_| "LOADER_INSTALL_FAILED")?
      } else {
        loader
      };
      (None, Some(pack), loader)
    } else {
      (Some(archive.to_string_lossy().into_owned()), None, loader)
    };
  check_cancelled(app)?;
  let game = fetch_game_version_specific(app.clone(), metadata.client_version)
    .await
    .map_err(|_| "VERSION_FETCH_FAILED")?;
  check_cancelled(app)?;
  game_config.version_isolation = true;
  game_config.game_java.auto = true;
  game_config.performance.auto_mem_allocation = true;
  let name = format!(
    "SAUMCL-CLMC-{}-{}",
    &key[..8],
    &uuid::Uuid::new_v4().simple().to_string()[..8]
  );
  let versions = directory.dir.join("versions");
  let version_path = versions.join(&name);
  *target = Some((versions, version_path.clone()));
  let group = create_instance_with_options(
    app.clone(),
    directory.clone(),
    name.clone(),
    format!("{} · {}", profile.server_name, profile.modpack_version),
    "/images/icons/saumcl.png".into(),
    game,
    ModLoaderResourceInfo {
      loader_type: loader.loader_type,
      version: loader.version,
      branch: loader.branch,
      ..Default::default()
    },
    None,
    pack_path,
    Some(false),
    Some(false),
    Some(profile.modpack_version.clone()),
    Some(game_config),
    true,
    curseforge,
    None,
    true,
  )
  .await
  .map_err(|_| "INSTALL_FAILED")?;
  wait_group(app, group, "installing", true).await?;
  check_cancelled(app)?;
  refresh_and_update_javas(app).await;
  status(app, "loader", 0, None);
  let mut instance = refresh_instance(
    app,
    version_path.clone(),
    name.clone(),
    version_path.join(format!("{name}.jar")),
    version_path.join(format!("{name}.json")),
    false,
  )
  .await
  .map_err(|_| "LOADER_INSTALL_FAILED")?
  .ok_or("LOADER_INSTALL_FAILED")?;
  let loader_prefix = format!("campus-loader?{name}@");
  let loader_groups: Vec<_> = app
    .state::<Pin<Box<TaskMonitor>>>()
    .state_list()
    .into_iter()
    .filter(|group| group.task_group.starts_with(&loader_prefix))
    .map(|group| group.task_group)
    .collect();
  for group in loader_groups {
    wait_group(app, group, "loader", true).await?;
  }
  check_cancelled(app)?;
  if instance.mod_loader.status != ModLoaderStatus::Installed {
    if instance.mod_loader.status != ModLoaderStatus::Downloading {
      return Err("LOADER_INSTALL_FAILED".into());
    }
    status(app, "loader", 0, None);
    instance.mod_loader.status = ModLoaderStatus::Installing;
    instance
      .save_json_cfg()
      .await
      .map_err(|_| "INSTALL_FAILED")?;
    let profile_path = version_path.join("install_profile.json");
    if profile_path.is_file() {
      let installer: InstallProfile = load_json_async(&profile_path)
        .await
        .map_err(|_| "LOADER_INSTALL_FAILED")?;
      let client: McClientInfo = load_json_async(&version_path.join(format!("{name}.json")))
        .await
        .map_err(|_| "LOADER_INSTALL_FAILED")?;
      execute_processors(app, &instance, &client, &installer)
        .await
        .map_err(|_| "LOADER_INSTALL_FAILED")?;
    }
    instance.mod_loader.status = ModLoaderStatus::Installed;
    instance
      .save_json_cfg()
      .await
      .map_err(|_| "INSTALL_FAILED")?;
  }
  check_cancelled(app)?;
  if !instance_matches(profile, &instance) {
    return Err("PACK_VERSION_MISMATCH".into());
  }
  install_extra_mods(app, profile, &version_path, &name).await?;
  check_cancelled(app)?;
  if let Some(previous) = instances
    .iter()
    .filter(|old| old.version == instance.version)
    .filter_map(|old| read_receipt(&old.version_path).map(|receipt| (old, receipt.installed_at)))
    .max_by_key(|(_, installed_at)| *installed_at)
    .map(|(old, _)| old)
  {
    copy_player_preferences(&previous.version_path, &version_path)?;
  }
  let receipt = CampusReceipt {
    schema_version: 1,
    client_key: key,
    installed_at: SystemTime::now()
      .duration_since(UNIX_EPOCH)
      .unwrap_or_default()
      .as_secs(),
    archive_sha256,
  };
  std::fs::write(
    version_path.join(READY_FILE),
    serde_json::to_vec_pretty(&receipt).map_err(|_| "INSTALL_FAILED")?,
  )
  .map_err(|_| "INSTALL_FAILED")?;
  std::fs::remove_file(version_path.join(PENDING_FILE)).map_err(|_| "INSTALL_FAILED")?;
  refresh_and_update_instances(app, false).await;
  Ok(format!("{}:{}", directory.name, name))
}

#[tauri::command]
pub async fn prepare_campus_client(
  app: AppHandle,
  profile: CampusDraft,
  preferred_instance_id: Option<String>,
  local_only: Option<bool>,
  preload_only: Option<bool>,
  request_id: String,
) -> Result<String, String> {
  profile.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  if uuid::Uuid::parse_str(&request_id).is_err() {
    return Err("INVALID_REQUEST".into());
  }
  let preload_only = preload_only.unwrap_or(false);
  if !can_prepare_client(&profile, preload_only) {
    return Err("CAMPUS_UNAVAILABLE".into());
  }
  let state = app.state::<CampusInstallState>();
  if state
    .active
    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
    .is_err()
  {
    return Err("INSTALL_BUSY".into());
  }
  state.cancelled.store(false, Ordering::SeqCst);
  state.groups.lock().unwrap().clear();
  *state.status.lock().unwrap() = CampusInstallStatus {
    request_id,
    phase: "preparing".into(),
    ..Default::default()
  };
  let mut target = None;
  let result = install_client(
    &app,
    &profile,
    if preload_only {
      None
    } else {
      preferred_instance_id
    },
    local_only.unwrap_or(false),
    &mut target,
  )
  .await;
  if result.is_err() {
    let monitor = app.state::<Pin<Box<TaskMonitor>>>();
    let groups = state.groups.lock().unwrap().clone();
    for group in groups {
      monitor.cancel_progressive_task_group(group);
    }
    if let Some((versions, path)) = &target {
      if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
        for group in monitor.state_list().into_iter().filter(|group| {
          group
            .task_group
            .starts_with(&format!("campus-client?{name}@"))
            || group
              .task_group
              .starts_with(&format!("campus-loader?{name}@"))
        }) {
          monitor.cancel_progressive_task_group(group.task_group);
        }
      }
      tokio::time::sleep(Duration::from_millis(100)).await;
      clean_incomplete(versions, path);
    }
  }
  {
    let mut value = state.status.lock().unwrap();
    value.phase = if result.is_ok() {
      "complete"
    } else if state.cancelled.load(Ordering::SeqCst) {
      "cancelled"
    } else {
      "failed"
    }
    .into();
    value.error_code = result.as_ref().err().cloned();
  }
  state.active.store(false, Ordering::SeqCst);
  result
}

#[tauri::command]
pub fn retrieve_campus_install(app: AppHandle) -> CampusInstallStatus {
  app
    .state::<CampusInstallState>()
    .status
    .lock()
    .unwrap()
    .clone()
}

#[tauri::command]
pub fn cancel_campus_install(app: AppHandle, request_id: String) {
  let state = app.state::<CampusInstallState>();
  if state.status.lock().unwrap().request_id != request_id {
    return;
  }
  state.cancelled.store(true, Ordering::SeqCst);
  let groups = state.groups.lock().unwrap().clone();
  for group in groups {
    app
      .state::<Pin<Box<TaskMonitor>>>()
      .cancel_progressive_task_group(group);
  }
}

#[tauri::command]
pub async fn retrieve_shared_campus_config(app: AppHandle) -> Result<CampusDraft, String> {
  // Use the same User-Agent and download proxy as pack / Java downloads.
  let client = app.state::<reqwest::Client>().inner().clone();
  let response = client
    .get(crate::maintenance::campus_config_url())
    .header("User-Agent", "SAUMCL")
    .header("Cache-Control", "no-cache")
    .timeout(Duration::from_secs(10))
    .send()
    .await
    .map_err(|_| "CONFIG_FETCH_FAILED")?;
  if !response.status().is_success() {
    return Err("CONFIG_FETCH_FAILED".into());
  }
  let bytes = response.bytes().await.map_err(|_| "CONFIG_FETCH_FAILED")?;
  if bytes.len() > 64 * 1024 {
    return Err("INVALID_CAMPUS_CONFIG".into());
  }
  let profile: CampusDraft = serde_json::from_slice(&bytes).map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  profile.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  if profile.contains_local_files() {
    return Err("INVALID_CAMPUS_CONFIG".into());
  }
  Ok(profile)
}

#[cfg(test)]
mod tests {
  use crate::instance::campus::{extra_mod_download, managed_client_matches};
  use crate::instance::helpers::campus_plan::{CampusReceipt, READY_FILE, client_key};
  use crate::instance::models::misc::Instance;
  use crate::maintenance::storage::{CampusClient, CampusDraft, CampusMod};
  use sha1::{Digest, Sha1};
  use std::fs;

  fn mixed_client() -> CampusDraft {
    let addon = |name: &str, url: &str| CampusMod {
      name: name.into(),
      file_name: format!("{name}.jar"),
      url: format!("{url}/{name}.jar"),
      sha1: hex::encode(Sha1::digest(name.as_bytes())),
    };
    CampusDraft {
      modpack_url: "https://example.invalid/demo.mrpack".into(),
      modpack_version: "1".into(),
      client: Some(CampusClient {
        source: "modrinth".into(),
        extra_mods: vec![
          addon("first", "https://cdn.modrinth.com/data/test/versions/1"),
          addon("other", "https://edge.forgecdn.net/files/12/3"),
        ],
        ..Default::default()
      }),
      ..Default::default()
    }
  }

  #[test]
  fn retry_requests_only_the_damaged_mixed_source_file() {
    let cache = std::env::temp_dir().join(format!("saumcl-retry-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&cache).unwrap();
    let mut profile = mixed_client();
    let files = &mut profile.client.as_mut().unwrap().extra_mods;
    files[0].sha1.make_ascii_uppercase();
    let first = extra_mod_download(&cache, &files[0]).unwrap().unwrap();
    let second = extra_mod_download(&cache, &files[1]).unwrap().unwrap();
    fs::write(&first.dest, "first").unwrap();
    fs::write(&second.dest, "wrong").unwrap();
    let retry = files
      .iter()
      .filter_map(|item| extra_mod_download(&cache, item).unwrap())
      .collect::<Vec<_>>();
    assert_eq!(retry.len(), 1);
    assert_eq!(retry[0].src.as_str(), files[1].url);
    assert_eq!(retry[0].dest, second.dest);
    fs::write(&retry[0].dest, "other").unwrap();
    assert!(
      files
        .iter()
        .all(|item| extra_mod_download(&cache, item).unwrap().is_none())
    );
    assert_eq!(fs::read(&first.dest).unwrap(), b"first");
    fs::remove_dir_all(cache).unwrap();
  }

  #[test]
  fn mixed_client_needs_intact_additions_even_with_a_matching_receipt() {
    let root = std::env::temp_dir().join(format!("saumcl-mixed-{}", uuid::Uuid::new_v4()));
    let mods = root.join("mods");
    fs::create_dir_all(&mods).unwrap();
    let instance = Instance {
      name: "demo".into(),
      version_path: root.clone(),
      modpack_version: Some("1".into()),
      ..Default::default()
    };
    let profile = mixed_client();
    profile.validate().unwrap();
    let key = client_key(&profile);
    let receipt = CampusReceipt {
      schema_version: 1,
      client_key: key.clone(),
      installed_at: 1,
      archive_sha256: "a".repeat(64),
    };
    fs::write(root.join(READY_FILE), serde_json::to_vec(&receipt).unwrap()).unwrap();
    fs::write(root.join("demo.jar"), "game").unwrap();
    fs::write(root.join("demo.json"), "{}").unwrap();
    fs::write(mods.join("first.jar"), "first").unwrap();
    assert!(!managed_client_matches(&profile, &instance, &key));
    fs::write(mods.join("other.jar"), "other").unwrap();
    assert!(managed_client_matches(&profile, &instance, &key));
    fs::write(mods.join("other.jar"), "wrong").unwrap();
    let accepted_corrupt = managed_client_matches(&profile, &instance, &key);
    assert_eq!(fs::read(mods.join("first.jar")).unwrap(), b"first");
    assert_eq!(fs::read(mods.join("other.jar")).unwrap(), b"wrong");
    fs::remove_dir_all(root).unwrap();
    assert!(!accepted_corrupt, "a damaged addition was reported ready");
  }
}
