use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use tauri::async_runtime::Mutex;
use tauri::{AppHandle, Manager};
use tauri_plugin_http::reqwest;
use uuid::Uuid;

use crate::APP_DATA_DIR;
use crate::account::helpers::microsoft::oauth::{fetch_minecraft_profile, get_access_token};
use crate::account::helpers::misc::get_selected_player_info;
use crate::account::models::{PlayerInfo, PlayerType};
use crate::instance::campus::{campus_cache, download_pack};
use crate::instance::helpers::campus_plan::{archive_mods, hash_archive, validate_archive};
use crate::instance::helpers::modpack::curseforge::{CurseForgeManifest, safe_component};
use crate::instance::helpers::mods::common::get_mod_info_from_jar;
use crate::maintenance::auth::{MaintainerIdentity, MaintenanceError, TrustedKey};
use crate::maintenance::community::{CommunityDraft, CommunityFeed, PublishedRewards};
use crate::maintenance::gitlab::read_file;
use crate::maintenance::hosting::{self, HostingReport, PreviewStep};
use crate::maintenance::preflight::{self, CheckProgress, CheckReport};
use crate::maintenance::publish::{
  PUBLISHER, PublishError, PublishStatus, PublishedDraft, PublisherKey, PublisherStatus, send,
};
use crate::maintenance::storage::{CampusDraft, CampusMod, MaintenanceStatus, MaintenanceStore};
use crate::resource::helpers::curseforge::pack_version;
use crate::utils::fs::validate_sha1;
use crate::utils::web::sjmcl_client_builder;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CampusPackInfo {
  sha256: String,
  included_mods: Vec<String>,
  metadata: crate::instance::helpers::modpack::import::ModpackMetaInfo,
}

#[derive(Default)]
pub struct VerifiedMaintenanceAccounts(Mutex<HashMap<Uuid, [u8; 32]>>);

#[tauri::command]
pub async fn inspect_campus_modpack(
  app: AppHandle,
  path: Option<PathBuf>,
  download_url: Option<String>,
  expected_sha1: Option<String>,
  project_id: Option<u64>,
  file_id: Option<u64>,
) -> Result<CampusPackInfo, String> {
  account_store(&app, false)
    .await
    .and_then(|store| store.require_authorization())
    .map_err(|_| "UNAUTHORIZED")?;
  let cache = campus_cache(&app).await?;
  let temporary = path.is_none();
  let (path, sha256) = match (path, download_url) {
    (Some(path), None) => {
      let source = path.clone();
      let hash = tauri::async_runtime::spawn_blocking(move || {
        validate_archive(&source)?;
        hash_archive(&source)
      })
      .await
      .map_err(|_| "PACK_READ_FAILED")??;
      (path, hash)
    }
    (None, Some(url)) if !url.is_empty() => {
      let draft = CampusDraft {
        modpack_url: url,
        ..Default::default()
      };
      draft.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
      download_pack(&app, &draft, false).await?
    }
    _ => return Err("INVALID_CAMPUS_CONFIG".into()),
  };
  let cached = cache.join(format!("{sha256}.zip"));
  let result = inspect_archive(
    &app,
    path.clone(),
    sha256,
    expected_sha1,
    project_id.zip(file_id),
    !temporary,
  )
  .await;
  if result.is_ok() && path != cached {
    if temporary {
      tokio::fs::rename(&path, cached)
        .await
        .map_err(|_| "PACK_WRITE_FAILED")?;
    } else {
      tokio::fs::copy(&path, cached)
        .await
        .map_err(|_| "PACK_WRITE_FAILED")?;
    }
  } else if temporary && result.is_err() {
    let _ = tokio::fs::remove_file(path).await;
  }
  result
}

async fn inspect_archive(
  app: &AppHandle,
  path: PathBuf,
  sha256: String,
  expected_sha1: Option<String>,
  release: Option<(u64, u64)>,
  local: bool,
) -> Result<CampusPackInfo, String> {
  let source = path.clone();
  let (mut included_mods, required) = tauri::async_runtime::spawn_blocking(move || {
    if let Some(hash) = expected_sha1 {
      validate_sha1(source.clone(), hash.to_ascii_lowercase()).map_err(|_| "PACK_HASH_MISMATCH")?;
    }
    let mods = archive_mods(&source)?;
    let file = std::fs::File::open(source).map_err(|_| "PACK_READ_FAILED")?;
    let required = CurseForgeManifest::from_archive(&file)
      .map_err(|_| "PACK_FORMAT_UNSUPPORTED")?
      .map(|manifest| manifest.required_files());
    Ok::<_, String>((mods, required))
  })
  .await
  .map_err(|_| "PACK_READ_FAILED")??;
  if let Some(mut ids) = required {
    if let Some((project, file)) = release {
      let index = pack_version(&app.state::<reqwest::Client>(), project, file)
        .await
        .map_err(|_| "CURSEFORGE_FILES_MISSING")?;
      for entry in index.files {
        if let Some(id) = entry.curseforge
          && let (Ok(project), Ok(file)) = (id.project.parse::<u64>(), id.file.parse::<u64>())
          && entry.serveronly != Some(true)
          && ids.remove(&(project, file))
          && entry.path.trim_end_matches('/') == "mods"
          && entry.name.to_ascii_lowercase().ends_with(".jar")
        {
          included_mods.push(entry.name);
        }
      }
    }
    // Keep unresolved IDs visible so the preflight can name each unavailable file.
    included_mods.extend(
      ids
        .into_iter()
        .map(|(project, file)| format!("CurseForge #{project} / #{file}")),
    );
  } else if release.is_some() {
    return Err("PACK_FORMAT_UNSUPPORTED".into());
  }
  included_mods.sort_by_cached_key(|name| name.to_lowercase());
  included_mods.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
  let file = std::fs::File::open(path).map_err(|_| "PACK_READ_FAILED")?;
  let metadata = if local {
    tauri::async_runtime::spawn_blocking(move || {
      crate::instance::helpers::modpack::import::ModpackMetaInfo::inspect_archive(&file)
    })
    .await
    .map_err(|_| "PACK_READ_FAILED")?
  } else {
    crate::instance::helpers::modpack::import::ModpackMetaInfo::from_archive(app, &file).await
  }
  .map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
  Ok(CampusPackInfo {
    sha256,
    metadata,
    included_mods,
  })
}

#[tauri::command]
pub async fn inspect_campus_mod(app: AppHandle, path: PathBuf) -> Result<CampusMod, String> {
  account_store(&app, false)
    .await
    .and_then(|store| store.require_authorization())
    .map_err(|_| "UNAUTHORIZED")?;
  let file_name = path
    .file_name()
    .and_then(|s| s.to_str())
    .ok_or("INVALID_MOD")?
    .to_string();
  if !safe_component(&file_name)
    || !file_name.to_ascii_lowercase().ends_with(".jar")
    || tokio::fs::metadata(&path)
      .await
      .map_err(|_| "INVALID_MOD")?
      .len()
      > 256 * 1024 * 1024
  {
    return Err("INVALID_MOD".into());
  }
  let info = get_mod_info_from_jar(&path, None)
    .await
    .map_err(|_| "INVALID_MOD")?;
  let cache = campus_cache(&app).await?;
  tauri::async_runtime::spawn_blocking(move || {
    let mut hash = sha1::Sha1::new();
    std::io::copy(
      &mut std::fs::File::open(&path).map_err(|_| "INVALID_MOD")?,
      &mut hash,
    )
    .map_err(|_| "INVALID_MOD")?;
    let sha1 = hex::encode(hash.finalize());
    let item = CampusMod {
      name: info.name,
      file_name,
      url: String::new(),
      sha1,
    };
    if !item.valid() {
      return Err("INVALID_MOD".to_string());
    }
    let target = cache.join(format!("{}.jar", item.sha1));
    if path != target {
      std::fs::copy(path, target).map_err(|_| "PACK_WRITE_FAILED")?;
    }
    Ok(item)
  })
  .await
  .map_err(|_| "INVALID_MOD")?
}

fn selected_microsoft_player(app: &AppHandle) -> Option<PlayerInfo> {
  get_selected_player_info(app).ok().filter(|player| {
    player.player_type == PlayerType::Microsoft
      && !player.uuid.is_nil()
      && (player
        .access_token
        .as_ref()
        .is_some_and(|token| !token.is_empty())
        || player
          .refresh_token
          .as_ref()
          .is_some_and(|token| !token.is_empty()))
  })
}

fn store(app: &AppHandle) -> Result<MaintenanceStore, MaintenanceError> {
  // Keep authorizations out of portable folders and ordinary config exports.
  let directory = APP_DATA_DIR
    .get()
    .ok_or(MaintenanceError::StorageFailed)?
    .join("maintenance");
  let keys: Vec<TrustedKey> =
    serde_json::from_str(include_str!("../../assets/maintenance/trusted-keys.json"))
      .map_err(|_| MaintenanceError::NotConfigured)?;
  let account_uuid = selected_microsoft_player(app).map(|player| player.uuid);
  Ok(MaintenanceStore::new(directory, keys, account_uuid))
}

async fn account_store(
  app: &AppHandle,
  binding: bool,
) -> Result<MaintenanceStore, MaintenanceError> {
  let store = store(app)?;
  if !binding {
    store.require_authorization()?;
  }
  let uuid = store
    .account_uuid
    .ok_or(MaintenanceError::MicrosoftAccountRequired)?;
  verify_microsoft_account(app, uuid).await?;
  Ok(store)
}

async fn verify_microsoft_account(app: &AppHandle, uuid: Uuid) -> Result<(), MaintenanceError> {
  // Confirm the Minecraft profile once per token in this process. Imported profile data alone
  // does not prove ownership, and the verification cache never stores the token itself.
  let state = app.state::<VerifiedMaintenanceAccounts>();
  let mut verified = state.0.lock().await;
  let player = selected_microsoft_player(app)
    .filter(|player| player.uuid == uuid)
    .ok_or(MaintenanceError::Unauthorized)?;
  let already_verified = player.access_token.as_ref().is_some_and(|token| {
    let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
    verified.get(&uuid) == Some(&digest)
  });
  if already_verified
    && player
      .access_token_expires
      .is_some_and(|expiry| expiry > chrono::Utc::now())
  {
    return Ok(());
  }

  let token = get_access_token(app, &player)
    .await
    .map_err(|_| MaintenanceError::MicrosoftVerificationFailed)?;
  let profile = fetch_minecraft_profile(app, token.clone())
    .await
    .map_err(|_| MaintenanceError::MicrosoftVerificationFailed)?;
  if profile.id.parse::<Uuid>().ok() != Some(uuid) {
    return Err(MaintenanceError::MicrosoftVerificationFailed);
  }
  if !selected_microsoft_player(app).is_some_and(|player| {
    player.uuid == uuid && player.access_token.as_deref() == Some(token.as_str())
  }) {
    return Err(MaintenanceError::Unauthorized);
  }
  verified.insert(uuid, Sha256::digest(token.as_bytes()).into());
  Ok(())
}

#[tauri::command]
pub async fn retrieve_maintenance_status(
  app: AppHandle,
) -> Result<MaintenanceStatus, MaintenanceError> {
  let status = store(&app)?.status()?;
  if let Some(identity) = &status.identity {
    verify_microsoft_account(&app, identity.account_uuid).await?;
  }
  Ok(status)
}

#[tauri::command]
pub async fn activate_maintenance_key(
  app: AppHandle,
  key: String,
) -> Result<MaintainerIdentity, MaintenanceError> {
  account_store(&app, true).await?.activate(&key)
}

#[tauri::command]
pub async fn import_maintenance_key(
  app: AppHandle,
  path: PathBuf,
) -> Result<MaintainerIdentity, MaintenanceError> {
  account_store(&app, true).await?.activate_file(&path)
}

#[tauri::command]
pub fn deactivate_maintenance_mode(app: AppHandle) -> Result<(), MaintenanceError> {
  store(&app)?.deactivate()
}

#[tauri::command]
pub async fn retrieve_campus_draft(app: AppHandle) -> Result<CampusDraft, MaintenanceError> {
  account_store(&app, false).await?.load_draft()
}

#[tauri::command]
pub async fn save_campus_draft(app: AppHandle, draft: CampusDraft) -> Result<(), MaintenanceError> {
  account_store(&app, false).await?.save_draft(&draft)
}

#[tauri::command]
pub async fn preview_campus_hosting(
  app: AppHandle,
  draft: CampusDraft,
  step: PreviewStep,
) -> Result<HostingReport, String> {
  let owner = account_store(&app, false)
    .await
    .map_err(|_| "UNAUTHORIZED")?;
  let account = owner.account_uuid.ok_or("UNAUTHORIZED")?;
  if selected_microsoft_player(&app).map(|player| player.uuid) != Some(account) {
    return Err("UNAUTHORIZED".into());
  }
  let cache = campus_cache(&app).await?;
  tauri::async_runtime::spawn_blocking(move || {
    let free = hosting::available_space(&cache)?;
    hosting::simulate(
      &cache,
      account,
      draft,
      step,
      free,
      crate::maintenance::rehearsal::assemble_client,
    )
  })
  .await
  .map_err(|_| "PACK_READ_FAILED")?
}

async fn publisher_key(app: &AppHandle) -> Result<(Uuid, PublisherKey), PublishError> {
  let store = account_store(app, false)
    .await
    .map_err(|_| PublishError::Unauthorized)?;
  let account = store.account_uuid.ok_or(PublishError::Unauthorized)?;
  if selected_microsoft_player(app).map(|player| player.uuid) != Some(account) {
    return Err(PublishError::Unauthorized);
  }
  let grant = store
    .publishing_grant()
    .map_err(|_| PublishError::Unauthorized)?;
  Ok((account, PublisherKey::from_grant(&grant)?))
}

fn publishing_client(app: &AppHandle) -> Result<reqwest::Client, PublishError> {
  sjmcl_client_builder(app, true)
    .https_only(true)
    .redirect(reqwest::redirect::Policy::none())
    .timeout(Duration::from_secs(15))
    .build()
    .map_err(|_| PublishError::RequestFailed)
}

#[tauri::command]
pub async fn retrieve_campus_publisher(app: AppHandle) -> Result<PublisherStatus, PublishError> {
  let (_, key) = publisher_key(&app).await?;
  Ok(PUBLISHER.status(&key))
}

#[tauri::command]
pub async fn retrieve_published_campus_draft(
  app: AppHandle,
) -> Result<PublishedDraft, PublishError> {
  let account = account_store(&app, false)
    .await
    .map_err(|_| PublishError::Unauthorized)?
    .account_uuid
    .ok_or(PublishError::Unauthorized)?;
  let current = read_file(&publishing_client(&app)?, &PUBLISHER.target()?).await?;
  preflight::remember_published(account, &current)?;
  Ok(current)
}

#[tauri::command]
pub async fn retrieve_previous_campus_draft(
  app: AppHandle,
) -> Result<Option<PublishedDraft>, PublishError> {
  account_store(&app, false)
    .await
    .map_err(|_| PublishError::Unauthorized)?;
  crate::maintenance::gitlab::read_previous_file(
    &publishing_client(&app)?,
    &PUBLISHER.history()?,
    &PUBLISHER.target()?,
  )
  .await
}

#[tauri::command]
pub async fn check_campus_draft(
  app: AppHandle,
  draft: CampusDraft,
  progress: tauri::ipc::Channel<CheckProgress>,
) -> Result<CheckReport, String> {
  let owner = account_store(&app, false)
    .await
    .map_err(|_| "UNAUTHORIZED")?;
  let account = owner.account_uuid.ok_or("UNAUTHORIZED")?;
  if selected_microsoft_player(&app).map(|player| player.uuid) != Some(account) {
    return Err("UNAUTHORIZED".into());
  }
  preflight::run(&app, account, &draft, progress).await
}

#[tauri::command]
pub fn cancel_campus_check() {
  preflight::cancel();
}

#[tauri::command]
pub async fn publish_campus_draft(
  app: AppHandle,
  draft: CampusDraft,
  revision: String,
  publisher_id: String,
) -> Result<PublishStatus, PublishError> {
  let (account, key) = publisher_key(&app).await?;
  preflight::authorize_publish(account, &revision, &draft)?;
  key
    .publish(&publishing_client(&app)?, &publisher_id, &revision, &draft)
    .await
}

#[tauri::command]
pub async fn apply_campus_preview(
  app: AppHandle,
  draft: Option<CampusDraft>,
) -> Result<(), MaintenanceError> {
  let store = account_store(&app, false).await?;
  match draft {
    Some(draft) => store.apply_preview(&draft),
    None => store.clear_preview(),
  }
}

#[tauri::command]
pub async fn retrieve_campus_preview(
  app: AppHandle,
) -> Result<Option<CampusDraft>, MaintenanceError> {
  let store = store(&app)?;
  let preview = store.load_preview()?;
  if let Some(uuid) = store.account_uuid.filter(|_| preview.is_some()) {
    verify_microsoft_account(&app, uuid).await?;
  }
  Ok(preview)
}

#[tauri::command]
pub async fn retrieve_community_draft(app: AppHandle) -> Result<CommunityDraft, MaintenanceError> {
  account_store(&app, false).await?.load_community()
}

#[tauri::command]
pub async fn save_community_draft(
  app: AppHandle,
  draft: CommunityDraft,
) -> Result<(), MaintenanceError> {
  account_store(&app, false).await?.save_community(&draft)
}

#[tauri::command]
pub async fn retrieve_published_rewards(app: AppHandle) -> Result<PublishedRewards, PublishError> {
  account_store(&app, false)
    .await
    .map_err(|_| PublishError::Unauthorized)?;
  send(publishing_client(&app)?.get(PUBLISHER.community_relay()?))
    .await?
    .json()
    .await
    .map_err(|_| PublishError::Unavailable)
}

#[tauri::command]
pub async fn publish_community_reward(
  app: AppHandle,
  id: String,
  revision: String,
  withdraw: bool,
) -> Result<PublishStatus, PublishError> {
  let (account, key) = publisher_key(&app).await?;
  let store = store(&app).map_err(|_| PublishError::Unauthorized)?;
  if store.account_uuid != Some(account) {
    return Err(PublishError::Unauthorized);
  }
  if id.is_empty() || id.len() > 128 {
    return Err(PublishError::InvalidDraft);
  }
  let draft = if withdraw {
    serde_json::json!({ "id": id, "offer": null })
  } else {
    let saved = store
      .load_community()
      .map_err(|_| PublishError::InvalidDraft)?;
    let offer = saved
      .approved_reward(&id)
      .ok_or(PublishError::InvalidDraft)?;
    serde_json::json!({ "id": id, "offer": offer })
  };
  key
    .submit(
      &publishing_client(&app)?,
      PUBLISHER.community_relay()?,
      "saumcl-community-publish-v1",
      &revision,
      &draft,
    )
    .await
}

#[tauri::command]
pub async fn export_community_feed(
  app: AppHandle,
  draft: CommunityDraft,
  path: PathBuf,
) -> Result<(), MaintenanceError> {
  account_store(&app, false)
    .await?
    .export_community(&draft, &path)
}

#[tauri::command]
pub async fn apply_community_preview(
  app: AppHandle,
  draft: Option<CommunityDraft>,
) -> Result<(), MaintenanceError> {
  account_store(&app, false)
    .await?
    .preview_community(draft.as_ref())
}

#[tauri::command]
pub async fn retrieve_community_preview(
  app: AppHandle,
) -> Result<Option<CommunityFeed>, MaintenanceError> {
  let store = store(&app)?;
  let preview = store.load_community_preview()?;
  if let Some(uuid) = store.account_uuid.filter(|_| preview.is_some()) {
    verify_microsoft_account(&app, uuid).await?;
  }
  Ok(preview)
}
