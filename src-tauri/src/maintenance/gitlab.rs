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

fn valid_revision(revision: &str) -> bool {
  matches!(revision.len(), 40 | 64) && revision.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) async fn read_file(client: &Client, url: &str) -> Result<PublishedDraft, PublishError> {
  read_file_at(client, url, "main").await
}

async fn read_file_at(
  client: &Client,
  url: &str,
  revision: &str,
) -> Result<PublishedDraft, PublishError> {
  let response = send(
    client
      .get(url)
      .header("Cache-Control", "no-cache")
      .query(&[("ref", revision)]),
  )
  .await?;
  let file: RemoteFile = response
    .json()
    .await
    .map_err(|_| PublishError::Unavailable)?;
  if !valid_revision(&file.last_commit_id)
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

pub(super) async fn read_previous_file(
  client: &Client,
  commits_url: &str,
  file_url: &str,
) -> Result<Option<PublishedDraft>, PublishError> {
  #[derive(Deserialize)]
  struct Commit {
    id: String,
  }

  let commits: Vec<Commit> = send(
    client
      .get(commits_url)
      .header("Cache-Control", "no-cache")
      .query(&[
        ("ref_name", "main"),
        ("path", "public/campus-server.json"),
        ("per_page", "2"),
      ]),
  )
  .await?
  .json()
  .await
  .map_err(|_| PublishError::Unavailable)?;
  let Some(previous) = commits.get(1) else {
    return Ok(None);
  };
  if !valid_revision(&previous.id) {
    return Err(PublishError::Unavailable);
  }
  read_file_at(client, file_url, &previous.id).await.map(Some)
}
