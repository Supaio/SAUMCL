//! Check the actual client files without launching a game or committing a draft.
use futures::{StreamExt, stream};
use serde::Serialize;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, ipc::Channel};
use tauri_plugin_http::reqwest::Client;
use tokio::sync::watch;
use url::Url;
use uuid::Uuid;

use crate::instance::campus::{TemporaryPack, campus_cache, download_pack};
use crate::instance::helpers::campus_plan::{
  MAX_PACK_BYTES, archive_mods, hash_archive, matches_client, validate_archive,
};
use crate::instance::helpers::modpack::curseforge::{
  CurseForgeManifest, downloads::resolve_release, safe_component,
};
use crate::instance::helpers::modpack::import::{ModpackManifest, ModpackMetaInfo};
use crate::instance::helpers::modpack::modrinth::ModrinthManifest;
use crate::maintenance::hosting::PreviewFile;
use crate::maintenance::publish::{PublishError, PublishedDraft};
use crate::maintenance::storage::CampusDraft;
use crate::resource::helpers::curseforge::IndexedFile;
use crate::resource::models::OtherResourceSource;

const VALID_FOR: Duration = Duration::from_secs(600);
const MAX_ADDON: u64 = 256 * 1024 * 1024;

#[derive(Serialize)]
pub struct CheckProgress {
  checked: usize,
  total: usize,
}

#[derive(Serialize)]
struct Problem {
  name: String,
  reason: String,
}

#[derive(Default, Serialize)]
pub struct CheckReport {
  checked: usize,
  issues: Vec<Problem>,
}

impl CheckReport {
  fn record(&mut self, name: String, outcome: Result<(), String>) {
    self.checked += 1;
    if let Err(reason) = outcome {
      self.issues.push(Problem { name, reason });
    }
  }
}

// Keep in sync with campusPackFiles in the maintenance UI. Display names and
// the preload switch do not change any bytes downloaded by the player.
fn pack_files(draft: &CampusDraft) -> Result<[u8; 32], PublishError> {
  let client = draft.client.as_ref();
  let extras: Vec<_> = draft
    .extra_mods()
    .iter()
    .map(|item| (&item.file_name, &item.url, &item.sha1))
    .collect();
  let bytes = serde_json::to_vec(&(
    &draft.minecraft_version,
    &draft.loader,
    &draft.loader_version,
    &draft.modpack_version,
    &draft.modpack_url,
    &draft.modpack_sha256,
    client.map_or("direct", |item| item.source.as_str()),
    client.and_then(|item| item.project_id),
    client.and_then(|item| item.file_id),
    client.map_or(&[][..], |item| item.included_mods.as_slice()),
    extras,
  ))
  .map_err(|_| PublishError::InvalidDraft)?;
  Ok(Sha256::digest(bytes).into())
}

struct Approval {
  account: Uuid,
  files: [u8; 32],
  at: Instant,
}

struct PublishedPack {
  account: Uuid,
  revision: String,
  files: [u8; 32],
}

struct CheckState {
  stop: Option<watch::Sender<bool>>,
  passed: Option<Approval>,
  published: Option<PublishedPack>,
}

static STATE: Mutex<CheckState> = Mutex::new(CheckState {
  stop: None,
  passed: None,
  published: None,
});

impl PublishedPack {
  fn from_read(account: Uuid, current: &PublishedDraft) -> Result<Self, PublishError> {
    Ok(Self {
      account,
      revision: current.revision.clone(),
      files: pack_files(&current.profile)?,
    })
  }

  fn authorize(
    &self,
    account: Uuid,
    revision: &str,
    draft: &CampusDraft,
    passed: Option<&Approval>,
  ) -> Result<(), PublishError> {
    if self.account != account || self.revision != revision {
      return Err(PublishError::Rejected);
    }
    let files = pack_files(draft)?;
    if !draft.has_pack()
      || self.files == files
      || passed.is_some_and(|pass| {
        pass.account == account && pass.files == files && pass.at.elapsed() < VALID_FOR
      })
    {
      return Ok(());
    }
    Err(PublishError::CheckRequired)
  }
}

// The baseline comes only from the trusted read. The relay checks this same
// revision again at write time, including concurrent edits by other maintainers.
pub fn remember_published(account: Uuid, current: &PublishedDraft) -> Result<(), PublishError> {
  let published = PublishedPack::from_read(account, current)?;
  STATE
    .lock()
    .map_err(|_| PublishError::RequestFailed)?
    .published = Some(published);
  Ok(())
}

pub fn authorize_publish(
  account: Uuid,
  revision: &str,
  draft: &CampusDraft,
) -> Result<(), PublishError> {
  let state = STATE.lock().map_err(|_| PublishError::RequestFailed)?;
  state
    .published
    .as_ref()
    .ok_or(PublishError::Rejected)?
    .authorize(account, revision, draft, state.passed.as_ref())
}

pub fn cancel() {
  if let Ok(state) = STATE.lock()
    && let Some(stop) = &state.stop
  {
    let _ = stop.send(true);
  }
}

pub async fn run(
  app: &AppHandle,
  account: Uuid,
  draft: &CampusDraft,
  progress: Channel<CheckProgress>,
) -> Result<CheckReport, String> {
  let (stop, mut cancel) = watch::channel(false);
  {
    let mut state = STATE.lock().map_err(|_| "CHECK_BUSY")?;
    if state.stop.is_some() {
      return Err("CHECK_BUSY".into());
    }
    state.passed = None;
    state.stop = Some(stop);
  }
  let _ = progress.send(CheckProgress {
    checked: 0,
    total: 0,
  });
  let worker_cancel = cancel.clone();
  let result = tokio::select! {
    biased;
    _ = cancel.changed() => Err("CANCELLED".to_string()),
    result = inspect(app, draft, &progress, worker_cancel) => result,
  };
  let mut state = STATE.lock().map_err(|_| "CHECK_BUSY")?;
  state.stop = None;
  if *cancel.borrow() {
    return Err("CANCELLED".into());
  }
  let report = result?;
  if report.issues.is_empty() && !draft.contains_local_files() {
    state.passed = Some(Approval {
      account,
      files: pack_files(draft).map_err(|_| "INVALID_CAMPUS_CONFIG")?,
      at: Instant::now(),
    });
  }
  Ok(report)
}

#[derive(Debug)]
struct RemoteFile {
  name: String,
  url: Url,
  sha1: String,
  sha512: Option<String>,
  size: Option<u64>,
}

impl RemoteFile {
  // Read the whole response in chunks, without populating a player's cache.
  async fn verify(&self, client: &Client) -> Result<(), String> {
    let mut response = client
      .get(self.url.clone())
      .timeout(Duration::from_secs(600))
      .send()
      .await
      .map_err(|_| "PACK_DOWNLOAD_FAILED")?;
    match response.status().as_u16() {
      200 => (),
      401 | 403 => return Err("CHECK_RESTRICTED".into()),
      404 | 410 => return Err("CHECK_MISSING".into()),
      429 => return Err("CHECK_RATE_LIMIT".into()),
      _ => return Err("PACK_DOWNLOAD_FAILED".into()),
    }
    let limit = self.size.unwrap_or(MAX_ADDON);
    if response
      .content_length()
      .is_some_and(|n| n > limit || self.size.is_some_and(|s| s != n))
    {
      return Err("PACK_HASH_MISMATCH".into());
    }
    let mut bytes = 0;
    let mut sha1 = Sha1::new();
    let mut sha512 = Sha512::new();
    while let Some(chunk) = tokio::time::timeout(Duration::from_secs(30), response.chunk())
      .await
      .map_err(|_| "PACK_DOWNLOAD_FAILED")?
      .map_err(|_| "PACK_DOWNLOAD_FAILED")?
    {
      bytes += chunk.len() as u64;
      if bytes > limit {
        return Err("PACK_HASH_MISMATCH".into());
      }
      sha1.update(&chunk);
      if self.sha512.is_some() {
        sha512.update(&chunk);
      }
    }
    if bytes == 0
      || self.size.is_some_and(|s| s != bytes)
      || !hex::encode(sha1.finalize()).eq_ignore_ascii_case(&self.sha1)
      || self
        .sha512
        .as_ref()
        .is_some_and(|s| !hex::encode(sha512.finalize()).eq_ignore_ascii_case(s))
    {
      return Err("PACK_HASH_MISMATCH".into());
    }
    Ok(())
  }
}

#[derive(Default)]
struct Plan {
  files: Vec<RemoteFile>,
  report: CheckReport,
  mods: HashSet<String>,
}

impl Plan {
  fn issue(&mut self, name: String, reason: &str) {
    self.report.record(name, Err(reason.into()));
  }

  fn modrinth(&mut self, manifest: ModrinthManifest) {
    let mut paths = HashSet::new();
    for file in manifest.files {
      if file.env.is_some_and(|env| env.client == "unsupported") {
        continue;
      }
      if !paths.insert(file.path.to_lowercase()) {
        self.issue(file.path, "EXTRA_MOD_CONFLICT");
        continue;
      }
      // Mirror get_download_params: the player uses the first URL for this path.
      let Some(url) = file.downloads.first().and_then(|u| Url::parse(u).ok()) else {
        self.issue(file.path, "CHECK_MISSING");
        continue;
      };
      if !file.path.split('/').all(safe_component)
        || file.file_size > MAX_PACK_BYTES
        || file.hashes.sha1.len() != 40
        || file.hashes.sha512.len() != 128
        || !file
          .hashes
          .sha1
          .bytes()
          .chain(file.hashes.sha512.bytes())
          .all(|b| b.is_ascii_hexdigit())
      {
        self.issue(file.path, "PACK_FORMAT_UNSUPPORTED");
        continue;
      }
      self.files.push(RemoteFile {
        name: file.path,
        url,
        sha1: file.hashes.sha1,
        sha512: Some(file.hashes.sha512),
        size: Some(file.file_size),
      });
    }
  }

  fn curseforge(&mut self, required: &HashSet<(u64, u64)>, entries: Vec<IndexedFile>) {
    let mut indexed = HashMap::new();
    for entry in entries {
      if let Some(id) = entry.id()
        && required.contains(&id)
      {
        if indexed.insert(id, entry).is_some() {
          self.issue(
            format!("CurseForge #{} / #{}", id.0, id.1),
            "EXTRA_MOD_CONFLICT",
          );
        }
      }
    }
    for &id in required {
      let Some(entry) = indexed.remove(&id) else {
        self.issue(
          format!("CurseForge #{} / #{}", id.0, id.1),
          "CURSEFORGE_FILES_MISSING",
        );
        continue;
      };
      let name = entry.name.clone();
      let Some((file, url)) = entry.into_download(id) else {
        self.issue(name, "CHECK_UNAVAILABLE");
        continue;
      };
      if file.folder == "mods" && !self.mods.insert(file.name.to_lowercase()) {
        self.issue(name, "EXTRA_MOD_CONFLICT");
        continue;
      }
      self.files.push(RemoteFile {
        name,
        url,
        sha1: file.sha1,
        sha512: None,
        size: Some(file.size),
      });
    }
  }

  fn additions(&mut self, cache: &Path, draft: &CampusDraft) {
    for item in draft.extra_mods() {
      let name = item.file_name.clone();
      if !safe_component(&name)
        || !self.mods.insert(name.to_lowercase())
        || self
          .files
          .iter()
          .any(|f| f.sha1.eq_ignore_ascii_case(&item.sha1))
      {
        self.issue(name, "EXTRA_MOD_CONFLICT");
      } else if item.url.is_empty() {
        let mut local = PreviewFile {
          name: name.clone(),
          digest: item.sha1.to_ascii_lowercase(),
          pack: false,
          bytes: 0,
          reused: false,
        };
        let path = cache.join(format!("{}.jar", local.digest));
        let result = local.size(&path).and_then(|bytes| {
          local.bytes = bytes;
          local.verify(&path)
        });
        self.report.record(name, result);
      } else if let Ok(url) = Url::parse(&item.url) {
        self.files.push(RemoteFile {
          name,
          url,
          sha1: item.sha1.clone(),
          sha512: None,
          size: None,
        });
      } else {
        self.issue(name, "INVALID_MOD");
      }
    }
  }
}

fn base_plan(
  path: &Path,
  local_hash: Option<&str>,
  cancel: &watch::Receiver<bool>,
) -> Result<Plan, String> {
  if let Some(expected) = local_hash {
    if !path.is_file() {
      return Err("LOCAL_FILE_MISSING".into());
    }
    validate_archive(path)?;
    if !hash_archive(path)?.eq_ignore_ascii_case(expected) {
      return Err("PACK_HASH_MISMATCH".into());
    }
  }
  let mut plan = Plan::default();
  plan.mods = archive_mods(path)?
    .into_iter()
    .map(|name| name.to_lowercase())
    .collect();
  let file = File::open(path).map_err(|_| "PACK_READ_FAILED")?;
  let mut zip = zip::ZipArchive::new(file).map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
  // Validate compressed content (including overrides) without extracting files.
  for index in 0..zip.len() {
    if *cancel.borrow() {
      return Err("CANCELLED".into());
    }
    let mut entry = zip.by_index(index).map_err(|_| "PACK_READ_FAILED")?;
    if !entry.is_dir() && std::io::copy(&mut entry, &mut std::io::sink()).is_err() {
      plan.issue(
        entry.name().map_err(|_| "PACK_READ_FAILED")?.to_string(),
        "PACK_HASH_MISMATCH",
      );
    }
  }
  Ok(plan)
}

async fn inspect(
  app: &AppHandle,
  draft: &CampusDraft,
  progress: &Channel<CheckProgress>,
  cancel: watch::Receiver<bool>,
) -> Result<CheckReport, String> {
  draft.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  if !draft.has_pack() {
    return Err("MISSING_PACK_URL".into());
  }
  if draft.modpack_version.trim().is_empty() {
    return Err("PACK_VERSION_REQUIRED".into());
  }
  let cache = campus_cache(app).await?;
  let _temporary;
  let path = if draft.local_pack() {
    cache.join(format!("{}.zip", draft.modpack_sha256.to_ascii_lowercase()))
  } else {
    let (path, _) = download_pack(app, draft, false).await?;
    _temporary = TemporaryPack(path.clone());
    path
  };
  let archive = path.clone();
  let hash = draft.local_pack().then(|| draft.modpack_sha256.clone());
  let mut plan =
    tauri::async_runtime::spawn_blocking(move || base_plan(&archive, hash.as_deref(), &cancel))
      .await
      .map_err(|_| "PACK_READ_FAILED")??;
  let file = File::open(&path).map_err(|_| "PACK_READ_FAILED")?;
  let metadata = ModpackMetaInfo::from_archive(app, &file)
    .await
    .map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
  let loader = metadata.mod_loader.unwrap_or_default();
  let matches = matches_client(
    draft,
    &metadata.client_version,
    &loader.loader_type.to_string(),
    &loader.version,
    Some(&draft.modpack_version),
  );
  plan.report.record(
    metadata.name,
    if matches {
      Ok(())
    } else {
      Err("PACK_VERSION_MISMATCH".into())
    },
  );
  let client = app.state::<Client>().inner().clone();
  let pinned = draft
    .client
    .as_ref()
    .and_then(|c| c.project_id.zip(c.file_id));
  match metadata.modpack_source {
    OtherResourceSource::CurseForge => {
      let pack = CurseForgeManifest::from_archive(&file)
        .ok()
        .flatten()
        .ok_or("PACK_FORMAT_UNSUPPORTED")?;
      let required = pack.required_files();
      if !required.is_empty() {
        let filename = format!("{}.zip", draft.modpack_sha256.to_ascii_lowercase());
        match resolve_release(&client, &pack, &filename, pinned).await {
          Ok(release) => plan.curseforge(&required, release.files),
          Err(_) => {
            for (project, file) in required {
              plan.issue(
                format!("CurseForge #{project} / #{file}"),
                "CHECK_UNAVAILABLE",
              );
            }
          }
        }
      }
    }
    _ if pinned.is_some() => return Err("PACK_FORMAT_UNSUPPORTED".into()),
    OtherResourceSource::Modrinth => {
      let manifest =
        ModrinthManifest::from_archive(&file).map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
      plan.modrinth(manifest);
    }
    _ => (),
  }
  let snapshot = draft.clone();
  let plan = tauri::async_runtime::spawn_blocking(move || {
    plan.additions(&cache, &snapshot);
    plan
  })
  .await
  .map_err(|_| "PACK_READ_FAILED")?;
  let Plan {
    mut report, files, ..
  } = plan;
  let total = report.checked + files.len();
  let update = |checked| {
    let _ = progress.send(CheckProgress { checked, total });
  };
  update(report.checked);
  let mut queue = stream::iter(files)
    .map(|file| {
      let client = client.clone();
      async move {
        let result = file.verify(&client).await;
        (file.name, result)
      }
    })
    .buffer_unordered(4);
  while let Some((name, result)) = queue.next().await {
    report.record(name, result);
    update(report.checked);
  }
  report.issues.sort_by(|a, b| a.name.cmp(&b.name));
  Ok(report)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::maintenance::storage::{CampusClient, CampusMod};
  use serde_json::json;

  #[test]
  fn local_pack_is_read_only_and_rejects_changed_files_or_cancellation() {
    use std::io::Write;
    let sample = TemporaryPack(std::env::temp_dir().join(format!("{}.zip", Uuid::new_v4())));
    let mut zip = zip::ZipWriter::new(File::create(&sample.0).unwrap());
    zip
      .start_file(
        "overrides/mods/Extra.jar",
        zip::write::SimpleFileOptions::default(),
      )
      .unwrap();
    zip.write_all(b"local test data").unwrap();
    drop(zip.finish().unwrap());
    let hash = hash_archive(&sample.0).unwrap();
    let (stop, cancel) = watch::channel(false);
    let plan = base_plan(&sample.0, Some(&hash), &cancel).unwrap();
    assert!(plan.mods.contains("extra.jar"));
    assert!(
      matches!(base_plan(&sample.0, Some(&"0".repeat(64)), &cancel), Err(e) if e == "PACK_HASH_MISMATCH")
    );
    stop.send(true).unwrap();
    assert!(matches!(base_plan(&sample.0, Some(&hash), &cancel), Err(e) if e == "CANCELLED"));
    assert_eq!(hash_archive(&sample.0).unwrap(), hash);
  }

  #[test]
  fn unchanged_pack_allows_notices_and_shutdown_without_a_check() {
    let current = PublishedDraft {
      revision: "current".into(),
      profile: CampusDraft {
        modpack_version: "1".into(),
        modpack_url: "https://example.invalid/unavailable.mrpack".into(),
        ..Default::default()
      },
    };
    let account = Uuid::new_v4();
    let baseline = PublishedPack::from_read(account, &current).unwrap();
    let mut draft = current.profile.clone();
    draft.announcement = "Maintenance".into();
    draft.server_address = "campus.example.invalid".into();
    draft.maintenance = false;
    draft.current_round = Some(20);
    draft.next_round = Some(21);
    draft.round_state = crate::maintenance::storage::CampusRoundState::Ended;
    draft.offline_since = Some("2026-01-01T00:00:00Z".into());
    draft.client = Some(CampusClient {
      source: "direct".into(),
      preload: false,
      ..Default::default()
    });
    assert_eq!(baseline.authorize(account, "current", &draft, None), Ok(()));
    assert_eq!(
      baseline.authorize(account, "stale", &draft, None),
      Err(PublishError::Rejected)
    );
    assert_eq!(
      baseline.authorize(Uuid::new_v4(), "current", &draft, None),
      Err(PublishError::Rejected)
    );
    draft.modpack_url.push_str("?new");
    assert_eq!(
      baseline.authorize(account, "current", &draft, None),
      Err(PublishError::CheckRequired)
    );
  }

  #[test]
  fn approval_is_limited_to_one_account_exact_pack_and_ten_minutes() {
    let account = Uuid::new_v4();
    let baseline = PublishedPack::from_read(
      account,
      &PublishedDraft {
        revision: "current".into(),
        profile: CampusDraft::default(),
      },
    )
    .unwrap();
    let mut draft = CampusDraft {
      modpack_version: "1".into(),
      modpack_url: "https://example.invalid/client.zip".into(),
      client: Some(CampusClient {
        source: "curseforge".into(),
        project_id: Some(10),
        file_id: Some(20),
        extra_mods: vec![CampusMod {
          name: "Extra".into(),
          file_name: "extra.jar".into(),
          url: "https://cdn.modrinth.com/data/123/extra.jar".into(),
          sha1: "a".repeat(40),
        }],
        ..Default::default()
      }),
      ..Default::default()
    };
    let mut pass = Approval {
      account,
      files: pack_files(&draft).unwrap(),
      at: Instant::now(),
    };
    let authorize = |profile: &CampusDraft, pass: &Approval| {
      baseline.authorize(account, "current", profile, Some(pass))
    };
    draft.announcement = "Open".into();
    draft.maintenance = false;
    assert_eq!(authorize(&draft, &pass), Ok(()));
    let rejected = Err(PublishError::CheckRequired);
    for edit in [
      (|d: &mut CampusDraft| d.modpack_version = "2".into()) as fn(&mut CampusDraft),
      |d| d.modpack_sha256 = "a".repeat(64),
      |d| d.minecraft_version = "1.21".into(),
      |d| d.loader = crate::maintenance::storage::CampusLoader::Fabric,
      |d| d.loader_version = "2".into(),
      |d| d.client.as_mut().unwrap().file_id = Some(21),
      |d| d.client.as_mut().unwrap().project_id = Some(11),
      |d| {
        d.client
          .as_mut()
          .unwrap()
          .included_mods
          .push("base.jar".into())
      },
      |d| d.client.as_mut().unwrap().extra_mods[0].sha1 = "b".repeat(40),
      |d| {
        d.client.as_mut().unwrap().extra_mods[0]
          .url
          .push_str("?new")
      },
      |d| d.client.as_mut().unwrap().extra_mods.clear(),
    ] {
      let mut changed = draft.clone();
      edit(&mut changed);
      assert_eq!(authorize(&changed, &pass), rejected);
    }
    pass.account = Uuid::new_v4();
    assert_eq!(authorize(&draft, &pass), rejected);
    pass.account = account;
    pass.at -= VALID_FOR;
    assert_eq!(authorize(&draft, &pass), rejected);
  }

  #[test]
  fn curseforge_reports_each_missing_or_unavailable_pin_and_skips_unlisted_files() {
    let entry = |id: u64, url: Option<&str>| {
      serde_json::from_value(json!({
        "curseforge":{"project":"5","file":id.to_string()},
        "name":format!("{id}.jar"), "path":"mods/", "sha1":"b".repeat(40), "size":5, "url":url
      }))
      .unwrap()
    };
    let mut plan = Plan::default();
    plan.curseforge(
      &HashSet::from([(5, 1001), (5, 1002), (5, 1003)]),
      vec![
        entry(1001, Some("https://edge.forgecdn.net/files/1/1/1001.jar")),
        entry(1002, None),
        entry(1004, None),
      ],
    );
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].name, "1001.jar");
    assert_eq!(plan.report.issues.len(), 2);
    assert!(
      plan
        .report
        .issues
        .iter()
        .any(|e| e.name == "1002.jar" && e.reason == "CHECK_UNAVAILABLE")
    );
    assert!(
      plan
        .report
        .issues
        .iter()
        .any(|e| e.name.contains("#1003") && e.reason == "CURSEFORGE_FILES_MISSING")
    );
    let extra = |name: &str, digest: &str| CampusMod {
      name: name.into(),
      file_name: name.into(),
      url: format!("https://edge.forgecdn.net/files/1/1/{name}"),
      sha1: digest.repeat(40),
    };
    let draft = CampusDraft {
      client: Some(CampusClient {
        extra_mods: vec![
          extra("1001.JAR", "a"),
          extra("duplicate.jar", "b"),
          extra("new.jar", "c"),
        ],
        ..Default::default()
      }),
      ..Default::default()
    };
    plan.additions(Path::new("."), &draft);
    assert_eq!(plan.files.len(), 2);
    assert_eq!(plan.files[1].name, "new.jar");
    assert!(
      plan.report.issues[2..]
        .iter()
        .all(|e| e.reason == "EXTRA_MOD_CONFLICT")
    );
    assert_eq!(plan.report.issues.len(), 4);
  }

  #[test]
  fn modrinth_keeps_client_files_and_reports_missing_downloads() {
    let sample = |name: &str, client: &str, downloads: Vec<&str>| {
      json!({
        "path":name, "env":{"client":client,"server":"required"},
        "hashes":{"sha1":"a".repeat(40),"sha512":"f".repeat(128)},
        "fileSize":5,"downloads":downloads
      })
    };
    let mut plan = Plan::default();
    plan.modrinth(serde_json::from_value(json!({
      "formatVersion":1,"game":"minecraft","versionId":"test","name":"Local sample",
      "dependencies":{"minecraft":"1.20.1"},
      "files":[sample("mods/client.jar","required",vec!["https://example.invalid/client.jar"]),
        sample("mods/server.jar","unsupported",vec![]),sample("mods/missing.jar","required",vec![])]
    })).unwrap());
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].sha512.as_ref().unwrap().len(), 128);
    assert_eq!(plan.report.issues.len(), 1);
    assert_eq!(plan.report.issues[0].name, "mods/missing.jar");
  }

  #[tokio::test]
  async fn local_responses_require_success_size_and_both_digests() {
    use axum::{Router, http::StatusCode, routing::get};
    let api = Router::new()
      .route("/ok", get(|| async { "sample" }))
      .route("/denied", get(|| async { StatusCode::FORBIDDEN }))
      .route("/slow", get(|| async { StatusCode::TOO_MANY_REQUESTS }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, api).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let mut file = RemoteFile {
      name: "sample.jar".into(),
      url: format!("http://{address}/ok").parse().unwrap(),
      sha1: hex::encode(Sha1::digest(b"sample")),
      sha512: Some(hex::encode(Sha512::digest(b"sample"))),
      size: Some(6),
    };
    assert!(file.verify(&client).await.is_ok());
    file.size = Some(7);
    assert_eq!(
      file.verify(&client).await.unwrap_err(),
      "PACK_HASH_MISMATCH"
    );
    file.size = None;
    file.sha512 = Some("0".repeat(128));
    assert_eq!(
      file.verify(&client).await.unwrap_err(),
      "PACK_HASH_MISMATCH"
    );
    file.sha512 = None;
    file.sha1 = "0".repeat(40);
    assert_eq!(
      file.verify(&client).await.unwrap_err(),
      "PACK_HASH_MISMATCH"
    );
    for (path, reason) in [
      ("/denied", "CHECK_RESTRICTED"),
      ("/missing", "CHECK_MISSING"),
      ("/slow", "CHECK_RATE_LIMIT"),
    ] {
      file.url.set_path(path);
      assert_eq!(file.verify(&client).await.unwrap_err(), reason);
    }
    server.abort();
  }
}
