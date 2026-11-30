use std::sync::nonpoison::Mutex;

use client::app_state::AppState;
use database::{GameDownloadStatus, borrow_db_checked, models::data::InstalledGameType};
use games::collections::collection::Collections;
use remote::{
    auth::generate_authorization_header,
    cache::{cache_object, clear_cached_object, get_cached_object},
    error::RemoteAccessError,
    offline,
    requests::{generate_url, make_authenticated_get},
    utils::DROP_CLIENT_ASYNC,
};

pub async fn fetch_collections(
    state: tauri::State<'_, Mutex<AppState>>,
    hard_refresh: Option<bool>,
) -> Result<Collections, RemoteAccessError> {
    offline!(
        state,
        fetch_collections_online,
        fetch_collections_offline,
        hard_refresh
    )
    .await
}

pub async fn fetch_collections_online(
    hard_refresh: Option<bool>,
) -> Result<Collections, RemoteAccessError> {
    let do_hard_refresh = hard_refresh.unwrap_or(false);
    if !do_hard_refresh && let Ok(cached_response) = get_cached_object::<Collections>("collections")
    {
        return Ok(cached_response);
    }

    let response =
        make_authenticated_get(generate_url(&["/api/v1/client/collection"], &[])?).await?;

    let collections: Collections = response.json().await?;

    cache_object("collections", &collections)?;

    Ok(collections)
}

pub async fn fetch_collections_offline(
    _hard_refresh: Option<bool>,
) -> Result<Collections, RemoteAccessError> {
    let mut cached = get_cached_object::<Collections>("collections")?;

    let db_handle = borrow_db_checked();

    for collection in cached.iter_mut() {
        collection.entries.retain(|v| {
            matches!(
                &db_handle
                    .applications
                    .game_statuses
                    .get(&v.game_id)
                    .unwrap_or(&GameDownloadStatus::Remote {}),
                GameDownloadStatus::Installed {
                    install_type: InstalledGameType::Installed | InstalledGameType::SetupRequired,
                    ..
                }
            )
        });
    }

    Ok(cached)
}

/// Manage membership only. Never uninstall a game or touch its downloaded files.
#[tauri::command]
pub async fn set_library_membership(
    game_id: String,
    collection_id: Option<String>,
    included: bool,
    app: tauri::AppHandle,
) -> Result<(), String> {
    {
        let db = borrow_db_checked();
        if db.settings.force_offline || db.auth.is_none() {
            return Err("Connect to your server to change your library.".into());
        }
        if db.applications.local_games.contains_key(&game_id) {
            return Err("Device-local games cannot be added to server collections.".into());
        }
    }
    let collection = match collection_id {
        Some(id) => uuid::Uuid::parse_str(&id)
            .map_err(|_| "Invalid collection.")?
            .to_string(),
        None => "default".into(),
    };
    let url = generate_url(&["/api/v1/client/collection", &collection, "entry"], &[])
        .map_err(|error| error.to_string())?;
    let header = generate_authorization_header().map_err(|error| error.to_string())?;
    let request = if included {
        DROP_CLIENT_ASYNC.post(url)
    } else {
        DROP_CLIENT_ASYNC.delete(url)
    };
    let response = request
        .header("Authorization", header)
        .json(&serde_json::json!({ "id": game_id }))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|error| RemoteAccessError::from(error).to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        return Err(match status.as_u16() {
            401 | 403 => "Sign in again or check your collection permissions.".into(),
            404 => "That game or collection is no longer available. Refresh your library and try again.".into(),
            _ => format!("The server couldn't update your library ({status})."),
        });
    }
    let _ = clear_cached_object("collections");
    let _ = clear_cached_object("library");
    utils::app_emit!(&app, "update_library", ());
    Ok(())
}
