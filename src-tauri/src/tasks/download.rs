use async_speed_limit::Limiter;
use futures::stream::TryStreamExt;
use serde::{Deserialize, Serialize};
use sjmcl_types::error::{SJMCLError, SJMCLResult};
use std::error::Error;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tauri::{AppHandle, Manager, Url};
use tauri_plugin_http::reqwest;
use tauri_plugin_http::reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, ETAG, IF_RANGE, RANGE};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio_util::compat::FuturesAsyncReadCompatExt;

use crate::launcher_config::commands::retrieve_launcher_config;
use crate::resource::helpers::curseforge::is_forge_cdn;
use crate::tasks::streams::ProgressStream;
use crate::tasks::streams::desc::{PDesc, PStatus};
use crate::tasks::streams::reporter::Reporter;
use crate::tasks::*;
use crate::utils::fs::{calculate_sha256, validate_sha1};
use crate::utils::web::with_retry;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DownloadParam {
  pub src: Url,
  pub dest: PathBuf,
  pub filename: Option<String>,
  pub sha1: Option<String>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub sha256: Option<String>,
}

fn strong_etag(value: &str) -> Option<&str> {
  (value.starts_with('"') && value.ends_with('"') && value.len() >= 2).then_some(value)
}

fn resumed_total(range: &str, offset: u64) -> Option<u64> {
  let (start_end, total) = range.strip_prefix("bytes ")?.split_once('/')?;
  let (start, end) = start_end.split_once('-')?;
  let start: u64 = start.parse().ok()?;
  let end: u64 = end.parse().ok()?;
  let total: u64 = total.parse().ok()?;
  (start == offset && start <= end && end.checked_add(1) == Some(total)).then_some(total)
}

async fn open_download_file(path: &Path, offset: u64) -> std::io::Result<tokio::fs::File> {
  if let Some(parent) = path.parent() {
    tokio::fs::create_dir_all(parent).await?;
  }
  if offset == 0 {
    return tokio::fs::File::create(path).await;
  }
  let mut file = tokio::fs::OpenOptions::new().write(true).open(path).await?;
  file.set_len(offset).await?;
  file.seek(std::io::SeekFrom::Start(offset)).await?;
  Ok(file)
}

pub struct DownloadTask {
  p_handle: PTaskHandle,
  param: DownloadParam,
  dest_path: PathBuf,
  report_interval: Duration,
}

impl DownloadTask {
  pub fn new(
    app_handle: AppHandle,
    task_id: u32,
    task_group: Option<String>,
    param: DownloadParam,
    report_interval: Duration,
  ) -> Self {
    let cache_dir = retrieve_launcher_config(app_handle.clone())
      .unwrap()
      .download
      .cache
      .directory;
    DownloadTask {
      p_handle: PTaskHandle::new(
        PDesc::<PTaskParam>::new(
          task_id,
          task_group.clone(),
          0,
          PTaskParam::Download(param.clone()),
          PStatus::InProgress,
        ),
        Duration::from_secs(1),
        cache_dir.clone().join(format!("task-{task_id}.json")),
        Reporter::new(
          0,
          Duration::from_secs(1),
          TauriEventSink::new(app_handle.clone()),
        ),
      ),
      param: param.clone(),
      dest_path: cache_dir.clone().join(param.dest.clone()),
      report_interval,
    }
  }

  pub fn from_descriptor(
    app_handle: AppHandle,
    desc: PTaskDesc,
    report_interval: Duration,
  ) -> Self {
    let param = match &desc.payload {
      PTaskParam::Download(param) => param.clone(),
    };

    let cache_dir = retrieve_launcher_config(app_handle.clone())
      .unwrap()
      .download
      .cache
      .directory;
    let task_id = desc.task_id;
    let path = cache_dir.join(format!("task-{task_id}.json"));
    DownloadTask {
      p_handle: PTaskHandle::new(
        PTaskDesc {
          status: PStatus::Waiting,
          ..desc
        },
        Duration::from_secs(1),
        path,
        Reporter::new(
          desc.total,
          Duration::from_secs(1),
          TauriEventSink::new(app_handle.clone()),
        ),
      ),
      param: param.clone(),
      dest_path: cache_dir.clone().join(param.dest.clone()),
      report_interval,
    }
  }

  async fn send_request(
    client: &reqwest::Client,
    offset: u64,
    etag: Option<&str>,
    param: &DownloadParam,
  ) -> SJMCLResult<reqwest::Response> {
    let forge_download = is_forge_cdn(&param.src);
    let client = if forge_download {
      client.clone().into()
    } else {
      with_retry(client.clone())
    };
    let mut request = client
      .get(param.src.clone())
      .header(ACCEPT_ENCODING, "identity");
    if forge_download {
      request = request.timeout(Duration::from_secs(30 * 60));
    }
    if offset > 0 {
      request = request.header(RANGE, format!("bytes={offset}-"));
      if let Some(etag) = etag {
        request = request.header(IF_RANGE, etag);
      }
    }

    request
      .send()
      .await
      .map_err(|e| SJMCLError(format!("{:?}", e.source())))
  }

  async fn download_response(
    client: &reqwest::Client,
    offset: u64,
    etag: Option<&str>,
    param: &DownloadParam,
  ) -> SJMCLResult<(reqwest::Response, u64, Option<u64>)> {
    use reqwest::StatusCode;

    let mut response = Self::send_request(client, offset, etag, param).await?;
    if offset > 0 && response.status() == StatusCode::PARTIAL_CONTENT {
      let total = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| resumed_total(value, offset));
      let changed = response
        .headers()
        .get(ETAG)
        .is_some_and(|value| etag.is_some_and(|expected| value.to_str().ok() != Some(expected)));
      if let Some(total) = total
        && !changed
        && response
          .content_length()
          .is_none_or(|length| length == total - offset)
      {
        return Ok((response, offset, Some(total)));
      }
    }
    if offset > 0
      && matches!(
        response.status(),
        StatusCode::PARTIAL_CONTENT | StatusCode::RANGE_NOT_SATISFIABLE
      )
    {
      response = Self::send_request(client, 0, None, param).await?;
    }
    let response = response.error_for_status().map_err(|error| {
      SJMCLError(format!(
        "HTTP {}",
        error.status().map_or(0, |status| status.as_u16())
      ))
    })?;
    if response.status() != StatusCode::OK {
      return Err(SJMCLError("INCOMPLETE_DOWNLOAD".to_string()));
    }
    let length = response.content_length();
    Ok((response, 0, length))
  }

  async fn future_impl(
    self,
    app_handle: AppHandle,
    limiter: Option<Limiter>,
  ) -> SJMCLResult<(
    impl Future<Output = SJMCLResult<()>> + Send,
    Arc<RwLock<PTaskHandle>>,
  )> {
    let offset = u64::try_from(self.p_handle.desc.current).unwrap_or_default();
    let etag = self.p_handle.desc.etag.clone();
    let handle = Arc::new(RwLock::new(self.p_handle));
    let task_handle = handle.clone();
    let param = self.param.clone();
    Ok((
      async move {
        let etag = etag.as_deref().and_then(strong_etag);
        let disk_size = match tokio::fs::metadata(&self.dest_path).await {
          Ok(metadata) => metadata.len(),
          Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
          Err(error) => return Err(error.into()),
        };
        let offset = if etag.is_some() || param.sha1.is_some() || param.sha256.is_some() {
          offset.min(disk_size)
        } else {
          0
        };
        let client = app_handle.state::<reqwest::Client>();
        let (response, offset, total) =
          Self::download_response(&client, offset, etag, &param).await?;
        let response_etag = response
          .headers()
          .get(ETAG)
          .and_then(|value| value.to_str().ok())
          .and_then(strong_etag)
          .or_else(|| if offset > 0 { etag } else { None })
          .map(str::to_owned);
        let body = response
          .bytes_stream()
          .map_err(|error| std::io::Error::other(error.without_url()));
        let stream = ProgressStream::new(body, task_handle.clone());
        let mut file = open_download_file(&self.dest_path, offset).await?;
        {
          let mut task_handle = task_handle.write().unwrap();
          if task_handle.status().is_cancelled() {
            return Ok(());
          }
          task_handle.desc.current = offset as i64;
          task_handle.desc.etag = response_etag;
          task_handle.set_total(
            total
              .and_then(|length| i64::try_from(length).ok())
              .unwrap_or(-1),
          );
          if task_handle.status().is_stopped() {
            task_handle.mark_stopped();
          } else {
            task_handle.mark_started();
          }
        }
        let written = if let Some(lim) = limiter {
          tokio::io::copy(&mut lim.limit(stream.into_async_read()).compat(), &mut file).await?
        } else {
          tokio::io::copy(&mut stream.into_async_read().compat(), &mut file).await?
        };
        file.flush().await?;
        drop(file);
        if task_handle.read().unwrap().status().is_cancelled() {
          tokio::fs::remove_file(&self.dest_path).await?;
          return Ok(());
        }
        if total.is_some_and(|length| offset.checked_add(written) != Some(length)) {
          return Err(SJMCLError("INCOMPLETE_DOWNLOAD".to_string()));
        }
        let checksum = if let Some(expected) = param.sha256 {
          let path = self.dest_path.clone();
          tauri::async_runtime::spawn_blocking(move || {
            if calculate_sha256(&path)?.eq_ignore_ascii_case(&expected) {
              Ok(())
            } else {
              Err(SJMCLError("CHECKSUM_MISMATCH".to_string()))
            }
          })
          .await
          .map_err(|error| SJMCLError(error.to_string()))?
        } else if let Some(expected) = param.sha1 {
          validate_sha1(self.dest_path, expected)
        } else {
          Ok(())
        };
        let mut handle = task_handle.write().unwrap();
        if handle.status().is_cancelled() {
          return Ok(());
        }
        if let Err(error) = checksum {
          handle.desc.current = 0;
          handle.desc.etag = None;
          return Err(error);
        }
        handle.mark_completed();
        Ok(())
      },
      handle,
    ))
  }

  pub async fn future(
    self,
    app_handle: AppHandle,
    limiter: Option<Limiter>,
  ) -> SJMCLResult<(
    impl Future<Output = SJMCLResult<()>> + Send,
    Arc<RwLock<PTaskHandle>>,
  )> {
    Self::future_impl(self, app_handle, limiter).await
  }
}

#[cfg(test)]
mod tests {
  use std::io::{Read, Write};
  use std::net::TcpListener;

  use crate::tasks::download::{DownloadParam, DownloadTask, open_download_file, resumed_total};
  use tauri_plugin_http::reqwest;
  use tokio::io::AsyncWriteExt;

  #[test]
  fn requires_a_range_that_matches_the_saved_offset_and_reaches_the_end() {
    assert_eq!(resumed_total("bytes 4-7/8", 4), Some(8));
    assert_eq!(resumed_total("bytes 3-7/8", 4), None);
    assert_eq!(resumed_total("bytes 4-5/8", 4), None);
    assert_eq!(resumed_total("bytes 4-7/*", 4), None);
    assert_eq!(resumed_total("bytes */8", 4), None);
  }

  #[tokio::test]
  async fn keeps_the_verified_prefix_and_discards_any_unrecorded_tail() {
    let path = std::env::temp_dir().join(format!("saumcl-download-{}", uuid::Uuid::new_v4()));
    tokio::fs::write(&path, b"abcd-unrecorded").await.unwrap();
    let mut file = open_download_file(&path, 4).await.unwrap();
    file.write_all(b"efgh").await.unwrap();
    file.flush().await.unwrap();
    drop(file);
    assert_eq!(tokio::fs::read(&path).await.unwrap(), b"abcdefgh");
    tokio::fs::remove_file(&path).await.unwrap();
  }

  #[tokio::test]
  async fn restarts_at_zero_if_the_server_returns_the_whole_file() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
      let (mut socket, _) = listener.accept().unwrap();
      socket
        .set_read_timeout(Some(std::time::Duration::from_secs(3)))
        .unwrap();
      let mut request = Vec::new();
      while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
      }
      let headers = String::from_utf8_lossy(&request).to_ascii_lowercase();
      assert!(headers.contains("range: bytes=4-"));
      assert!(headers.contains("if-range: \"old\""));
      socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh")
        .unwrap();
    });
    let param = DownloadParam {
      src: url.parse().unwrap(),
      dest: "fixture.bin".into(),
      filename: None,
      sha1: None,
      sha256: None,
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let (response, offset, size) =
      DownloadTask::download_response(&client, 4, Some("\"old\""), &param)
        .await
        .unwrap();
    assert_eq!(offset, 0);
    assert_eq!(size, Some(8));
    assert_eq!(response.bytes().await.unwrap().as_ref(), b"abcdefgh");
    server.join().unwrap();
  }
}
