#![deny(unused_must_use)]
#![feature(fn_traits)]
#![feature(duration_constructors)]
#![feature(duration_millis_float)]
#![feature(iterator_try_collect)]
#![feature(nonpoison_mutex)]
#![feature(sync_nonpoison)]
#![deny(clippy::all)]

use std::{
    env,
    fs::File,
    io::Write,
    panic::PanicHookInfo,
    str::FromStr,
    sync::{
        atomic::{AtomicBool, Ordering},
        nonpoison::Mutex,
    },
    time::SystemTime,
};

use ::client::{
    app_state::{AppState, UmuState},
    app_status::AppStatus,
    autostart::sync_autostart_on_startup,
    compat::UMU_LAUNCHER_EXECUTABLE,
};
use ::download_manager::DownloadManagerWrapper;
use ::games::scan::scan_install_dirs;
use ::process::ProcessManagerWrapper;
use ::remote::{
    auth::{self, HandshakeRequestBody, HandshakeResponse},
    cache::clear_cached_object,
    error::RemoteAccessError,
    fetch_object::fetch_object_wrapper,
    server_proto::handle_server_proto_wrapper,
    utils::{DROP_APP_HANDLE, DROP_CLIENT_ASYNC},
};
use database::{
    DB, borrow_db_checked, borrow_db_mut_checked, db::DATA_ROOT_DIR,
};
use log::{LevelFilter, debug, info, warn};
use log4rs::{
    Config,
    append::{console::ConsoleAppender, file::FileAppender},
    config::{Appender, Root},
};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent, WebviewBuilder, WebviewUrl,
    WindowBuilder, WindowEvent,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::DialogExt;
use url::Url;
use utils::app_emit;

mod client;
mod cloud_sync;
mod app_updates;
mod collections;
mod download_manager;
mod downloads;
mod pending_downloads;
mod games;
mod emulators;
mod process;
mod remote;
mod logging;
mod local_games;
mod installer_preview;
mod steam;
mod download_reporting;
mod activity_reporting;
mod scheduler;
mod settings;
mod updates;
mod version_options;

use client::*;
use download_manager::*;
use downloads::*;
use games::*;
use local_games::*;
use process::*;
use remote::*;
use settings::*;

use crate::scheduler::scheduler_task;

async fn setup(handle: AppHandle) -> AppState {
    let logfile = FileAppender::builder()
        .encoder(Box::new(logging::RedactingEncoder::new(
            "{d} | {l} | {f}:{L} - {m}{n}",
        )))
        .append(false)
        .build(DATA_ROOT_DIR.join("./drop.log"))
        .expect("Failed to setup logfile");

    let console = ConsoleAppender::builder()
        .encoder(Box::new(logging::RedactingEncoder::new(
            "{d} | {h({l})} | {f}:{L} - {m}{n}",
        )))
        .build();

    let log_level = env::var("RUST_LOG").unwrap_or(String::from("Info"));

    let config = Config::builder()
        .appenders(vec![
            Appender::builder().build("logfile", Box::new(logfile)),
            Appender::builder().build("console", Box::new(console)),
        ])
        .build(
            Root::builder()
                .appenders(vec!["logfile", "console"])
                .build(LevelFilter::from_str(&log_level).expect("Invalid log level")),
        )
        .expect("Failed to build config");

    log4rs::init_config(config).expect("Failed to initialise log4rs");

    ProcessManagerWrapper::init(handle.clone());
    ::remote::proxy::initialize();
    activity_reporting::start(&handle);
    DownloadManagerWrapper::init(handle.clone());
    download_reporting::start(&handle);
    app_updates::start(&handle);
    cloud_sync::start(&handle);

    debug!("checking if database is set up");
    let is_set_up = DB.database_is_set_up();

    #[cfg(not(target_os = "linux"))]
    let umu_state = UmuState::NotNeeded;

    #[cfg(target_os = "linux")]
    let umu_state = match UMU_LAUNCHER_EXECUTABLE.is_some() {
        true => UmuState::Installed,
        false => UmuState::NotInstalled,
    };

    let _ = scan_install_dirs();
    ::games::local::reset_interrupted(&mut borrow_db_mut_checked());

    if !is_set_up {
        return AppState {
            status: AppStatus::NotConfigured,
            user: None,
            umu_state,
        };
    }

    debug!("database is set up");

    // TODO: Account for possible failure
    let (app_status, user) = auth::setup().await;

    // Keep unavailable libraries registered (for example, an unplugged drive).
    // Discovery rebinds moved installs; a missing old absolute path must not
    // erase the state needed to recover them on the next scan.

    debug!("finished setup!");

    // Sync autostart state
    if let Err(e) = sync_autostart_on_startup(&handle) {
        warn!("failed to sync autostart state: {e}");
    }

    AppState {
        status: app_status,
        user,
        umu_state,
    }
}

pub fn custom_panic_handler(e: &PanicHookInfo) -> Option<()> {
    let crash_file = DATA_ROOT_DIR.join(format!(
        "crash-{}.log",
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .ok()?
            .as_secs()
    ));
    let mut file = File::create_new(crash_file).ok()?;
    file.write_all(::remote::proxy::redact(&format!("Drop crashed with the following panic:\n{e}")).as_bytes())
        .ok()?;
    drop(file);

    Some(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // let global_span = span!(Level::TRACE, "global_span");
    // let _enter = global_span.enter();
    std::panic::set_hook(Box::new(|e| {
        let _ = custom_panic_handler(e);
        println!("{e}");
    }));

    let mut builder = tauri::Builder::default()
        .manage(app_updates::DesktopUpdater::default())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_dialog::init());

    #[cfg(desktop)]
    #[allow(unused_variables)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|_app, argv, _cwd| {
            // when defining deep link schemes at runtime, you must also check `argv` here
        }));
    }

    let app = builder
        .plugin(tauri_plugin_deep_link::init())
        .invoke_handler(tauri::generate_handler![
            // Core utils
            fetch_state,
            activity_reporting::report_client_error,
            quit,
            fetch_system_data,
            app_updates::desktop_update_status,
            app_updates::set_desktop_automatic_updates,
            app_updates::check_desktop_update,
            app_updates::install_desktop_update,
            open_fs,
            // User utils
            update_settings,
            fetch_settings,
            cloud_sync::set_cloud_saves_enabled,
            cloud_sync::fetch_cloud_save_status,
            cloud_sync::upload_cloud_save,
            cloud_sync::restore_cloud_save,
            cloud_sync::recover_cloud_save,
            cloud_sync::open_cloud_save_recovery,
            cloud_sync::restore_local_save_backup,
            cloud_sync::retry_cloud_save_restore,
            // Auth
            auth_initiate,
            auth_initiate_code,
            retry_connect,
            manual_recieve_handshake,
            sign_out,
            // Remote
            use_remote,
            gen_drop_url,
            fetch_drop_object,
            check_online,
            prepare_store,
            fetch_connection_settings,
            update_proxy_auth,
            // Library
            fetch_library,
            collections::set_library_membership,
            fetch_game,
            emulators::fetch_installed_emulators,
            emulators::open_emulator,
            emulators::uninstall_emulator,
            emulators::fetch_missing_emulators,
            add_download_dir,
            delete_download_dir,
            fetch_download_dir_stats,
            fetch_install_locations,
            set_default_download_dir,
            fetch_game_status,
            fetch_game_version_options,
            update_game_configuration,
            save_local_game,
            steam::steam_context,
            steam::steam_save,
            steam::steam_remove,
            steam::steam_prefer,
            steam::steam_play,
            steam::steam_launch_preferred,
            steam::steam_cleanup,
            fetch_local_game,
            remove_local_game,
            find_local_launchers,
            fetch_installer_location,
            fetch_installer_companion_files,
            delete_installer_companion,
            installer_preview::preview_installer_download,
            fetch_installer_library_inputs,
            retry_installer_companions,
            find_installer_launchers,
            save_installer_location,
            rerun_installer,
            download_archive,
            resume_archive,
            // Downloads
            download_game,
            resume_download,
            verify_file_integrity,
            pending_downloads::fetch_pending_downloads,
            pending_downloads::queue_pending_download,
            move_download_in_queue,
            move_queued_download,
            pause_downloads,
            resume_downloads,
            cancel_game,
            uninstall_game,
            // Processes
            launch_game,
            kill_game,
            toggle_autostart,
            get_autostart_enabled,
            open_process_logs,
            get_launch_options,
            get_process_handlers,
            #[cfg(target_os = "linux")]
            ::process::compat::fetch_proton_paths,
            #[cfg(target_os = "linux")]
            ::process::compat::add_proton_layer,
            #[cfg(target_os = "linux")]
            ::process::compat::remove_proton_layer,
            #[cfg(target_os = "linux")]
            ::process::compat::set_default
        ])
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--minimize"]),
        ))
        .setup(|app| {
            if cfg!(feature = "development-release")
                != (app.config().identifier == "org.droposs.client.dev")
            {
                return Err(std::io::Error::other(
                    "Desktop bundle identity does not match the release channel",
                )
                .into());
            }
            let handle = app.handle().clone();

            tauri::async_runtime::block_on(async move {
                let state = setup(handle.clone()).await;
                info!("initialized drop client");
                app.manage(Mutex::new(state));

                let global_app_handle = handle;
                {
                    let mut app_handle_lock = DROP_APP_HANDLE.lock().await;
                    app_handle_lock.replace(global_app_handle);
                };

                {
                    use tauri_plugin_deep_link::DeepLinkExt;
                    let _ = app.deep_link().register_all();
                    debug!("registered all pre-defined deep links");
                }

                let handle = app.handle().clone();

                let width = 1536.0;
                let height = 864.0;

                let main_window = WindowBuilder::new(&handle, "main")
                    .title(if cfg!(feature = "development-release") {
                        "Drop Desktop Dev"
                    } else {
                        "Drop Desktop App"
                    })
                    .min_inner_size(1000.0, 500.0)
                    .inner_size(width, height)
                    .decorations(false)
                    .shadow(false)
                    .build()
                    .expect("failed to build main window");

                main_window
                    .add_child(
                        WebviewBuilder::new("frontend", WebviewUrl::App("main".into()))
                            .auto_resize(),
                        LogicalPosition::new(0., 0.),
                        LogicalSize::new(width, height),
                    )
                    .expect("failed to create frontend webview");

                app.deep_link().on_open_url(move |event| {
                    debug!("handling desktop sign-in link");
                    let binding = event.urls();
                    let url = match binding.first() {
                        Some(url) => url,
                        None => {
                            warn!("No value recieved from deep link. Is this a drop server?");
                            return;
                        }
                    };
                    let scheme = if cfg!(feature = "development-release") {
                        "drop-dev"
                    } else {
                        "drop"
                    };
                    if url.scheme() == scheme && url.host_str() == Some("handshake") {
                        tauri::async_runtime::spawn(recieve_handshake(
                            handle.clone(),
                            url.path().to_string(),
                        ));
                    }
                });
                let open_menu_item = MenuItem::with_id(app, "open", "Open", true, None::<&str>)
                    .expect("Failed to generate open menu item");

                let sep = PredefinedMenuItem::separator(app)
                    .expect("Failed to generate menu separator item");

                let quit_menu_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)
                    .expect("Failed to generate quit menu item");

                let menu = Menu::with_items(
                    app,
                    &[
                        &open_menu_item,
                        &sep,
                        /*
                        &MenuItem::with_id(app, "show_library", "Library", true, None::<&str>)?,
                        &MenuItem::with_id(app, "show_settings", "Settings", true, None::<&str>)?,
                        &PredefinedMenuItem::separator(app)?,
                         */
                        &quit_menu_item,
                    ],
                )
                .expect("Failed to generate menu");

                if env::var("NO_TRAY_ICON").is_ok_and(|value| value.to_lowercase() == "true") {
                    TRAY_DISABLED.store(true, Ordering::Relaxed);
                } else if !tray_icon_supported() {
                    warn!(
                        "appindicator library not available at runtime, disabling system tray icon"
                    );
                    TRAY_DISABLED.store(true, Ordering::Relaxed);
                }

                run_on_tray(|| {
                    let tray = TrayIconBuilder::new()
                        .icon(
                            app.default_window_icon()
                                .expect("Failed to get default window icon")
                                .clone(),
                        )
                        .menu(&menu)
                        .on_menu_event(|app, event| match event.id.as_ref() {
                            "open" => {
                                #[cfg(target_os = "linux")]
                                {
                                    // Resume webview rendering after showing
                                    app_emit!(app, "window_visibility_change", ());
                                }

                                app.get_window("main")
                                    .expect("Failed to get main window")
                                    .show()
                                    .expect("Failed to show window");
                            }
                            "quit" => {
                                app.exit(0);
                            }

                            _ => {
                                warn!("menu event not handled: {:?}", event.id);
                            }
                        })
                        .build(app);

                    if let Err(e) = tray {
                        warn!("failed to set up system tray icon, disabling tray: {e}");
                        TRAY_DISABLED.store(true, Ordering::Relaxed);
                    }
                });

                {
                    let mut db_handle = borrow_db_mut_checked();
                    if let Some(original) = db_handle.prev_database.take() {
                        let canonicalised = match original.canonicalize() {
                            Ok(o) => o,
                            Err(_) => original,
                        };
                        warn!(
                            "Database corrupted. Original file at {}",
                            canonicalised.display()
                        );
                        app.dialog()
                            .message(format!(
                                "Database corrupted. A copy has been saved at: {}",
                                canonicalised.display()
                            ))
                            .title("Database corrupted")
                            .show(|_| {});
                    }
                }

                tokio::spawn(async move { scheduler_task().await });
            });

            Ok(())
        })
        .register_asynchronous_uri_scheme_protocol("object", move |_ctx, request, responder| {
            tauri::async_runtime::spawn(async move {
                fetch_object_wrapper(request, responder).await;
            });
        })
        .register_asynchronous_uri_scheme_protocol("server", |_ctx, request, responder| {
            tauri::async_runtime::spawn(async move {
                handle_server_proto_wrapper(request, responder).await;
            });
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                run_on_tray(|| {
                    // Pause webview rendering before hiding to prevent idle CPU usage
                    #[cfg(target_os = "linux")]
                    {
                        let _ = window.app_handle().emit("window_visibility_change", ());
                    }

                    window.hide().expect("Failed to hide window in tray");
                    api.prevent_close();
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("error while running tauri application");

    app.run(|_app_handle, event| {
        if let RunEvent::ExitRequested {
            code,
            api,
            ..
        } = event
        {
            run_on_tray(|| {
                if code.is_none() {
                    api.prevent_exit();
                }
            });
        }
    });
}

static TRAY_DISABLED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
fn tray_icon_supported() -> bool {
    [
        "libayatana-appindicator3.so.1",
        "libappindicator3.so.1",
        "libayatana-appindicator3.so",
        "libappindicator3.so",
    ]
    .iter()
    .any(|name| unsafe { libloading::Library::new(name) }.is_ok())
}

#[cfg(not(target_os = "linux"))]
fn tray_icon_supported() -> bool {
    true
}

fn run_on_tray<T: FnOnce()>(f: T) {
    if TRAY_DISABLED.load(Ordering::Relaxed) {
        return;
    }
    (f)();
}

// TODO: Refactor
pub async fn recieve_handshake(app: AppHandle, path: String) {
    // Tell the app we're processing
    app_emit!(&app, "auth/processing", ());

    let handshake_result = recieve_handshake_logic(&app, path).await;
    if let Err(e) = handshake_result {
        warn!("error with authentication: {e}");
        app_emit!(&app, "auth/failed", e.to_string());
        return;
    }

    let app_state = app.state::<Mutex<AppState>>();

    let (app_status, user) = auth::setup().await;

    let mut state_lock = app_state.lock();

    state_lock.status = app_status;
    state_lock.user = user;

    let _ = clear_cached_object("collections");
    let _ = clear_cached_object("library");

    drop(state_lock);

    app_emit!(&app, "auth/finished", ());
}

// TODO: Refactor
async fn recieve_handshake_logic(app: &AppHandle, path: String) -> Result<(), RemoteAccessError> {
    let path_chunks: Vec<&str> = path.split('/').collect();
    if path_chunks.len() != 3 {
        app_emit!(app, "auth/failed", ());
        return Err(RemoteAccessError::HandshakeFailed(
            "failed to parse token".to_string(),
        ));
    }

    let base_url = {
        let handle = borrow_db_checked();
        Url::parse(handle.base_url.as_str())?
    };

    let client_id = path_chunks
        .get(1)
        .expect("Failed to get client id from path chunks");
    let token = path_chunks
        .get(2)
        .expect("Failed to get token from path chunks");
    let body = HandshakeRequestBody::new((client_id).to_string(), (token).to_string());

    let endpoint = base_url.join("/api/v1/client/auth/handshake")?;
    let client = DROP_CLIENT_ASYNC.clone();
    let response = client.post(endpoint).json(&body).send().await?;
    debug!("handshake responsded with {}", response.status().as_u16());
    if !response.status().is_success() {
        return Err(RemoteAccessError::InvalidResponse(response.json().await?));
    }
    let response_struct: HandshakeResponse = response.json().await?;

    {
        let mut handle = borrow_db_mut_checked();
        handle.auth = Some(response_struct.into());
    }

    Ok(())
}
