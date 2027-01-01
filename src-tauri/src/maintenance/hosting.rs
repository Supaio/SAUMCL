//! File-only rehearsal. No network client or public publishing credentials.
use serde::{Deserialize, Serialize};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

use crate::instance::helpers::campus_plan::{
  MAX_PACK_BYTES, PENDING_FILE, clean_incomplete, client_key, hash_archive, validate_archive,
};
use crate::maintenance::storage::CampusDraft;

const MAX_MOD_BYTES: u64 = 256 * 1024 * 1024;
const RESERVE: u64 = 1024 * 1024;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum PreviewStep {
  Check,
  Upload,
  Download,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewFile {
  pub name: String,
  pub bytes: u64,
  pub digest: String,
  pub pack: bool,
  pub reused: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostingReport {
  pub step: PreviewStep,
  pub files: Vec<PreviewFile>,
  pub bytes: u64,
  pub external_files: usize,
  pub config_id: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub installation: Option<InstallationReport>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallationReport {
  pub bundled_files: usize,
  pub added_mods: usize,
  pub pending_files: usize,
}

// The envelope is deliberately incompatible with the public campus profile.
// No filesystem paths, bearer credentials or online storage identifiers.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MockConfig {
  scope: String,
  published: bool,
  profile: CampusDraft,
}

impl PreviewFile {
  fn key(&self) -> String {
    format!("{}.{}", self.digest, if self.pack { "zip" } else { "jar" })
  }

  pub(crate) fn size(&self, path: &Path) -> Result<u64, String> {
    let info = fs::symlink_metadata(path).map_err(|_| "LOCAL_FILE_MISSING")?;
    if !info.is_file() || info.len() == 0 {
      return Err("LOCAL_FILE_MISSING".into());
    }
    if info.len()
      > if self.pack {
        MAX_PACK_BYTES
      } else {
        MAX_MOD_BYTES
      }
    {
      return Err("PACK_TOO_LARGE".into());
    }
    Ok(info.len())
  }

  pub(crate) fn verify(&self, path: &Path) -> Result<(), String> {
    if self.size(path)? != self.bytes {
      return Err("PACK_HASH_MISMATCH".into());
    }
    let mut file = File::open(path).map_err(|_| "PACK_READ_FAILED")?;
    let hash = if self.pack {
      hash_archive(path)?
    } else {
      let mut digest = Sha1::new();
      std::io::copy(&mut file, &mut digest).map_err(|_| "PACK_READ_FAILED")?;
      hex::encode(digest.finalize())
    };
    if hash != self.digest {
      return Err("PACK_HASH_MISMATCH".into());
    }
    validate_archive(path)?;
    let zip = zip::ZipArchive::new(File::open(path).map_err(|_| "PACK_READ_FAILED")?)
      .map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
    let recognized = zip.file_names().flatten().any(|entry| {
      let name = entry.as_ref();
      if self.pack {
        matches!(
          name,
          "manifest.json" | "modrinth.index.json" | "mmc-pack.json"
        ) || name.ends_with("/mmc-pack.json")
      } else {
        matches!(
          name,
          "fabric.mod.json"
            | "quilt.mod.json"
            | "META-INF/mods.toml"
            | "META-INF/neoforge.mods.toml"
            | "mcmod.info"
            | "META-INF/MANIFEST.MF"
            | "litemod.json"
        )
      }
    });
    if !recognized {
      return Err(
        if self.pack {
          "PACK_FORMAT_UNSUPPORTED"
        } else {
          "INVALID_MOD"
        }
        .into(),
      );
    }
    Ok(())
  }
}

fn create_dir(path: &Path) -> Result<(), String> {
  fs::create_dir_all(path).map_err(|_| "PACK_WRITE_FAILED")?;
  if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.is_symlink()) {
    return Err("PACK_UNSAFE_PATH".into());
  }
  Ok(())
}

fn write_atomic(path: &Path, data: impl Read, check: Option<&PreviewFile>) -> Result<(), String> {
  let part = path.with_file_name(format!("{}.part", Uuid::new_v4()));
  let mut output = OpenOptions::new()
    .write(true)
    .create_new(true)
    .open(&part)
    .map_err(|_| "PACK_WRITE_FAILED")?;
  let result = (|| {
    let limit = check.map_or(128 * 1024, |item| item.bytes);
    std::io::copy(&mut data.take(limit + 1), &mut output).map_err(|_| "PACK_WRITE_FAILED")?;
    output.flush().map_err(|_| "PACK_WRITE_FAILED")?;
    drop(output);
    if let Some(item) = check {
      item.verify(&part)?;
    }
    fs::rename(&part, path).map_err(|_| "PACK_WRITE_FAILED".to_string())
  })();
  if result.is_err() {
    let _ = fs::remove_file(part);
  }
  result
}

pub fn available_space(cache: &Path) -> Result<u64, String> {
  let real = cache.canonicalize().map_err(|_| "PACK_READ_FAILED")?;
  let disks = sysinfo::Disks::new_with_refreshed_list();
  disks
    .list()
    .iter()
    .filter_map(|disk| {
      let mount = disk.mount_point().canonicalize().ok()?;
      real
        .starts_with(&mount)
        .then_some((mount.components().count(), disk.available_space()))
    })
    .max_by_key(|(depth, _)| *depth)
    .map(|(_, free)| free)
    .ok_or_else(|| "HOST_SPACE_UNKNOWN".into())
}

fn plan(profile: &CampusDraft) -> Vec<PreviewFile> {
  let mut files = Vec::new();
  if profile.local_pack() {
    files.push(PreviewFile {
      name: profile
        .client
        .as_ref()
        .map(|p| p.name.clone())
        .unwrap_or_default(),
      digest: profile.modpack_sha256.to_ascii_lowercase(),
      pack: true,
      bytes: 0,
      reused: false,
    });
  }
  for item in profile
    .extra_mods()
    .iter()
    .filter(|item| item.url.is_empty())
  {
    files.push(PreviewFile {
      name: item.file_name.clone(),
      digest: item.sha1.to_ascii_lowercase(),
      pack: false,
      bytes: 0,
      reused: false,
    });
  }
  files
}

pub fn simulate(
  cache: &Path,
  account: Uuid,
  draft: CampusDraft,
  step: PreviewStep,
  free: u64,
  assemble: impl FnOnce(&CampusDraft, &Path, u64) -> Result<InstallationReport, String>,
) -> Result<HostingReport, String> {
  draft.validate().map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  if !draft.contains_local_files() || !draft.has_pack() {
    return Err("LOCAL_FILE_MISSING".into());
  }
  if draft.modpack_version.trim().is_empty() {
    return Err("PACK_VERSION_REQUIRED".into());
  }
  let config = MockConfig {
    scope: "saumcl-local-host-v1".into(),
    published: false,
    profile: draft,
  };
  let json = serde_json::to_vec(&config).map_err(|_| "INVALID_CAMPUS_CONFIG")?;
  let config_id = hex::encode(Sha256::digest(&json));
  let preview = cache.join("hosting-preview");
  let root = preview.join(account.simple().to_string());
  let objects = root.join("objects");
  let manifest = root.join(format!("{config_id}.json"));
  let player = root.join("player");
  for dir in [&preview, &root, &objects] {
    create_dir(dir)?;
  }
  // The simulated player only uses the immutable mock configuration and hosted objects.
  let profile = if step == PreviewStep::Download {
    let mut bytes = Vec::new();
    File::open(&manifest)
      .map_err(|_| "HOST_NOT_STAGED")?
      .take(128 * 1024)
      .read_to_end(&mut bytes)
      .map_err(|_| "HOST_NOT_STAGED")?;
    if bytes != json {
      return Err("HOST_NOT_STAGED".into());
    }
    serde_json::from_slice::<MockConfig>(&bytes)
      .map_err(|_| "HOST_NOT_STAGED")?
      .profile
  } else {
    config.profile
  };
  let mut files = plan(&profile);
  let external_files = profile.extra_mods().len() + 1 - files.len();
  let mut bytes = 0;
  let source = if step == PreviewStep::Download {
    objects.as_path()
  } else {
    cache
  };
  for item in &mut files {
    item.bytes = item.size(&source.join(item.key()))?;
    bytes += item.bytes;
    if bytes > MAX_PACK_BYTES {
      return Err("HOST_CAPACITY".into());
    }
  }
  let installation = if step == PreviewStep::Download {
    if free < bytes + RESERVE {
      return Err("HOST_DISK_FULL".into());
    }
    create_dir(&player)?;
    Some(verify_player(
      &player,
      &objects,
      &profile,
      &files,
      &config_id,
      |profile, attempt| assemble(profile, attempt, free - bytes - RESERVE),
    )?)
  } else {
    // Finish every check before creating the first hosted object.
    let mut required = bytes + RESERVE;
    for item in &mut files {
      item.verify(&cache.join(item.key()))?;
      item.reused = item.verify(&objects.join(item.key())).is_ok();
      if !item.reused {
        required += item.bytes;
      }
    }
    if free < required {
      return Err("HOST_DISK_FULL".into());
    }
    if step == PreviewStep::Upload {
      for item in files.iter().filter(|item| !item.reused) {
        let input = File::open(cache.join(item.key())).map_err(|_| "LOCAL_FILE_MISSING")?;
        write_atomic(&objects.join(item.key()), input, Some(item))?;
      }
      // Failed attempts can reuse complete objects, never a half-written manifest.
      write_atomic(&manifest, json.as_slice(), None)?;
    }
    None
  };
  Ok(HostingReport {
    step,
    files,
    bytes,
    external_files,
    config_id,
    installation,
  })
}

fn verify_player(
  player: &Path,
  objects: &Path,
  profile: &CampusDraft,
  files: &[PreviewFile],
  config_id: &str,
  assemble: impl FnOnce(&CampusDraft, &Path) -> Result<InstallationReport, String>,
) -> Result<InstallationReport, String> {
  let attempt: PathBuf = player.join(format!("SAUMCL-CLMC-{}", Uuid::new_v4().simple()));
  fs::create_dir(&attempt).map_err(|_| "PACK_WRITE_FAILED")?;
  if fs::write(attempt.join(PENDING_FILE), "Local verification").is_err() {
    let _ = fs::remove_dir(&attempt);
    return Err("PACK_WRITE_FAILED".into());
  }
  let result = (|| {
    let mods = attempt.join("mods");
    create_dir(&mods)?;
    for item in files {
      let source = objects.join(item.key());
      let target = if item.pack {
        attempt.join("client.zip")
      } else {
        mods.join(&item.name)
      };
      let input = File::open(source).map_err(|_| "LOCAL_FILE_MISSING")?;
      write_atomic(&target, input, Some(item))?;
    }
    assemble(profile, &attempt)
  })();
  // The test never creates a launchable instance. Discard the isolated copy on both paths.
  if !clean_incomplete(player, &attempt) {
    return Err("HOST_CLEANUP_FAILED".into());
  }
  let installation = result?;
  let receipt = serde_json::json!({
    "configId": config_id,
    "clientKey": client_key(profile),
    "published": false,
    "installation": installation
  });
  write_atomic(
    &player.join("last-verified.json"),
    receipt.to_string().as_bytes(),
    None,
  )?;
  Ok(installation)
}
