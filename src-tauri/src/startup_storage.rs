use native_dialog::{DialogBuilder, MessageLevel};
use serde::Serialize;
use serde::de::DeserializeOwned;
use sjmcl_types::storage::Storage;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use uuid::Uuid;

// The webview and its translations are not available during startup. Never show
// a deserialization error verbatim: it may contain values from an account file.
fn storage_error(path: &Path, error: io::Error) -> ! {
  let _ = DialogBuilder::message()
    .set_title("SAUMCL")
    .set_level(MessageLevel::Error)
    .set_text(format!(
      "无法读写以下文件，请检查文件权限和磁盘空间后重试。\n\
       Cannot access this file. Check permissions and available disk space.\n\n{}\n({:?})",
      path.display(),
      error.kind()
    ))
    .alert()
    .show();
  std::process::exit(1)
}

fn load_with_recovery<T: Storage + Default + DeserializeOwned>(
  confirm: impl FnOnce(&Path, &Path) -> bool,
) -> io::Result<Option<T>> {
  match T::load() {
    Ok(value) => Ok(Some(value)),
    Err(error) if error.kind() == ErrorKind::NotFound => Ok(Some(T::default())),
    Err(error)
      if matches!(
        error.kind(),
        ErrorKind::InvalidData | ErrorKind::UnexpectedEof
      ) =>
    {
      let path = T::file_path();
      let backup = path.with_added_extension(format!("{}.bak", Uuid::new_v4()));
      if !confirm(&path, &backup) {
        return Ok(None);
      }
      fs::rename(path, backup)?;
      Ok(Some(T::default()))
    }
    Err(error) => Err(error),
  }
}

pub(crate) fn load<T: Storage + Default + DeserializeOwned>() -> T {
  load_with_recovery(|path, backup| {
    DialogBuilder::message()
      .set_title("SAUMCL")
      .set_level(MessageLevel::Warning)
      .set_text(format!(
        "文件损坏或版本不兼容。是否备份原文件并使用默认值启动？取消将保留原文件并退出。\n\
         This file is damaged or incompatible. Back it up and start with defaults? \
         Cancel to exit without changing it.\n\n{}\n\n备份 / Backup\n{}",
        path.display(),
        backup.display()
      ))
      .confirm()
      .show()
      .unwrap_or(false)
  })
  .unwrap_or_else(|error| storage_error(&T::file_path(), error))
  .unwrap_or_else(|| std::process::exit(0))
}

pub(crate) fn save<T: Storage + Serialize>(value: &T) {
  if let Err(error) = value.save() {
    storage_error(&T::file_path(), error);
  }
}

#[cfg(test)]
mod tests {
  use crate::startup_storage::load_with_recovery;
  use crate::utils::fs::RemoveDirGuard;
  use serde::Deserialize;
  use sjmcl_types::storage::Storage;
  use std::fs;
  use std::path::PathBuf;
  use std::sync::LazyLock;

  #[derive(Default, Deserialize)]
  struct Sample {
    count: u32,
  }

  impl Storage for Sample {
    fn file_path() -> PathBuf {
      static PATH: LazyLock<PathBuf> = LazyLock::new(|| {
        std::env::temp_dir()
          .join(format!("saumcl-startup-{}", uuid::Uuid::new_v4()))
          .join("sample.json")
      });
      PATH.clone()
    }
  }

  #[test]
  fn only_recovers_invalid_data_after_consent() {
    let path = Sample::file_path();
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent).unwrap();
    let _guard = RemoveDirGuard::new(parent.to_owned());
    let read = || load_with_recovery::<Sample>(|_, _| panic!("unexpected confirmation"));
    assert_eq!(read().unwrap().unwrap().count, 0);
    fs::write(&path, br#"{"count":7}"#).unwrap();
    assert_eq!(read().unwrap().unwrap().count, 7);

    let damaged = br#"{"count":7"#;
    fs::write(&path, damaged).unwrap();
    assert!(
      load_with_recovery::<Sample>(|_, _| false)
        .unwrap()
        .is_none()
    );
    assert_eq!(fs::read(&path).unwrap(), damaged);
    let mut backup = PathBuf::new();
    let recovered = load_with_recovery::<Sample>(|_, target| {
      backup = target.to_owned();
      true
    });
    assert_eq!(recovered.unwrap().unwrap().count, 0);
    assert_eq!(fs::read(&backup).unwrap(), damaged);
    assert!(!path.exists());

    fs::create_dir(&path).unwrap();
    assert!(read().is_err());
    assert!(path.is_dir());
  }
}
