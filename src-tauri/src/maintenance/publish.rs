use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::LazyLock;
use tauri_plugin_http::reqwest::{Client, RequestBuilder, Response, StatusCode};
use url::Url;

use crate::maintenance::storage::CampusDraft;

const CONFIG_PROJECT: u64 = 90838392;
const LEGACY_URL: &str = "https://gitlab.com/Supaio/saumcl/-/raw/main/public/campus-server.json";

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Publisher {
  project_id: u64,
  relay_url: String,
}

// Neither the webview nor a downloaded announcement can change the destination.
pub(super) static PUBLISHER: LazyLock<Publisher> = LazyLock::new(|| {
  serde_json::from_str(include_str!("../../../public/campus-publisher.json")).unwrap_or_default()
});

impl Publisher {
  fn relay(&self) -> Result<Url, PublishError> {
    let url = Url::parse(&self.relay_url).map_err(|_| PublishError::NotConfigured)?;
    if self.project_id != CONFIG_PROJECT
      || url.scheme() != "https"
      || url.host_str().is_none()
      || !url.username().is_empty()
      || url.password().is_some()
      || url.path() != "/publish"
      || url.query().is_some()
      || url.fragment().is_some()
    {
      return Err(PublishError::NotConfigured);
    }
    Ok(url)
  }

  pub fn target(&self) -> Result<String, PublishError> {
    self.relay()?;
    Ok(format!(
      "https://gitlab.com/api/v4/projects/{CONFIG_PROJECT}/repository/files/public%2Fcampus-server.json"
    ))
  }

  pub fn history(&self) -> Result<String, PublishError> {
    self.relay()?;
    Ok(format!(
      "https://gitlab.com/api/v4/projects/{CONFIG_PROJECT}/repository/commits"
    ))
  }

  pub fn community_relay(&self) -> Result<Url, PublishError> {
    let mut url = self.relay()?;
    url.set_path("/publish/community");
    Ok(url)
  }

  fn public_url(&self) -> String {
    match self.target() {
      Ok(file) => format!("{file}/raw?ref=main"),
      Err(_) => LEGACY_URL.into(),
    }
  }

  pub fn status(&self, signer: &PublisherKey) -> PublisherStatus {
    PublisherStatus {
      project_id: self.target().ok().map(|_| self.project_id),
      config_url: self.public_url(),
      publisher_id: signer.id(),
    }
  }
}

pub(crate) fn campus_config_url() -> String {
  PUBLISHER.public_url()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublisherStatus {
  project_id: Option<u64>,
  config_url: String,
  publisher_id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PublishError {
  Unauthorized,
  CheckRequired,
  NotConfigured,
  InvalidDraft,
  Unavailable,
  PermissionDenied,
  ClockSkew,
  Rejected,
  RateLimited,
  RequestFailed,
}

#[derive(Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum PublishStatus {
  Updated,
  Unchanged,
}

#[derive(Serialize)]
pub struct PublishedDraft {
  pub revision: String,
  pub profile: CampusDraft,
}

pub(super) async fn send(request: RequestBuilder) -> Result<Response, PublishError> {
  let response = request
    .send()
    .await
    .map_err(|_| PublishError::RequestFailed)?;
  match response.status() {
    StatusCode::OK => Ok(response),
    StatusCode::TOO_MANY_REQUESTS => Err(PublishError::RateLimited),
    StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(PublishError::PermissionDenied),
    StatusCode::NOT_FOUND => Err(PublishError::Unavailable),
    StatusCode::UNPROCESSABLE_ENTITY => Err(PublishError::InvalidDraft),
    StatusCode::PRECONDITION_FAILED => Err(PublishError::ClockSkew),
    StatusCode::BAD_REQUEST | StatusCode::CONFLICT => Err(PublishError::Rejected),
    _ => Err(PublishError::RequestFailed),
  }
}

pub(super) struct PublisherKey(Ed25519KeyPair);

impl PublisherKey {
  // Use the verified, high-entropy personal grant only on this machine. The
  // owner can reproduce this public fingerprint from their original grant.
  pub fn from_grant(grant: &str) -> Result<Self, PublishError> {
    let mut seed = [0u8; 32];
    let secret =
      Salt::new(HKDF_SHA256, b"SAUMCL CLMC publisher v1").extract(grant.trim().as_bytes());
    secret
      .expand(&[b"Ed25519"], HKDF_SHA256)
      .and_then(|output| output.fill(&mut seed))
      .map_err(|_| PublishError::Unauthorized)?;
    let key = Ed25519KeyPair::from_seed_unchecked(&seed);
    seed.fill(0);
    key.map(Self).map_err(|_| PublishError::Unauthorized)
  }

  pub fn id(&self) -> String {
    hex::encode(Sha256::digest(self.0.public_key().as_ref()))
  }

  pub async fn publish(
    &self,
    client: &Client,
    publisher_id: &str,
    revision: &str,
    draft: &CampusDraft,
  ) -> Result<PublishStatus, PublishError> {
    if self.id() != publisher_id {
      return Err(PublishError::Unauthorized);
    }
    let url = PUBLISHER.relay()?;
    draft.validate().map_err(|_| PublishError::InvalidDraft)?;
    if draft.contains_local_files() {
      return Err(PublishError::InvalidDraft);
    }
    self
      .submit(client, url, "saumcl-campus-publish-v1", revision, draft)
      .await
  }

  pub(super) async fn submit(
    &self,
    client: &Client,
    url: Url,
    scope: &str,
    revision: &str,
    draft: &impl Serialize,
  ) -> Result<PublishStatus, PublishError> {
    let body = serde_json::to_vec(&serde_json::json!({
      "scope": scope,
      "projectId": CONFIG_PROJECT,
      "revision": revision,
      "issuedAt": Utc::now().timestamp(),
      "draft": draft,
    }))
    .map_err(|_| PublishError::InvalidDraft)?;
    let signature = self
      .0
      .try_sign(&body)
      .map_err(|_| PublishError::Unauthorized)?;
    send(
      client
        .post(url)
        .header("Content-Type", "application/json")
        .header(
          "X-SAUMCL-Public-Key",
          STANDARD.encode(self.0.public_key().as_ref()),
        )
        .header("X-SAUMCL-Signature", STANDARD.encode(signature.as_ref()))
        .body(body),
    )
    .await?
    .json()
    .await
    .map_err(|_| PublishError::RequestFailed)
  }
}

#[cfg(test)]
mod tests {
  use crate::maintenance::auth::tests::valid_key;
  use crate::maintenance::gitlab::read_file;
  use crate::maintenance::publish::{
    CONFIG_PROJECT, LEGACY_URL, PublishError, PublishStatus, Publisher, PublisherKey,
  };
  use crate::maintenance::storage::CampusDraft;
  use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
  use axum::http::{HeaderMap, StatusCode};
  use axum::{Json, Router, routing::get};
  use base64::{Engine, engine::general_purpose::STANDARD};
  use serde_json::{Value, json};
  use tauri_plugin_http::reqwest::Client;

  #[test]
  fn publication_is_disabled_until_the_dedicated_project_and_https_relay_are_ready() {
    let mut publisher = Publisher {
      project_id: CONFIG_PROJECT,
      ..Default::default()
    };
    for url in [
      "",
      "http://example.org/publish",
      "https://example.org/other",
      "https://user@example.org/publish",
      "https://example.org/publish?x=y",
    ] {
      publisher.relay_url = url.into();
      assert_eq!(publisher.public_url(), LEGACY_URL);
      assert_eq!(publisher.target(), Err(PublishError::NotConfigured));
    }
    publisher.relay_url = "https://example.org/publish".into();
    assert_eq!(
      publisher.public_url(),
      "https://gitlab.com/api/v4/projects/90838392/repository/files/public%2Fcampus-server.json/raw?ref=main"
    );
    publisher.project_id = 88266251;
    assert!(publisher.target().is_err());
  }

  #[tokio::test]
  async fn reads_are_public_and_only_signed_drafts_reach_the_relay() {
    let grant = valid_key();
    let signer = PublisherKey::from_grant(&grant).unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let draft = CampusDraft::default();
    assert_eq!(
      signer
        .publish(&client, "different-account", "", &draft)
        .await,
      Err(PublishError::Unauthorized)
    );
    let app = Router::new()
      .route(
        "/file",
        get(|headers: HeaderMap| async move {
          assert!(!headers.contains_key("authorization"));
          let content = STANDARD.encode(serde_json::to_vec(&CampusDraft::default()).unwrap());
          Json(json!({"encoding": "base64", "last_commit_id": "a".repeat(40), "content":content}))
        }),
      )
      .route(
        "/publish",
        axum::routing::post(move |headers: HeaderMap, body: String| async move {
          assert!(!headers.contains_key("authorization"));
          assert!(!body.contains(&grant));
          let key = STANDARD.decode(&headers["x-saumcl-public-key"]).unwrap();
          let signature = STANDARD.decode(&headers["x-saumcl-signature"]).unwrap();
          UnparsedPublicKey::new(&ED25519, key)
            .verify(body.as_bytes(), &signature)
            .unwrap();
          let payload: Value = serde_json::from_str(&body).unwrap();
          assert_eq!(payload["projectId"], CONFIG_PROJECT);
          assert_eq!(payload["revision"], "a".repeat(40));
          assert_eq!(payload["draft"]["nextRound"], 20);
          Json("updated")
        }),
      )
      .route(
        "/denied",
        axum::routing::post(|| async { StatusCode::FORBIDDEN }),
      );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let current = read_file(&client, &format!("{base}/file")).await.unwrap();
    for (path, result) in [
      ("publish", Ok(PublishStatus::Updated)),
      ("denied", Err(PublishError::PermissionDenied)),
    ] {
      assert_eq!(
        signer
          .submit(
            &client,
            format!("{base}/{path}").parse().unwrap(),
            "saumcl-campus-publish-v1",
            &current.revision,
            &draft
          )
          .await,
        result
      );
    }
    task.abort();
  }
}
