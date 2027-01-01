mod account;
mod discover;
// mod extension; // Temporarily paused in SAUMCL.
mod instance;
// mod intelligence; // Paused in the SAUMCL school build.
mod launch;
mod launcher_config;
mod maintenance;
mod resource;
mod startup_storage;
mod tasks;
mod utils;

use account::helpers::authlib_injector::info::refresh_and_update_auth_servers;
use account::helpers::offline::yggdrasil_server::YggdrasilServer;
use account::models::AccountInfo;
use instance::helpers::misc::refresh_and_update_instances;
use instance::models::misc::Instance;
use launch::helpers::window_lifecycle::LaunchWindowState;
use launch::models::LaunchingState;
use launch::playtime::PlaytimeState;
use launcher_config::helpers::java::refresh_and_update_javas;
use launcher_config::helpers::misc::auto_clear_download_cache;
use launcher_config::models::{JavaInfo, LauncherConfig};
use resource::helpers::mod_db::{ModDataBase, initialize_mod_db};
use resource::helpers::translation::LocalModTranslationsCache;
use resource::helpers::translation::cache::ResourceTranslationsCache;
use sjmcl_types::storage::Storage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, OnceLock};
use tasks::monitor::TaskMonitor;
use tauri::Manager;
use utils::portable::is_portable;
use utils::web::build_sjmcl_client;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
use tauri::path::BaseDirectory;
use tauri_plugin_opener::OpenerExt;

#[cfg(target_os = "windows")]
use tauri_plugin_decorum::WebviewWindowExt;

static EXE_PATH: LazyLock<PathBuf> = LazyLock::new(|| std::env::current_exe().unwrap());
static EXE_DIR: LazyLock<PathBuf> = LazyLock::new(|| EXE_PATH.parent().unwrap().to_path_buf());
static IS_PORTABLE: LazyLock<bool> = LazyLock::new(|| is_portable().unwrap_or(false));
static APP_DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

fn open_modpack_deeplink(handle: &tauri::AppHandle, path: &str) {
  let deep_link = format!("saumcl://import-modpack?path={}", urlencoding::encode(path));
  let _ = handle.opener().open_url(&deep_link, None::<&str>);
}

pub async fn run() {
  let exit_code = {
    let builder = tauri::Builder::default()
      .plugin(tauri_plugin_clipboard_manager::init())
      .plugin(tauri_plugin_deep_link::init())
      .plugin(tauri_plugin_dialog::init())
      .plugin(tauri_plugin_fs::init())
      .plugin(tauri_plugin_http::init())
      .plugin(tauri_plugin_opener::init())
      .plugin(tauri_plugin_os::init())
      .plugin(tauri_plugin_process::init())
      .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
        let main_window = app.get_webview_window("main").expect("no main window");
        let _ = main_window.show(); // may hide by launcher_visibility settings
        let _ = main_window.unminimize();
        // FIXME: this show() seems no use in macOS build mode (ref: https://github.com/tauri-apps/tauri/issues/13400#issuecomment-2866462355).
        let _ = main_window.set_focus();

        // .mrpack file association (warm start)
        for arg in &args {
          if arg.ends_with(".mrpack") && !arg.starts_with("saumcl://") {
            open_modpack_deeplink(app, arg);
          }
        }
      }))
      .plugin(
        tauri_plugin_window_state::Builder::new()
          .with_state_flags(
            tauri_plugin_window_state::StateFlags::POSITION
              | tauri_plugin_window_state::StateFlags::SIZE
              | tauri_plugin_window_state::StateFlags::MAXIMIZED,
          )
          .with_filter(|label| label == "main")
          .build(),
      );

    #[cfg(target_os = "windows")]
    let builder = builder.plugin(tauri_plugin_decorum::init());

    builder
      .invoke_handler(tauri::generate_handler![
        instance::campus::installed_campus_client,
        instance::campus::prepare_campus_client,
        instance::campus::retrieve_campus_install,
        instance::campus::cancel_campus_install,
        instance::campus::retrieve_shared_campus_config,
        maintenance::commands::retrieve_maintenance_status,
        maintenance::commands::inspect_campus_modpack,
        maintenance::commands::inspect_campus_mod,
        maintenance::commands::preview_campus_hosting,
        maintenance::commands::check_campus_draft,
        maintenance::commands::cancel_campus_check,
        maintenance::commands::activate_maintenance_key,
        maintenance::commands::import_maintenance_key,
        maintenance::commands::deactivate_maintenance_mode,
        maintenance::commands::retrieve_campus_draft,
        maintenance::commands::save_campus_draft,
        maintenance::commands::retrieve_campus_publisher,
        maintenance::commands::retrieve_published_campus_draft,
        maintenance::commands::retrieve_previous_campus_draft,
        maintenance::commands::publish_campus_draft,
        maintenance::commands::apply_campus_preview,
        maintenance::commands::retrieve_campus_preview,
        maintenance::commands::retrieve_community_draft,
        maintenance::commands::save_community_draft,
        maintenance::commands::retrieve_published_rewards,
        maintenance::commands::publish_community_reward,
        maintenance::commands::export_community_feed,
        maintenance::commands::apply_community_preview,
        maintenance::commands::retrieve_community_preview,
        instance::commands::query_game_server_addresses,
        launcher_config::commands::retrieve_launcher_config,
        launcher_config::commands::update_launcher_config,
        launcher_config::commands::reset_launcher_config,
        launcher_config::commands::export_launcher_config,
        launcher_config::commands::import_launcher_config,
        launcher_config::commands::export_launcher_config_file,
        launcher_config::commands::read_launcher_config_file,
        launcher_config::commands::apply_launcher_config_import,
        launcher_config::commands::reveal_launcher_config,
        launcher_config::commands::retrieve_custom_background_list,
        launcher_config::commands::add_custom_background,
        launcher_config::commands::delete_custom_background,
        launcher_config::commands::retrieve_java_list,
        launcher_config::commands::validate_java,
        launcher_config::commands::download_mojang_java,
        launcher_config::commands::retrieve_supported_graphics_renderers,
        launcher_config::commands::check_game_directory,
        launcher_config::commands::clear_download_cache,
        launcher_config::commands::check_launcher_update,
        launcher_config::commands::download_launcher_update,
        launcher_config::commands::install_launcher_update,
        account::commands::retrieve_player_list,
        account::commands::add_player_offline,
        account::commands::fetch_oauth_code,
        account::commands::add_player_oauth,
        account::commands::relogin_player_oauth,
        account::commands::cancel_oauth,
        account::commands::add_player_3rdparty_password,
        account::commands::relogin_player_3rdparty_password,
        account::commands::add_player_from_selection,
        account::commands::update_player_skin_offline_preset,
        account::commands::update_player_skin_offline_local,
        account::commands::delete_player,
        account::commands::refresh_player,
        account::commands::retrieve_microsoft_friend_list,
        account::commands::update_microsoft_friend,
        account::commands::retrieve_auth_server_list,
        account::commands::fetch_auth_server,
        account::commands::add_auth_server,
        account::commands::delete_auth_server,
        account::commands::retrieve_other_launcher_account_info,
        account::commands::import_external_account_info,
        instance::commands::retrieve_instance_list,
        instance::commands::create_instance,
        instance::commands::update_instance_config,
        instance::commands::retrieve_instance_game_config,
        instance::commands::reset_instance_game_config,
        instance::commands::retrieve_instance_subdir_path,
        instance::commands::read_instance_file,
        instance::commands::delete_instance,
        instance::commands::rename_instance,
        instance::commands::copy_resources_to_instances,
        instance::commands::move_resource_to_instance,
        instance::commands::retrieve_world_list,
        instance::commands::retrieve_world_details,
        instance::commands::retrieve_game_server_list,
        launch::commands::retrieve_playtime_stats,
        instance::commands::add_game_server,
        instance::commands::delete_game_server,
        instance::commands::retrieve_local_mod_list,
        instance::commands::retrieve_resource_pack_list,
        instance::commands::retrieve_server_resource_pack_list,
        instance::commands::retrieve_schematic_list,
        instance::commands::retrieve_shader_pack_list,
        instance::commands::retrieve_screenshot_list,
        instance::commands::toggle_mod_by_extension,
        instance::commands::create_launch_desktop_shortcut,
        instance::commands::finish_mod_loader_install,
        instance::commands::finish_optifine_loader_install,
        instance::commands::check_change_mod_loader_availablity,
        instance::commands::change_mod_loader,
        instance::commands::change_optifine,
        instance::commands::remove_mod_loader,
        instance::commands::remove_optifine,
        instance::commands::retrieve_modpack_meta_info,
        instance::commands::check_curseforge_import,
        instance::commands::download_curseforge_files,
        instance::commands::open_curseforge_zip_in_prism,
        instance::commands::install_curseforge_zip,
        instance::commands::add_custom_instance_icon,
        instance::commands::retrieve_exportable_file_list,
        instance::commands::export_modpack,
        #[cfg(target_os = "windows")]
        launch::commands::is_bedrock_installed,
        #[cfg(target_os = "windows")]
        launch::commands::launch_bedrock,
        #[cfg(target_os = "windows")]
        launch::commands::list_minecraft_games,
        #[cfg(target_os = "windows")]
        launch::commands::launch_minecraft_game,
        launch::commands::select_suitable_jre,
        launch::commands::validate_game_files,
        launch::commands::validate_selected_player,
        launch::commands::launch_game,
        launch::commands::cancel_launch_process,
        launch::commands::open_game_log_window,
        launch::commands::retrieve_game_log,
        launch::commands::retrieve_game_launching_state,
        launch::commands::export_game_crash_info,
        resource::commands::fetch_game_version_list,
        resource::commands::fetch_game_version_specific,
        resource::commands::fetch_mod_loader_version_list,
        resource::commands::fetch_optifine_version_list,
        resource::commands::fetch_resource_list_by_name,
        resource::commands::fetch_resource_version_packs,
        resource::commands::fetch_curseforge_pack_archive,
        resource::commands::download_game_server,
        resource::commands::fetch_remote_resource_by_local,
        resource::commands::update_mods,
        resource::commands::fetch_remote_resource_by_id,
        discover::commands::fetch_news_sources_info,
        discover::commands::fetch_news_post_summaries,
        // Extension commands are temporarily paused.
        // extension::commands::retrieve_extension_list,
        // extension::commands::add_extension,
        // extension::commands::delete_extension,
        tasks::commands::schedule_progressive_task_group,
        tasks::commands::cancel_progressive_task,
        tasks::commands::resume_progressive_task,
        tasks::commands::stop_progressive_task,
        tasks::commands::retrieve_progressive_task_list,
        tasks::commands::create_transient_task,
        tasks::commands::get_transient_task,
        tasks::commands::set_transient_task_state,
        tasks::commands::cancel_transient_task,
        tasks::commands::cancel_progressive_task_group,
        tasks::commands::stop_progressive_task_group,
        tasks::commands::resume_progressive_task_group,
        tasks::commands::delete_progressive_task_group,
        utils::commands::retrieve_memory_info,
        utils::commands::retrieve_resolution_upbound,
        utils::commands::retrieve_truetype_font_list,
        utils::commands::check_service_availability,
        utils::commands::extract_filename,
        utils::commands::create_window,
        utils::commands::delete_file,
        utils::commands::delete_directory,
        utils::commands::read_file,
        utils::commands::write_file,
      ])
      .setup(|app| {
        // init APP_DATA_DIR
        APP_DATA_DIR
          .set(app.path().resolve("", BaseDirectory::AppData).unwrap())
          .expect("APP_DATA_DIR initialization failed");

        // Set up logging
        utils::logging::setup_with_app(app.handle().clone()).unwrap();

        // Set the launcher config and other states
        // Also extract assets in `setup_with_app()` if the application is portable
        let mut launcher_config: LauncherConfig = startup_storage::load();
        let account_info: AccountInfo = startup_storage::load();
        launcher_config.setup_with_app(app.handle()).unwrap();
        startup_storage::save(&launcher_config);
        let auto_purge_launcher_logs = launcher_config.general.advanced.auto_purge_launcher_logs;
        app.manage(Mutex::new(launcher_config));

        // Migrate account info to new format
        // TODO: will be removed after the new migration utils crate implemented
        startup_storage::save(&account_info);
        app.manage(Mutex::new(account_info));
        app.manage(maintenance::commands::VerifiedMaintenanceAccounts::default());

        let instances: HashMap<String, Instance> = HashMap::new();
        app.manage(Mutex::new(instances));

        let javas: Vec<JavaInfo> = vec![];
        app.manage(Mutex::new(javas));

        let mod_database = ModDataBase::new();
        app.manage(Mutex::new(mod_database));

        app.manage(Box::pin(TaskMonitor::new(app.handle().clone())));

        let local_mod_translations = LocalModTranslationsCache::load().unwrap_or_default();
        app.manage(Mutex::new(local_mod_translations));

        let resource_translations = ResourceTranslationsCache::load().unwrap_or_default();
        app.manage(Mutex::new(resource_translations));

        let client = build_sjmcl_client(app.handle(), true);
        app.manage(client);

        let launching_queue = Vec::<LaunchingState>::new();
        app.manage(Mutex::new(launching_queue));
        app.manage(Mutex::new(LaunchWindowState::default()));
        app.manage(instance::campus::CampusInstallState::default());
        app.manage(instance::helpers::modpack::curseforge::CurseForgeImportState::default());
        app.manage(resource::helpers::curseforge::PendingPackIndex::default());

        app.manage(PlaytimeState::new(
          APP_DATA_DIR.get().unwrap().join("playtime.json"),
        ));
        #[cfg(target_os = "windows")]
        launch::helpers::bedrock::watch_playtime(app.handle().clone(), false);
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          let mut timer = tokio::time::interval(std::time::Duration::from_secs(60));
          loop {
            timer.tick().await;
            if let Err(error) = app_handle.state::<PlaytimeState>().flush() {
              log::warn!("Playtime checkpoint: {error}");
            }
          }
        });

        // start local yggdrasil server for offline accounts
        let local_ygg_server = YggdrasilServer::new();
        app.manage(Mutex::new(local_ygg_server.clone()));
        tauri::async_runtime::spawn(async move {
          local_ygg_server.run().await.unwrap_or_default();
        });

        // check if full account feature (offline and 3rd-party login) is available
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          account::helpers::misc::check_full_login_availability(&app_handle)
            .await
            .unwrap_or_default();
        });

        // Refresh all auth servers
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          refresh_and_update_auth_servers(&app_handle)
            .await
            .unwrap_or_default();
        });

        // Refresh all instances
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          refresh_and_update_instances(&app_handle, true).await;
        });

        // Refresh all javas
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          refresh_and_update_javas(&app_handle).await;
        });

        // Initialize mod database
        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          initialize_mod_db(&app_handle).await.unwrap_or_default();
        });

        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          tasks::background::monitor_background_process(app_handle).await;
        });

        // Auto purge launcher logs older than 30 days if enabled
        if auto_purge_launcher_logs {
          let app_handle = app.handle().clone();
          tauri::async_runtime::spawn(async move {
            let _ = utils::logging::purge_old_launcher_logs(app_handle, 30).await;
          });
        }

        let app_handle = app.handle().clone();
        tauri::async_runtime::spawn(async move {
          let _ = auto_clear_download_cache(&app_handle).await;
        });

        // On platforms other than macOS, set the menu to empty to hide the default menu.
        // On macOS, some shortcuts depend on default menu: https://github.com/tauri-apps/tauri/issues/12458
        #[cfg(not(target_os = "macos"))]
        {
          use tauri::menu::MenuBuilder;
          let menu = MenuBuilder::new(app).build()?;
          app.set_menu(menu)?;
        }

        // on Windows, setup overlay native caption buttons
        #[cfg(target_os = "windows")]
        {
          if let Some(main_window) = app.get_webview_window("main")
            && let Err(e) = main_window.create_overlay_titlebar()
          {
            log::warn!("Failed to setup native windows caption buttons: {e}");
          }
        }

        // Registering the deep links at runtime on Linux and Windows
        // ref: https://v2.tauri.app/plugin/deep-linking/#registering-desktop-deep-links-at-runtime
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
          use tauri_plugin_deep_link::DeepLinkExt;
          if let Err(e) = app.deep_link().register_all() {
            log::warn!("Failed to register deep links: {e}");
          }
        }

        // Intelligence / MCP is paused in the SAUMCL school build.
        // if launcher_mcp_config.enabled {
        //   intelligence::mcp_server::launcher::run(app.handle().clone(), &launcher_mcp_config);
        // }

        Ok(())
      })
      .build(tauri::generate_context!())
      // Catch and show a native error dialog when Tauri fails to initialize.
      // A plain panic would be invisible to the user by default, and tauri-plugin-dialog isn't available since the app never started.
      .unwrap_or_else(|e| {
        log::error!("Failed to build Tauri application: {:?}", e);
        eprintln!("Failed to build Tauri application: {:?}", e); // fallback when logging is not available
        native_dialog::DialogBuilder::message()
          .set_title("Initialization error")
          .set_text(format!("Cannot initialize SAUMCL due to an error:\n{e}"))
          .set_level(native_dialog::MessageLevel::Error)
          .alert()
          .show()
          .ok();
        std::process::exit(1);
      })
      .run_return(|app_handle, event| {
        match event {
          // .mrpack file association (cold start, reopen with deeplink)
          tauri::RunEvent::Ready => {
            #[cfg(not(target_os = "macos"))]
            {
              for arg in std::env::args() {
                if arg.ends_with(".mrpack") && !arg.starts_with("saumcl://") {
                  open_modpack_deeplink(app_handle, &arg);
                  break;
                }
              }
            }
          }
          #[cfg(target_os = "macos")]
          tauri::RunEvent::Opened { urls } => {
            for url in urls {
              if let Ok(path) = url.to_file_path()
                && path.extension().is_some_and(|ext| ext == "mrpack")
                && let Some(path_str) = path.to_str()
              {
                open_modpack_deeplink(app_handle, path_str);
              }
            }
          }
          // set normal exit flag.
          tauri::RunEvent::Exit => {
            if let Some(state) = app_handle.try_state::<PlaytimeState>() {
              let _ = state.flush();
            }
            log::info!("Launcher exited normally.");
            let _ = LauncherConfig::load().map(|mut config| {
              config.last_run_exited_normally = true;
              let _ = config.save();
            });
          }
          _ => {}
        }
      })
  };

  // log::info!("Launcher exited with code {exit_code}.");
  // let _ = LauncherConfig::load().map(|mut config| {
  //   config.last_run_exited_normally = exit_code == 0;
  //   let _ = config.save();
  // });

  std::process::exit(exit_code);
}
