use std::collections::HashSet;
use std::fs::{self, File};
use std::path::Path;

use crate::instance::campus::{check_extra_mod_targets, copy_extra_mod};
use crate::instance::helpers::campus_plan::{matches_client, validated_archive_size};
use crate::instance::helpers::modpack::curseforge::{CurseForgeManifest, safe_component};
use crate::instance::helpers::modpack::import::{
  ModpackManifest, ModpackMetaInfo, extract_overrides,
};
use crate::instance::helpers::modpack::modrinth::ModrinthManifest;
use crate::maintenance::hosting::InstallationReport;
use crate::maintenance::storage::CampusDraft;
use crate::resource::models::OtherResourceSource;

pub(super) fn assemble_client(
  profile: &CampusDraft,
  attempt: &Path,
  free: u64,
) -> Result<InstallationReport, String> {
  let additions = profile.extra_mods();
  let mut pending_files = usize::from(!profile.local_pack());
  let incoming_mods = attempt.join("mods");
  let local: Vec<_> = additions
    .iter()
    .filter(|item| item.url.is_empty())
    .collect();
  pending_files += additions.len() - local.len();
  let local_bytes = local.iter().try_fold(0u64, |total, item| {
    fs::metadata(incoming_mods.join(&item.file_name))
      .map(|file| total.saturating_add(file.len()))
      .map_err(|_| "LOCAL_FILE_MISSING")
  })?;
  let archived_pack = attempt.join("client.zip");
  let expanded_bytes = if profile.local_pack() {
    validated_archive_size(&archived_pack)?
  } else {
    0
  };
  if free < expanded_bytes.saturating_add(local_bytes) {
    return Err("HOST_DISK_FULL".into());
  }

  let instance = attempt.join("instance");
  fs::create_dir(&instance).map_err(|_| "PACK_WRITE_FAILED")?;
  if profile.local_pack() {
    let file = File::open(archived_pack).map_err(|_| "PACK_READ_FAILED")?;
    let metadata =
      ModpackMetaInfo::inspect_archive(&file).map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
    let loader = metadata.mod_loader.unwrap_or_default();
    if !matches_client(
      profile,
      &metadata.client_version,
      &loader.loader_type.to_string(),
      &loader.version,
      Some(profile.modpack_version.as_str()),
    ) {
      return Err("PACK_VERSION_MISMATCH".into());
    }
    if metadata.modpack_source == OtherResourceSource::CurseForge {
      let manifest = CurseForgeManifest::from_archive(&file)
        .ok()
        .flatten()
        .ok_or("PACK_FORMAT_UNSUPPORTED")?;
      manifest
        .copy_overrides(&file, &instance)
        .map_err(|_| "HOST_ASSEMBLY_FAILED")?;
      pending_files += manifest.required_files().len();
    } else {
      if metadata.modpack_source == OtherResourceSource::Modrinth {
        let manifest =
          ModrinthManifest::from_archive(&file).map_err(|_| "PACK_FORMAT_UNSUPPORTED")?;
        let mut targets: HashSet<_> = additions
          .iter()
          .map(|item| format!("mods/{}", item.file_name.to_lowercase()))
          .collect();
        for item in manifest.client_files() {
          if !item.path.split('/').all(safe_component) {
            return Err("PACK_UNSAFE_PATH".into());
          }
          if !targets.insert(item.path.to_lowercase()) {
            return Err("EXTRA_MOD_CONFLICT".into());
          }
          pending_files += 1;
        }
      }
      extract_overrides(&file, &instance).map_err(|_| "HOST_ASSEMBLY_FAILED")?;
    }
  }

  let bundled_files =
    walkdir::WalkDir::new(&instance)
      .into_iter()
      .try_fold(0, |count, entry| {
        entry
          .map(|entry| count + usize::from(entry.file_type().is_file()))
          .map_err(|_| "PACK_READ_FAILED")
      })?;
  let mods = instance.join("mods");
  check_extra_mod_targets(&mods, additions)?;
  if !local.is_empty() {
    fs::create_dir_all(&mods).map_err(|_| "PACK_WRITE_FAILED")?;
  }
  for item in &local {
    copy_extra_mod(
      &incoming_mods.join(&item.file_name),
      &mods.join(&item.file_name),
      item.sha1.to_ascii_lowercase(),
    )?;
  }
  Ok(InstallationReport {
    bundled_files,
    added_mods: local.len(),
    pending_files,
  })
}

#[cfg(test)]
mod tests {
  use serde_json::json;
  use sha1::{Digest, Sha1};
  use std::fs::{self, File};
  use std::io::Write;
  use std::path::{Path, PathBuf};
  use uuid::Uuid;
  use zip::ZipWriter;
  use zip::write::SimpleFileOptions;

  use crate::instance::helpers::campus_plan::hash_archive;
  use crate::instance::helpers::modpack::import::ModpackMetaInfo;
  use crate::maintenance::hosting::{PreviewStep, simulate};
  use crate::maintenance::rehearsal::assemble_client;
  use crate::maintenance::storage::{CampusClient, CampusDraft, CampusLoader, CampusMod};
  use crate::utils::fs::RemoveDirGuard;

  fn directory() -> (PathBuf, RemoveDirGuard) {
    let path = std::env::temp_dir().join(format!("saumcl-rehearsal-{}", Uuid::new_v4()));
    fs::create_dir(&path).unwrap();
    let guard = RemoveDirGuard::new(path.clone());
    (path, guard)
  }

  fn archive(path: &Path, entries: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, contents) in entries {
      zip.start_file(*name, SimpleFileOptions::default()).unwrap();
      zip.write_all(contents.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
  }

  fn profile() -> CampusDraft {
    CampusDraft {
      modpack_version: "Round 20".into(),
      minecraft_version: "1.21.8".into(),
      loader: CampusLoader::Fabric,
      loader_version: "0.16.10".into(),
      modpack_sha256: "a".repeat(64),
      client: Some(CampusClient {
        name: "Fixture".into(),
        source: "local".into(),
        ..Default::default()
      }),
      ..Default::default()
    }
  }

  fn local_mod(cache: &Path, file_name: &str) -> CampusMod {
    let jar = cache.join("addition.jar");
    archive(
      &jar,
      &[("fabric.mod.json", r#"{"id":"fixture","version":"1.0"}"#)],
    );
    let hash = hex::encode(Sha1::digest(fs::read(&jar).unwrap()));
    fs::rename(jar, cache.join(format!("{hash}.jar"))).unwrap();
    CampusMod {
      name: "Local fixture".into(),
      file_name: file_name.into(),
      sha1: hash,
      url: String::new(),
    }
  }

  fn modrinth_manifest() -> String {
    let entry = |name: &str, client: &str| {
      json!({
        "path": format!("mods/{name}"),
        "fileSize": 16,
        "hashes": {"sha1":"a".repeat(40), "sha512":"b".repeat(128)},
        "downloads": ["https://example.invalid/never-fetched.jar"],
        "env": {"client":client, "server":"required"}
      })
    };
    json!({
      "formatVersion": 1, "game": "minecraft", "name": "Fixture", "versionId": "1.0",
      "dependencies": {"minecraft": "1.21.8", "fabric-loader": "0.16.10"},
      "files": [entry("Online.jar", "required"), entry("Server.jar", "unsupported")]
    })
    .to_string()
  }

  #[test]
  fn actual_import_unpacks_the_hosted_pack_and_assembles_local_additions() {
    let (cache, _guard) = directory();
    let uploaded = cache.join("sample.mrpack");
    archive(
      &uploaded,
      &[
        ("modrinth.index.json", &modrinth_manifest()),
        ("client-overrides/config/test.txt", "client"),
        ("overrides/config/test.txt", "common"),
        ("overrides/mods/Core.jar", "bundled"),
        ("server-overrides/config/server.txt", "server"),
      ],
    );
    let meta = ModpackMetaInfo::inspect_archive(&File::open(&uploaded).unwrap()).unwrap();
    assert_eq!(meta.mod_loader.unwrap().version, "0.16.10");
    let mut draft = profile();
    draft.modpack_sha256 = hash_archive(&uploaded).unwrap();
    let stored_pack = cache.join(format!("{}.zip", draft.modpack_sha256));
    fs::rename(uploaded, &stored_pack).unwrap();
    let extra = local_mod(&cache, "Added.jar");
    draft
      .client
      .as_mut()
      .unwrap()
      .extra_mods
      .push(extra.clone());
    let account = Uuid::new_v4();
    let upload = simulate(
      &cache,
      account,
      draft.clone(),
      PreviewStep::Upload,
      u64::MAX,
      assemble_client,
    )
    .unwrap();
    fs::remove_file(stored_pack).unwrap();
    let report = simulate(
      &cache,
      account,
      draft.clone(),
      PreviewStep::Download,
      u64::MAX,
      |profile, attempt, free| {
        let report = assemble_client(profile, attempt, free)?;
        let instance = attempt.join("instance");
        assert_eq!(
          fs::read(instance.join("config/test.txt")).unwrap(),
          b"client"
        );
        assert_eq!(
          fs::read(instance.join("mods/Core.jar")).unwrap(),
          b"bundled"
        );
        assert_eq!(
          hex::encode(Sha1::digest(
            fs::read(instance.join("mods/Added.jar")).unwrap()
          )),
          extra.sha1
        );
        assert!(!instance.join("config/server.txt").exists());
        assert!(!instance.join("mods/Online.jar").exists());
        Ok(report)
      },
    )
    .unwrap();
    let installed = report.installation.unwrap();
    assert_eq!(
      (
        installed.bundled_files,
        installed.added_mods,
        installed.pending_files
      ),
      (2, 1, 1)
    );
    assert_eq!(report.config_id, upload.config_id);

    let player = cache
      .join("hosting-preview")
      .join(account.simple().to_string())
      .join("player");
    let receipt = player.join("last-verified.json");
    let verified_before = fs::read(&receipt).unwrap();
    let restored = hosting_failure_in_new_draft(&cache, &player, account, draft, &extra);
    assert_eq!(restored, "EXTRA_MOD_CONFLICT");
    assert_eq!(fs::read(&receipt).unwrap(), verified_before);
  }

  fn hosting_failure_in_new_draft(
    cache: &Path,
    player: &Path,
    account: Uuid,
    mut draft: CampusDraft,
    extra: &CampusMod,
  ) -> String {
    let hosted = cache
      .join("hosting-preview")
      .join(account.simple().to_string())
      .join("objects");
    let file = format!("{}.zip", draft.modpack_sha256);
    fs::copy(hosted.join(&file), cache.join(&file)).unwrap();
    draft.modpack_version = "Round 20 update".into();
    draft.client.as_mut().unwrap().extra_mods = vec![CampusMod {
      file_name: "core.jar".into(),
      ..extra.clone()
    }];
    simulate(
      cache,
      account,
      draft.clone(),
      PreviewStep::Upload,
      u64::MAX,
      assemble_client,
    )
    .unwrap();
    let error = simulate(
      cache,
      account,
      draft,
      PreviewStep::Download,
      u64::MAX,
      assemble_client,
    )
    .err()
    .unwrap();
    assert_eq!(fs::read_dir(player).unwrap().count(), 1);
    error
  }

  #[test]
  fn curseforge_overrides_and_multimc_files_use_the_existing_importers() {
    let (dir, _guard) = directory();
    let draft = profile();
    let curse = dir.join("curseforge");
    fs::create_dir(&curse).unwrap();
    archive(
      &curse.join("client.zip"),
      &[
        (
          "manifest.json",
          r#"{"minecraft":{"version":"1.21.8","modLoaders":[{"id":"fabric-0.16.10","primary":true}]},"manifestType":"minecraftModpack","manifestVersion":1,"name":"Fixture","files":[{"projectID":100,"fileID":200,"required":true},{"projectID":300,"fileID":400,"required":false}],"overrides":"game"}"#,
        ),
        ("game/config/setting.txt", "curseforge"),
      ],
    );
    let result = assemble_client(&draft, &curse, u64::MAX).unwrap();
    assert_eq!(result.pending_files, 1);
    assert_eq!(
      fs::read(curse.join("instance/config/setting.txt")).unwrap(),
      b"curseforge"
    );

    let multi = dir.join("multimc");
    fs::create_dir(&multi).unwrap();
    archive(
      &multi.join("client.zip"),
      &[
        (
          "Sample/mmc-pack.json",
          r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"1.21.8"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.10"}]}"#,
        ),
        ("Sample/instance.cfg", "name=Fixture\n"),
        ("Sample/.minecraft/config/setting.txt", "multimc"),
      ],
    );
    assert_eq!(
      assemble_client(&draft, &multi, 1).err().unwrap(),
      "HOST_DISK_FULL"
    );
    let mut mismatch = draft.clone();
    mismatch.minecraft_version = "1.20.1".into();
    assert_eq!(
      assemble_client(&mismatch, &multi, u64::MAX).err().unwrap(),
      "PACK_VERSION_MISMATCH"
    );
    let attempt_instance = multi.join("instance");
    assert_eq!(fs::read_dir(&attempt_instance).unwrap().count(), 0);
    fs::remove_dir(attempt_instance).unwrap();
    let result = assemble_client(&draft, &multi, u64::MAX).unwrap();
    assert_eq!(result.bundled_files, 1);
    assert_eq!(result.pending_files, 0);
    assert_eq!(
      fs::read(multi.join("instance/config/setting.txt")).unwrap(),
      b"multimc"
    );
  }
}
