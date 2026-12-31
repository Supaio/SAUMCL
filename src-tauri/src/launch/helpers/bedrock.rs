use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use windows::ApplicationModel::Core::AppListEntry;
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::Packaging::Appx::{
  GetPackageFamilyName, PACKAGE_FAMILY_NAME_MAX_LENGTH,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
  CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
  INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
  WaitForSingleObject,
};
use windows::core::{HSTRING, Owned, PWSTR, Result, h};

use crate::launch::playtime::{BEDROCK_SESSION_ID, PlaytimeState};

// Only the retail game. The launcher and Minecraft Preview have separate package families.
const GAME_FAMILY: &HSTRING = h!("Microsoft.MinecraftUWP_8wekyb3d8bbwe");

fn game_entry() -> Result<Option<AppListEntry>> {
  super::minecraft_games::store_entry(GAME_FAMILY)
}

pub fn is_installed() -> Result<bool> {
  game_entry().map(|entry| entry.is_some())
}

pub fn launch() -> std::result::Result<(), &'static str> {
  let failed = |error: windows::core::Error| {
    log::warn!("Windows Bedrock activation failed: {error}");
    "BEDROCK_LAUNCH_FAILED"
  };
  let entry = game_entry()
    .map_err(failed)?
    .ok_or("BEDROCK_NOT_INSTALLED")?;
  if entry
    .LaunchAsync()
    .and_then(|request| request.get())
    .map_err(failed)?
  {
    Ok(())
  } else {
    Err("BEDROCK_LAUNCH_FAILED")
  }
}

fn session_id(pid: u32) -> Result<u32> {
  let mut session = 0;
  unsafe { ProcessIdToSessionId(pid, &mut session)? };
  Ok(session)
}

fn is_game_executable(name: &[u16]) -> bool {
  let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
  String::from_utf16_lossy(&name[..end]).eq_ignore_ascii_case("Minecraft.Windows.exe")
}

fn is_retail_game(process: HANDLE) -> bool {
  let mut family = [0u16; PACKAGE_FAMILY_NAME_MAX_LENGTH as usize + 1];
  let mut size = family.len() as u32;
  let result =
    unsafe { GetPackageFamilyName(process, &mut size, Some(PWSTR(family.as_mut_ptr()))) };
  result == ERROR_SUCCESS
    && String::from_utf16_lossy(&family[..size.saturating_sub(1) as usize])
      .eq_ignore_ascii_case(&GAME_FAMILY.to_string())
}

fn find_game_process() -> Result<Option<Owned<HANDLE>>> {
  let session = session_id(std::process::id())?;
  // The registered GameLaunchHelper exits before the game. Only open matching game
  // processes in this user's session, and exclude Preview by checking package identity.
  let snapshot = unsafe { Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?) };
  let mut entry = PROCESSENTRY32W {
    dwSize: size_of::<PROCESSENTRY32W>() as u32,
    ..Default::default()
  };
  unsafe { Process32FirstW(*snapshot, &mut entry)? };
  loop {
    let pid = entry.th32ProcessID;
    if is_game_executable(&entry.szExeFile)
      && session_id(pid).ok() == Some(session)
      && let Ok(handle) = unsafe {
        OpenProcess(
          PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
          false,
          pid,
        )
      }
    {
      let process = unsafe { Owned::new(handle) };
      if is_retail_game(*process) && unsafe { WaitForSingleObject(*process, 0) } == WAIT_TIMEOUT {
        return Ok(Some(process));
      }
    }
    if unsafe { Process32NextW(*snapshot, &mut entry) }.is_err() {
      return Ok(None);
    }
  }
}

pub fn watch_playtime(app: AppHandle, after_launch: bool) {
  tauri::async_runtime::spawn_blocking(move || {
    // Probe once on launcher startup, or briefly while Windows starts the game.
    let deadline = Instant::now() + Duration::from_secs(90);
    let process = loop {
      match find_game_process() {
        Ok(Some(process)) => break process,
        Ok(None) if after_launch && Instant::now() < deadline => {
          std::thread::sleep(Duration::from_secs(1));
        }
        Ok(None) => return,
        Err(error) => {
          log::warn!("Bedrock process detection failed: {error}");
          return;
        }
      }
    };
    let state = app.state::<PlaytimeState>();
    match state.start_bedrock(Instant::now()) {
      Ok(true) => {}
      Ok(false) => return,
      Err(error) => {
        log::warn!("Bedrock playtime start: {error}");
        return;
      }
    }
    // Wait on the original process handle so PID reuse cannot extend playtime.
    if unsafe { WaitForSingleObject(*process, INFINITE) } != WAIT_OBJECT_0 {
      log::warn!("Bedrock process wait failed");
    }
    if let Err(error) = state.finish(BEDROCK_SESSION_ID) {
      log::warn!("Bedrock playtime finish: {error}");
    }
  });
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn only_the_game_executable_qualifies_for_playtime() {
    for name in ["GameLaunchHelper.exe", "MinecraftLauncher.exe", "javaw.exe"] {
      assert!(!is_game_executable(
        &name.encode_utf16().collect::<Vec<_>>()
      ));
    }
    let name = "MINECRAFT.Windows.exe\0".encode_utf16().collect::<Vec<_>>();
    assert!(is_game_executable(&name));
    assert!(!is_retail_game(unsafe {
      windows::Win32::System::Threading::GetCurrentProcess()
    }));
    find_game_process().unwrap();
  }

  #[test]
  #[ignore = "Requires Minecraft for Windows installed for the current user"]
  fn resolves_retail_game_without_launching_it() {
    assert!(is_installed().unwrap());
    let entry = game_entry().unwrap().expect("Minecraft for Windows");
    let id = entry.AppUserModelId().unwrap().to_string();
    assert_eq!(id.split_once('!').unwrap().0, GAME_FAMILY.to_string());
  }
}
