use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

// Write beside the destination so replacement is a single filesystem operation.
fn replace_json(path: &Path, bytes: &[u8]) -> io::Result<()> {
  static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
  // Keep user-managed links intact, as a normal write to this path would.
  let target = path.is_symlink().then(|| path.canonicalize()).transpose()?;
  let path = target.as_deref().unwrap_or(path);
  let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
  fs::create_dir_all(parent)?;
  let mut options = fs::OpenOptions::new();
  options.write(true).create_new(true);
  #[cfg(unix)]
  {
    use std::os::unix::fs::OpenOptionsExt;
    options.mode(0o600);
  }
  let (temporary, mut file) = loop {
    let index = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".saumcl-{}-{index}.tmp", std::process::id()));
    match options.open(&temporary) {
      Ok(file) => break (temporary, file),
      Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
      Err(error) => return Err(error),
    }
  };
  let result = file.write_all(bytes).and_then(|_| file.sync_all());
  drop(file);
  let result = result.and_then(|_| fs::rename(&temporary, path));
  if result.is_err() {
    let _ = fs::remove_file(temporary);
  }
  result
}

pub trait Storage {
  fn file_path() -> std::path::PathBuf;

  fn load() -> Result<Self, std::io::Error>
  where
    Self: Sized + DeserializeOwned,
  {
    let json_string = fs::read_to_string(Self::file_path())?;
    let value = serde_json::from_str(&json_string)?;
    Ok(value)
  }

  fn save(&self) -> Result<(), std::io::Error>
  where
    Self: Serialize,
  {
    replace_json(&Self::file_path(), &serde_json::to_vec_pretty(self)?)
  }
}

pub async fn load_json_async<T>(file_path: &Path) -> Result<T, std::io::Error>
where
  T: Sized + DeserializeOwned + Send,
{
  let json_string = tokio::fs::read_to_string(file_path).await?;
  let value = serde_json::from_str(&json_string)?;
  Ok(value)
}

pub async fn save_json_async<T>(value: &T, file_path: &Path) -> Result<(), std::io::Error>
where
  T: Serialize + Send,
{
  if let Some(parent) = file_path.parent() {
    fs::create_dir_all(parent)?;
  }
  let json_string = serde_json::to_string_pretty(value)?;
  tokio::fs::write(file_path, json_string).await?;
  Ok(())
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde::{Deserialize, Serialize};
  use std::path::PathBuf;

  #[derive(Debug, Deserialize, PartialEq, Serialize)]
  struct JsonValue {
    name: String,
  }

  #[tokio::test]
  async fn async_json_round_trips_through_nested_parent_directory() {
    let file_path = std::env::temp_dir().join(format!(
      "sjmcl-types-storage-test-{}-async/nested/value.json",
      std::process::id()
    ));
    let _ = std::fs::remove_file(&file_path);

    let value = JsonValue {
      name: "launcher".to_string(),
    };

    save_json_async(&value, &file_path).await.unwrap();
    let loaded: JsonValue = load_json_async(&file_path).await.unwrap();

    assert_eq!(loaded, value);

    let _ = std::fs::remove_file(&file_path);
    if let Some(parent) = file_path.parent().and_then(|path| path.parent()) {
      let _ = std::fs::remove_dir_all(parent);
    }
  }

  #[derive(Debug, Deserialize, PartialEq, Serialize)]
  struct StoredValue {
    count: u32,
  }

  impl Storage for StoredValue {
    fn file_path() -> PathBuf {
      std::env::temp_dir().join(format!(
        "sjmcl-types-storage-test-{}-trait/stored.json",
        std::process::id()
      ))
    }
  }

  #[test]
  fn storage_trait_saves_and_loads_json() {
    let file_path = StoredValue::file_path();
    let _ = std::fs::remove_file(&file_path);

    let value = StoredValue { count: 7 };
    value.save().unwrap();

    assert_eq!(StoredValue::load().unwrap(), value);
    let old = std::fs::File::open(&file_path).unwrap();
    StoredValue { count: 8 }.save().unwrap();
    assert_eq!(
      serde_json::from_reader::<_, StoredValue>(old).unwrap(),
      value
    );
    assert_eq!(StoredValue::load().unwrap().count, 8);

    let _ = std::fs::remove_file(&file_path);
    if let Some(parent) = file_path.parent() {
      let _ = std::fs::remove_dir_all(parent);
    }
  }

  #[test]
  fn failed_replacement_preserves_destination_and_removes_staging_file() {
    let parent = std::env::temp_dir().join(format!(
      "sjmcl-types-storage-test-{}-failed",
      std::process::id()
    ));
    let destination = parent.join("occupied");
    fs::create_dir_all(&destination).unwrap();
    fs::write(destination.join("original"), b"unchanged").unwrap();
    assert!(replace_json(&destination, b"{}").is_err());
    assert_eq!(
      fs::read(destination.join("original")).unwrap(),
      b"unchanged"
    );
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 1);
    fs::remove_dir_all(parent).unwrap();
  }
}
