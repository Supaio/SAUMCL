use serde::Deserialize;
use sjmcl_types::error::SJMCLResult;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use sysinfo::{Pid, ProcessesToUpdate, System};
use tauri::{AppHandle, Manager};
use walkdir::WalkDir;

use crate::instance::helpers::misc::get_instance_game_config;
use crate::instance::models::misc::{Instance, InstanceError};
use crate::launch::models::LaunchingState;
use crate::utils::fs::generate_unique_filename;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackUpgradeOptions {
  pub instance_id: String,
  pub copy_saves: bool,
}

fn saves_directory(instance: &Instance, isolated: bool) -> Option<PathBuf> {
  let root = if isolated {
    instance.version_path.as_path()
  } else {
    instance.version_path.parent()?.parent()?
  };
  Some(root.join("saves"))
}

fn is_link(metadata: &fs::Metadata) -> bool {
  #[cfg(windows)]
  {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
  }
  #[cfg(not(windows))]
  {
    metadata.is_symlink()
  }
}

pub fn copy_saves_for_upgrade(
  app: &AppHandle,
  instance: &Instance,
  destination: &Path,
  reserved_worlds: &HashSet<String>,
) -> SJMCLResult<()> {
  let config = get_instance_game_config(app, instance);
  let source =
    saves_directory(instance, config.version_isolation).ok_or(InstanceError::InvalidSourcePath)?;
  match fs::symlink_metadata(&source) {
    Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => {}
    Ok(_) => return Err(InstanceError::FileCopyFailed.into()),
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
    Err(error) => return Err(error.into()),
  }
  let source = source.canonicalize()?;

  // Keep launches through this process from opening these saves during the copy.
  let launches = app.state::<Mutex<Vec<LaunchingState>>>();
  let queue = launches.lock()?;
  let pids: Vec<Pid> = queue
    .iter()
    .filter(|launch| {
      launch.pid != 0
        && saves_directory(
          &launch.selected_instance,
          launch.game_config.version_isolation,
        )
        .and_then(|path| path.canonicalize().ok())
        .as_deref()
          == Some(source.as_path())
    })
    .map(|launch| Pid::from_u32(launch.pid))
    .collect();
  if !pids.is_empty() {
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::Some(&pids), true);
    if pids.iter().any(|pid| system.process(*pid).is_some()) {
      return Err(InstanceError::ModpackUpgradeSourceBusy.into());
    }
  }
  let result = copy_worlds(&source, destination, reserved_worlds);
  drop(queue);
  result
}

fn copy_worlds(
  source: &Path,
  destination: &Path,
  reserved_worlds: &HashSet<String>,
) -> SJMCLResult<()> {
  match fs::symlink_metadata(destination) {
    Ok(metadata) if metadata.is_dir() && !is_link(&metadata) => {}
    Ok(_) => return Err(InstanceError::FileCopyFailed.into()),
    Err(error) if error.kind() == ErrorKind::NotFound => fs::create_dir(destination)?,
    Err(error) => return Err(error.into()),
  }
  for world in fs::read_dir(source)? {
    let world = world?;
    let world_path = world.path();
    let metadata = fs::symlink_metadata(&world_path)?;
    if is_link(&metadata) {
      return Err(InstanceError::FileCopyFailed.into());
    }
    if !metadata.is_dir() {
      continue;
    }

    let session_path = world_path.join("session.lock");
    let _session = match fs::symlink_metadata(&session_path) {
      Ok(metadata) if metadata.is_file() && !is_link(&metadata) => {
        let lock = fs::OpenOptions::new()
          .read(true)
          .write(true)
          .open(&session_path)?;
        lock
          .try_lock()
          .map_err(|_| InstanceError::ModpackUpgradeSourceBusy)?;
        Some(lock)
      }
      Ok(_) => return Err(InstanceError::FileCopyFailed.into()),
      Err(error) if error.kind() == ErrorKind::NotFound => None,
      Err(error) => return Err(error.into()),
    };
    let name = world.file_name();
    let mut target = generate_unique_filename(destination, &name);
    let mut suffix = 2;
    while target
      .file_name()
      .is_some_and(|name| reserved_worlds.contains(&name.to_string_lossy().to_lowercase()))
    {
      let candidate = format!("{} copy {suffix}", name.to_string_lossy());
      target = generate_unique_filename(destination, OsStr::new(&candidate));
      suffix += 1;
    }
    fs::create_dir(&target)?;
    for entry in WalkDir::new(&world_path).min_depth(1) {
      let entry = entry.map_err(|_| InstanceError::FileCopyFailed)?;
      if entry.path() == session_path {
        continue;
      }
      let metadata = fs::symlink_metadata(entry.path())?;
      if is_link(&metadata) {
        return Err(InstanceError::FileCopyFailed.into());
      }
      let relative = entry
        .path()
        .strip_prefix(&world_path)
        .map_err(|_| InstanceError::InvalidSourcePath)?;
      let to = target.join(relative);
      if metadata.is_dir() {
        fs::create_dir(to)?;
      } else if metadata.is_file() {
        fs::copy(entry.path(), to)?;
      } else {
        return Err(InstanceError::FileCopyFailed.into());
      }
    }
  }
  Ok(())
}

#[cfg(test)]
mod tests {
  use std::collections::HashSet;
  use std::fs;

  use crate::instance::helpers::modpack::upgrade::copy_worlds;
  use crate::utils::fs::RemoveDirGuard;

  #[test]
  fn copies_saves_without_overwriting_a_pack_world_or_copying_session_locks() {
    let root = std::env::temp_dir().join(format!("saumcl-saves-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let _guard = RemoveDirGuard::new(root.clone());
    let original = root.join("old/saves");
    let destination = root.join("new/saves");
    fs::create_dir_all(original.join("World/region")).unwrap();
    fs::create_dir_all(destination.join("World")).unwrap();
    fs::write(original.join("World/level.dat"), "player").unwrap();
    fs::write(original.join("World/region/region.mca"), "chunk").unwrap();
    fs::write(original.join("World/session.lock"), "session").unwrap();
    fs::write(destination.join("World/level.dat"), "template").unwrap();

    let reserved = HashSet::from(["world copy".into()]);
    copy_worlds(&original, &destination, &reserved).unwrap();

    assert_eq!(
      fs::read(original.join("World/level.dat")).unwrap(),
      b"player"
    );
    assert_eq!(
      fs::read(destination.join("World/level.dat")).unwrap(),
      b"template"
    );
    assert_eq!(
      fs::read(destination.join("World copy 2/level.dat")).unwrap(),
      b"player"
    );
    assert_eq!(
      fs::read(destination.join("World copy 2/region/region.mca")).unwrap(),
      b"chunk"
    );
    assert!(!destination.join("World copy 2/session.lock").exists());
  }

  #[test]
  fn refuses_to_copy_a_world_while_its_session_is_locked() {
    let root = std::env::temp_dir().join(format!("saumcl-locked-save-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let _guard = RemoveDirGuard::new(root.clone());
    let original = root.join("old/saves");
    let destination = root.join("new/saves");
    fs::create_dir_all(original.join("World")).unwrap();
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(original.join("World/level.dat"), "player").unwrap();
    let lock_file = fs::File::create(original.join("World/session.lock")).unwrap();
    lock_file.try_lock().unwrap();

    assert!(copy_worlds(&original, &destination, &HashSet::new()).is_err());
    assert!(!destination.join("World").exists());
    assert_eq!(
      fs::read(original.join("World/level.dat")).unwrap(),
      b"player"
    );
  }
}
