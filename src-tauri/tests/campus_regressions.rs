#[path = "../src/maintenance/auth.rs"]
pub mod maintenance_auth;
#[path = "../src/maintenance/storage.rs"]
pub mod maintenance_storage;
mod maintenance {
  pub use crate::maintenance_auth as auth;
  pub use crate::maintenance_storage as storage;
}
#[path = "../src/instance/helpers/campus_plan.rs"]
pub mod campus_plan;
mod instance {
  pub mod helpers {
    pub use crate::campus_plan;
  }
}
#[path = "../src/maintenance/hosting.rs"]
mod hosting;

use campus_plan::*;
use hosting::{HostingReport, InstallationReport, PreviewStep};
use maintenance::storage::{CampusClient, CampusDraft, CampusLoader, CampusMod, CampusRoundState};
use sha1::{Digest, Sha1};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

fn simulate(
  cache: &Path,
  account: uuid::Uuid,
  draft: CampusDraft,
  step: PreviewStep,
  free: u64,
) -> Result<HostingReport, String> {
  hosting::simulate(cache, account, draft, step, free, |_, _, _| {
    Ok(InstallationReport::default())
  })
}

struct TestDirectory(PathBuf);
impl TestDirectory {
  fn new() -> Self {
    let root = std::env::temp_dir().join(format!("saumcl-campus-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    Self(root)
  }
  fn archive(&self, entries: &[(&str, &str)]) -> PathBuf {
    let path = self.0.join(format!("{}.zip", uuid::Uuid::new_v4()));
    let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
    for (name, content) in entries {
      zip.start_file(*name, SimpleFileOptions::default()).unwrap();
      zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    path
  }
}
impl Drop for TestDirectory {
  fn drop(&mut self) {
    let root = self.0.canonicalize().unwrap();
    assert_eq!(
      root.parent(),
      Some(std::env::temp_dir().canonicalize().unwrap().as_path())
    );
    assert!(
      root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("saumcl-campus-test-")
    );
    fs::remove_dir_all(root).unwrap();
  }
}

fn profile() -> CampusDraft {
  CampusDraft {
    current_round: Some(20),
    minecraft_version: "1.21.8".into(),
    modpack_version: "20.1".into(),
    modpack_url: "https://example.invalid/client.mrpack".into(),
    ..Default::default()
  }
}

fn staged_files(dir: &TestDirectory) -> CampusDraft {
  let pack = dir.archive(&[
    ("modrinth.index.json", r#"{"formatVersion":1,"game":"minecraft","name":"Sample","versionId":"1.0","files":[],"dependencies":{"minecraft":"1.21.8","fabric-loader":"0.16.10"}}"#),
    ("overrides/mods/Core.jar", "base"),
  ]);
  let jar = dir.archive(&[(
    "fabric.mod.json",
    r#"{"schemaVersion":1,"id":"fixture","name":"Fixture","version":"1.0"}"#,
  )]);
  let hash = hash_archive(&pack).unwrap();
  let sha1 = hex::encode(Sha1::digest(fs::read(&jar).unwrap()));
  let list = archive_mods(&pack).unwrap();
  fs::rename(pack, dir.0.join(format!("{hash}.zip"))).unwrap();
  fs::rename(jar, dir.0.join(format!("{sha1}.jar"))).unwrap();
  CampusDraft {
    modpack_sha256: hash,
    modpack_url: String::new(),
    modpack_version: "1.0".into(),
    loader: CampusLoader::Fabric,
    loader_version: "0.16.10".into(),
    client: Some(CampusClient {
      source: "local".into(),
      name: "Sample".into(),
      preload: true,
      included_mods: list,
      extra_mods: vec![CampusMod {
        sha1,
        url: String::new(),
        ..addition()
      }],
      ..Default::default()
    }),
    ..profile()
  }
}

#[test]
fn local_host_rehearsal_uses_separate_player_files_and_never_publishes() {
  let dir = TestDirectory::new();
  let profile = staged_files(&dir);
  let account = uuid::Uuid::new_v4();
  let run = |step| simulate(&dir.0, account, profile.clone(), step, u64::MAX);
  let check = run(PreviewStep::Check).unwrap();
  assert!(check.files.len() == 2 && check.bytes > 0 && check.external_files == 0);
  assert!(check.files.iter().all(|file| !file.reused));
  assert_eq!(run(PreviewStep::Download).err().unwrap(), "HOST_NOT_STAGED");
  let uploaded = run(PreviewStep::Upload).unwrap();
  let root = dir
    .0
    .join("hosting-preview")
    .join(account.simple().to_string());
  let config_path = root.join(format!("{}.json", uploaded.config_id));
  let json = fs::read_to_string(&config_path).unwrap();
  assert!(!json.contains(dir.0.to_str().unwrap()));
  let config: serde_json::Value = serde_json::from_str(&json).unwrap();
  assert_eq!(config["published"], false);
  assert_eq!(config["profile"]["client"]["includedMods"][0], "Core.jar");
  assert!(serde_json::from_str::<CampusDraft>(&json).is_err());
  assert!(
    run(PreviewStep::Upload)
      .unwrap()
      .files
      .iter()
      .all(|file| file.reused)
  );
  assert!(
    simulate(
      &dir.0,
      uuid::Uuid::new_v4(),
      profile.clone(),
      PreviewStep::Download,
      u64::MAX
    )
    .is_err()
  );
  fs::remove_file(dir.0.join(format!("{}.zip", profile.modpack_sha256))).unwrap();
  fs::remove_file(dir.0.join(format!("{}.jar", profile.extra_mods()[0].sha1))).unwrap();
  assert_eq!(
    run(PreviewStep::Download).unwrap().config_id,
    uploaded.config_id
  );
  let receipt = root.join("player/last-verified.json");
  let previous = fs::read(&receipt).unwrap();
  fs::write(config_path, "{}").unwrap();
  assert_eq!(run(PreviewStep::Download).err().unwrap(), "HOST_NOT_STAGED");
  assert_eq!(fs::read(receipt).unwrap(), previous);
}

#[test]
fn interrupted_mock_upload_retains_verified_objects_but_no_configuration() {
  let dir = TestDirectory::new();
  let draft = staged_files(&dir);
  let account = uuid::Uuid::new_v4();
  let run = |step| simulate(&dir.0, account, draft.clone(), step, u64::MAX);
  let report = run(PreviewStep::Check).unwrap();
  let root = dir
    .0
    .join("hosting-preview")
    .join(account.simple().to_string());
  let objects = root.join("objects");
  // Force the second atomic rename to fail without changing permissions.
  let blocked = objects.join(format!("{}.jar", draft.extra_mods()[0].sha1));
  fs::create_dir(&blocked).unwrap();
  assert_eq!(run(PreviewStep::Upload).err().unwrap(), "PACK_WRITE_FAILED");
  assert_eq!(fs::read_dir(&objects).unwrap().count(), 2);
  assert!(!root.join(format!("{}.json", report.config_id)).exists());
  assert_eq!(run(PreviewStep::Download).err().unwrap(), "HOST_NOT_STAGED");
  fs::remove_dir(blocked).unwrap();
  let retry = run(PreviewStep::Upload).unwrap();
  assert!(retry.files[0].reused && !retry.files[1].reused);
  assert_eq!(
    run(PreviewStep::Download).unwrap().config_id,
    report.config_id
  );
}

#[test]
fn mock_download_rolls_back_a_corrupt_second_file_and_retries_only_that_file() {
  let dir = TestDirectory::new();
  let draft = staged_files(&dir);
  let account = uuid::Uuid::new_v4();
  let run = |d: &CampusDraft, step| simulate(&dir.0, account, d.clone(), step, u64::MAX);
  run(&draft, PreviewStep::Upload).unwrap();
  run(&draft, PreviewStep::Download).unwrap();
  let root = dir
    .0
    .join("hosting-preview")
    .join(account.simple().to_string());
  let player = root.join("player");
  let previous = fs::read(player.join("last-verified.json")).unwrap();
  let mut update = draft.clone();
  update.modpack_version = "1.1".into();
  assert!(run(&update, PreviewStep::Download).is_err());
  run(&update, PreviewStep::Upload).unwrap();
  let object = root
    .join("objects")
    .join(format!("{}.jar", draft.extra_mods()[0].sha1));
  fs::write(object, "broken").unwrap();
  assert_eq!(
    run(&update, PreviewStep::Download).err().unwrap(),
    "PACK_HASH_MISMATCH"
  );
  assert_eq!(
    fs::read(player.join("last-verified.json")).unwrap(),
    previous
  );
  assert_eq!(fs::read_dir(&player).unwrap().count(), 1);
  let retry = run(&update, PreviewStep::Upload).unwrap();
  assert!(retry.files[0].reused && !retry.files[1].reused);
  run(&update, PreviewStep::Download).unwrap();
  assert_ne!(
    fs::read(player.join("last-verified.json")).unwrap(),
    previous
  );
  assert_eq!(fs::read_dir(player).unwrap().count(), 1);
}

#[test]
fn mock_host_checks_space_type_hash_and_size_before_upload() {
  let dir = TestDirectory::new();
  let mut draft = staged_files(&dir);
  let account = uuid::Uuid::new_v4();
  assert!(hosting::available_space(&dir.0).unwrap() > 0);
  let run =
    |d: &CampusDraft, bytes| simulate(&dir.0, account, d.clone(), PreviewStep::Upload, bytes);
  assert_eq!(run(&draft, 1).err().unwrap(), "HOST_DISK_FULL");
  let jar = dir.0.join(format!("{}.jar", draft.extra_mods()[0].sha1));
  fs::write(&jar, "wrong").unwrap();
  assert_eq!(run(&draft, u64::MAX).err().unwrap(), "PACK_HASH_MISMATCH");
  let unknown = dir.archive(&[("unknown.txt", "not a mod")]);
  let sha = hex::encode(Sha1::digest(fs::read(&unknown).unwrap()));
  let invalid = dir.0.join(format!("{sha}.jar"));
  fs::rename(&unknown, &invalid).unwrap();
  draft.client.as_mut().unwrap().extra_mods[0].sha1 = sha;
  assert_eq!(run(&draft, u64::MAX).err().unwrap(), "INVALID_MOD");
  fs::remove_file(invalid).unwrap();
  assert_eq!(run(&draft, u64::MAX).err().unwrap(), "LOCAL_FILE_MISSING");
  let root = dir
    .0
    .join("hosting-preview")
    .join(account.simple().to_string());
  assert_eq!(fs::read_dir(root.join("objects")).unwrap().count(), 0);
  assert_eq!(fs::read_dir(root).unwrap().count(), 1);
}

#[test]
fn mock_host_skips_remote_files_and_preserves_preload_policy() {
  let dir = TestDirectory::new();
  let mut draft = staged_files(&dir);
  draft.client.as_mut().unwrap().source = "direct".into();
  draft.client.as_mut().unwrap().preload = false;
  draft.modpack_url = "https://example.invalid/never-contact.zip".into();
  draft.modpack_sha256.clear();
  let account = uuid::Uuid::new_v4();
  assert!(!can_prepare_client(&draft, true));
  let report = simulate(
    &dir.0,
    account,
    draft.clone(),
    PreviewStep::Upload,
    u64::MAX,
  )
  .unwrap();
  assert_eq!(report.external_files, 1);
  assert_eq!(report.files.len(), 1);
  assert!(!report.files[0].pack);
  simulate(&dir.0, account, draft, PreviewStep::Download, u64::MAX).unwrap();
}

fn addition() -> CampusMod {
  CampusMod {
    name: "Extra".into(),
    file_name: "Extra.jar".into(),
    sha1: "b".repeat(40),
    url: "https://cdn.modrinth.com/data/sample/versions/v1/Extra.jar".into(),
  }
}

fn configured() -> CampusDraft {
  CampusDraft {
    client: Some(CampusClient {
      name: "Sample".into(),
      source: "curseforge".into(),
      project_id: Some(12),
      file_id: Some(34),
      included_mods: vec!["Core.jar".into()],
      extra_mods: vec![addition()],
      preload: true,
    }),
    modpack_sha256: "c".repeat(64),
    ..profile()
  }
}

#[test]
fn curseforge_additions_use_direct_public_jar_urls_and_keep_modrinth_compatible() {
  let mut draft = configured();
  for host in ["edge", "mediafilez", "media"] {
    let extra = CampusMod {
      name: "Sample".into(),
      file_name: "sample 2.jar".into(),
      sha1: "a".repeat(40),
      url: format!("https://{host}.forgecdn.net/files/123/4/sample%202.jar"),
    };
    draft.client.as_mut().unwrap().extra_mods = vec![addition(), extra];
    assert!(draft.validate().is_ok());
    assert!(!draft.contains_local_files());
  }
  for url in [
    "https://edge.forgecdn.net/files/123/4/different.jar",
    "https://edge.forgecdn.net/files/123/4/sample%202.jar#fragment",
    "https://edge.forgecdn.net/files/123/4/sample%202.jar?private=1",
    "https://edge.forgecdn.net.invalid/files/123/4/sample%202.jar",
    "https://edge.forgecdn.net/files/123/4000/sample%202.jar",
    "https://edge.forgecdn.net/files/123/4/sub/sample%202.jar",
    "http://edge.forgecdn.net/files/123/4/sample%202.jar",
  ] {
    draft.client.as_mut().unwrap().extra_mods[1].url = url.into();
    assert!(draft.validate().is_err());
  }
}

#[test]
fn local_staging_supports_preload_but_never_becomes_a_public_download() {
  let mut draft = configured();
  assert!(draft.validate().is_ok());
  assert!(!draft.contains_local_files());
  draft.client.as_mut().unwrap().extra_mods[0].url.clear();
  assert!(draft.validate().is_ok());
  assert!(draft.contains_local_files());
  draft.modpack_url.clear();
  assert!(draft.validate().is_err());
  draft.client = Some(CampusClient {
    source: "local".into(),
    preload: true,
    ..Default::default()
  });
  assert!(draft.validate().is_ok());
  assert!(draft.contains_local_files());
  assert!(can_prepare_client(&draft, true));
  assert!(!can_prepare_client(&draft, false));
  draft.client.as_mut().unwrap().preload = false;
  assert!(!can_prepare_client(&draft, true));
  draft.modpack_sha256.clear();
  assert!(draft.validate().is_err());
}

#[test]
fn extra_mod_changes_create_a_new_client_but_reuse_the_pack() {
  let mut draft = configured();
  let archive = archive_key(&draft);
  let first = client_key(&draft);
  let another = CampusMod {
    name: "Second".into(),
    file_name: "Second.jar".into(),
    sha1: "d".repeat(40),
    ..addition()
  };
  draft.client.as_mut().unwrap().extra_mods.push(another);
  let combined = client_key(&draft);
  assert_ne!(combined, first);
  let client = draft.client.as_mut().unwrap();
  client.extra_mods.reverse();
  client.extra_mods[0].name = "Renamed".into();
  client.preload = false;
  client.included_mods.push("Label.jar".into());
  assert_eq!(client_key(&draft), combined);
  draft.client.as_mut().unwrap().extra_mods[0].sha1 = "e".repeat(40);
  assert_ne!(client_key(&draft), combined);
  assert_eq!(archive_key(&draft), archive);
  draft.client.as_mut().unwrap().extra_mods.clear();
  assert_eq!(client_key(&draft), archive);
}

#[test]
fn extra_mod_validation_rejects_collisions_untrusted_paths_and_incomplete_pins() {
  for file_name in [
    "core.JAR",
    "../other.jar",
    "folder\\other.jar",
    ".hidden.jar",
    "other.txt",
  ] {
    let mut draft = configured();
    draft.client.as_mut().unwrap().extra_mods[0].file_name = file_name.into();
    assert!(draft.validate().is_err());
  }
  for url in [
    "http://cdn.modrinth.com/data/sample.jar",
    "https://example.invalid/data/mod.jar",
    "file:///mods/old.jar",
  ] {
    let mut draft = configured();
    draft.client.as_mut().unwrap().extra_mods[0].url = url.into();
    assert!(draft.validate().is_err());
  }
  let mut draft = configured();
  draft.client.as_mut().unwrap().file_id = None;
  assert!(draft.validate().is_err());
  let mut draft = configured();
  draft.client.as_mut().unwrap().extra_mods.push(CampusMod {
    file_name: "other.jar".into(),
    ..addition()
  });
  assert!(draft.validate().is_err());
  let mut draft = configured();
  draft.client.as_mut().unwrap().extra_mods[0].sha1 = "not-a-hash".into();
  assert!(draft.validate().is_err());
}

#[test]
fn bundled_list_handles_client_overrides_indexes_and_custom_pack_roots() {
  let dir = TestDirectory::new();
  let mr = dir.archive(&[
    ("modrinth.index.json", r#"{"files":[{"path":"mods/Base.jar","downloads":[]},{"path":"mods/Server.jar","env":{"client":"unsupported"},"downloads":[]},{"path":"resourcepacks/not-a-mod.jar","downloads":[]}]}"#),
    ("overrides/mods/Base.jar", "same"),
    ("client-overrides/mods/Client.jar", "client"),
    ("server-overrides/mods/Server.jar", "server"),
    ("overrides/config/example.jar", "not a mod"),
  ]);
  validate_archive(&mr).unwrap();
  assert_eq!(archive_mods(&mr).unwrap(), ["Base.jar", "Client.jar"]);
  let cf = dir.archive(&[
    (
      "manifest.json",
      r#"{"overrides":"pack","files":[{"projectID":12,"fileID":34,"required":true}]}"#,
    ),
    ("pack/mods/Custom.jar", "client"),
    ("pack/mods/Inactive.jar.disabled", "disabled"),
  ]);
  assert_eq!(archive_mods(&cf).unwrap(), ["Custom.jar"]);
  let mmc = dir.archive(&[("Preview/.minecraft/mods/Local.jar", "client")]);
  assert_eq!(archive_mods(&mmc).unwrap(), ["Local.jar"]);
}

#[test]
fn preload_does_not_require_an_address_or_grant_permission_to_join() {
  let mut draft = profile();
  assert!(draft.server_address.is_empty());
  assert!(draft.validate().is_ok());
  assert!(can_prepare_client(&draft, true));
  assert!(!can_prepare_client(&draft, false));
  draft.server_address = "campus.example.invalid".into();
  assert!(can_prepare_client(&draft, true));
  assert!(!can_prepare_client(&draft, false));
  draft.maintenance = false;
  assert!(!can_prepare_client(&draft, true));
  assert!(can_prepare_client(&draft, false));
  draft.server_address.clear();
  assert!(!can_prepare_client(&draft, false));
}

#[test]
fn preload_requires_a_pack_and_never_overrides_an_explicit_round_end() {
  let mut draft = profile();
  draft.modpack_url.clear();
  assert!(!can_prepare_client(&draft, true));
  draft = profile();
  draft.modpack_version = " ".into();
  assert!(!can_prepare_client(&draft, true));
  draft = profile();
  draft.round_state = CampusRoundState::Ended;
  assert!(!can_prepare_client(&draft, true));
  draft.maintenance = false;
  draft.server_address = "campus.example.invalid".into();
  assert!(!can_prepare_client(&draft, false));
}

#[test]
fn identity_changes_for_content_and_round_but_not_connection_or_announcement() {
  let profile = profile();
  let key = client_key(&profile);
  let mut changed = profile.clone();
  changed.server_address = "example.invalid:25566".into();
  changed.announcement = "New address".into();
  changed.maintenance = false;
  changed.next_round = Some(21);
  assert_eq!(client_key(&changed), key);
  for change in 0..5 {
    let mut changed = profile.clone();
    match change {
      0 => changed.current_round = Some(21),
      1 => changed.modpack_version = "20.2".into(),
      2 => changed.modpack_url = "https://example.invalid/new.mrpack".into(),
      3 => changed.minecraft_version = "1.21.9".into(),
      _ => changed.modpack_sha256 = "a".repeat(64),
    }
    assert_ne!(client_key(&changed), key);
  }
  let mut hashed = profile.clone();
  hashed.modpack_sha256 = "a".repeat(64);
  let key = client_key(&hashed);
  hashed.modpack_url = "https://mirror.example.invalid/new-link.mrpack".into();
  hashed.modpack_sha256 = "A".repeat(64);
  assert_eq!(client_key(&hashed), key);
}

#[test]
fn compatible_metadata_requires_the_published_loader_and_pack_version() {
  let mut draft = profile();
  assert!(matches_client(
    &draft,
    "1.21.8",
    "Unknown",
    "",
    Some("20.1")
  ));
  assert!(!matches_client(
    &draft,
    "1.21.9",
    "Unknown",
    "",
    Some("20.1")
  ));
  assert!(!matches_client(&draft, "1.21.8", "Unknown", "", None));
  draft.loader = CampusLoader::Forge;
  draft.loader_version = "47.4.0".into();
  for loader in ["Forge", "LegacyForge", "Cleanroom"] {
    assert!(matches_client(
      &draft,
      "1.21.8",
      loader,
      "47.4.0",
      Some("20.1")
    ));
  }
  assert!(!matches_client(
    &draft,
    "1.21.8",
    "Forge",
    "47.3.0",
    Some("20.1")
  ));
  assert!(!matches_client(
    &draft,
    "1.21.8",
    "Fabric",
    "47.4.0",
    Some("20.1")
  ));
}

#[test]
fn legacy_config_without_checksum_is_accepted_and_invalid_checksum_is_rejected() {
  let mut data = serde_json::to_value(profile()).unwrap();
  data.as_object_mut().unwrap().remove("modpackSha256");
  let draft: CampusDraft = serde_json::from_value(data).unwrap();
  assert!(draft.modpack_sha256.is_empty());
  assert!(draft.validate().is_ok());
  for hash in ["123".into(), "g".repeat(64), "a".repeat(65)] {
    let mut invalid = draft.clone();
    invalid.modpack_sha256 = hash;
    assert!(invalid.validate().is_err());
  }
}

#[test]
fn validates_archives_and_rejects_escaping_zip_and_manifest_paths() {
  let root = TestDirectory::new();
  let valid = root.archive(&[("overrides/config/example.txt", "example")]);
  assert!(validate_archive(&valid).is_ok());
  assert_eq!(hash_archive(&valid).unwrap().len(), 64);
  for name in [
    "../outside",
    "/outside",
    "C:/outside",
    "overrides/../../outside",
    "overrides\\..\\outside",
  ] {
    let path = root.archive(&[(name, "unsafe")]);
    assert_eq!(validate_archive(&path).unwrap_err(), "PACK_UNSAFE_PATH");
  }
  for name in ["../outside", "C:\\outside", "\\\\host\\share", "/outside"] {
    let manifest = serde_json::json!({"files": [{"path": name, "downloads": ["https://example.invalid/mod.jar"]}]}).to_string();
    let path = root.archive(&[("modrinth.index.json", &manifest)]);
    assert_eq!(validate_archive(&path).unwrap_err(), "PACK_UNSAFE_PATH");
  }
  let path = root.archive(&[(
    "modrinth.index.json",
    r#"{"files":[{"path":"mods/mod.jar","downloads":["file:///etc/passwd"]}]}"#,
  )]);
  assert_eq!(
    validate_archive(&path).unwrap_err(),
    "PACK_FORMAT_UNSUPPORTED"
  );
}

#[test]
fn incomplete_or_invalid_receipts_never_mark_a_client_ready() {
  let root = TestDirectory::new();
  let receipt = CampusReceipt {
    schema_version: 1,
    client_key: "key".into(),
    installed_at: 1,
    archive_sha256: "a".repeat(64),
  };
  fs::write(
    root.0.join(READY_FILE),
    serde_json::to_vec(&receipt).unwrap(),
  )
  .unwrap();
  assert_eq!(read_receipt(&root.0).unwrap().client_key, "key");
  fs::write(root.0.join(PENDING_FILE), "pending").unwrap();
  assert!(read_receipt(&root.0).is_none());
  fs::remove_file(root.0.join(PENDING_FILE)).unwrap();
  fs::write(root.0.join(READY_FILE), "invalid").unwrap();
  assert!(read_receipt(&root.0).is_none());
}

#[test]
fn cleanup_never_deletes_ready_old_or_outside_instances() {
  let root = TestDirectory::new();
  let versions = root.0.join("versions");
  fs::create_dir(&versions).unwrap();
  for (name, ready) in [
    ("SAUMCL-CLMC-new", false),
    ("SAUMCL-CLMC-ready", true),
    ("player-instance", false),
  ] {
    let path = versions.join(name);
    fs::create_dir(&path).unwrap();
    fs::write(path.join(PENDING_FILE), "pending").unwrap();
    if ready {
      fs::write(path.join(READY_FILE), "receipt").unwrap();
    }
    assert_eq!(
      clean_incomplete(&versions, &path),
      name == "SAUMCL-CLMC-new"
    );
    assert_eq!(path.exists(), name != "SAUMCL-CLMC-new");
  }
  let outside = root.0.join("SAUMCL-CLMC-outside");
  fs::create_dir(&outside).unwrap();
  fs::write(outside.join(PENDING_FILE), "pending").unwrap();
  assert!(!clean_incomplete(&versions, &outside));
  assert!(outside.exists());
}

#[test]
fn preference_copy_preserves_old_data_and_pack_settings() {
  let root = TestDirectory::new();
  let old = root.0.join("old");
  let new = root.0.join("new");
  for dir in [&old, &new] {
    fs::create_dir(dir).unwrap();
  }
  fs::create_dir(old.join("saves")).unwrap();
  fs::write(old.join("saves/world"), "keep world").unwrap();
  fs::write(old.join("options.txt"), "old options").unwrap();
  fs::write(old.join("servers.dat"), "old servers").unwrap();
  fs::write(new.join("options.txt"), "pack options").unwrap();
  copy_player_preferences(&old, &new).unwrap();
  assert_eq!(
    fs::read_to_string(new.join("options.txt")).unwrap(),
    "pack options"
  );
  assert_eq!(
    fs::read_to_string(new.join("servers.dat")).unwrap(),
    "old servers"
  );
  assert_eq!(
    fs::read_to_string(old.join("saves/world")).unwrap(),
    "keep world"
  );
  assert!(!new.join("saves").exists());
}
