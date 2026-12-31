// GitLab is read-only in the launcher. Only the publishing Worker can write.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use tauri_plugin_http::reqwest::Client;

use crate::maintenance::publish::{PublishError, PublishedDraft, send};
use crate::maintenance::storage::CampusDraft;

#[derive(Deserialize)]
struct RemoteFile {
  last_commit_id: String,
  encoding: String,
  content: String,
}

pub(super) async fn read_file(client: &Client, url: &str) -> Result<PublishedDraft, PublishError> {
  let response = send(
    client
      .get(url)
      .header("Cache-Control", "no-cache")
      .query(&[("ref", "main")]),
  )
  .await?;
  let file: RemoteFile = response
    .json()
    .await
    .map_err(|_| PublishError::Unavailable)?;
  if !matches!(file.last_commit_id.len(), 40 | 64)
    || !file.last_commit_id.bytes().all(|b| b.is_ascii_hexdigit())
    || file.encoding != "base64"
    || file.content.len() > 96 * 1024
  {
    return Err(PublishError::Unavailable);
  }
  let bytes = STANDARD
    .decode(file.content.split_ascii_whitespace().collect::<String>())
    .map_err(|_| PublishError::Unavailable)?;
  if bytes.len() > 64 * 1024 {
    return Err(PublishError::Unavailable);
  }
  let profile: CampusDraft =
    serde_json::from_slice(&bytes).map_err(|_| PublishError::Unavailable)?;
  profile.validate().map_err(|_| PublishError::Unavailable)?;
  Ok(PublishedDraft {
    revision: file.last_commit_id,
    profile,
  })
}
