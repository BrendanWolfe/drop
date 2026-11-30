use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::nonpoison::Mutex,
};

use database::{
    DownloadType, DownloadableMetadata, borrow_db_checked, install_locations::InstallLocationKind,
    platform::Platform,
};
use games::downloads::{
    companion,
    download_agent::DownloadInformation,
    drop_data::DropData,
    installer_files::preview_asset,
    utils::{disk_space, mounted_disks},
};
use serde::Serialize;

use crate::{
    AppState,
    downloads::companion_version,
    games::fetch_game_version_options_logic,
    local_games::{LibraryInputStatus, installed_library_input},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallerDownloadPreview {
    companions: Vec<CompanionPreview>,
    disks: Vec<DiskPreview>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CompanionPreview {
    name: String,
    source: Option<String>,
    size: u64,
    status: LibraryInputStatus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskPreview {
    mount: PathBuf,
    required: u64,
    available: u64,
}

#[tauri::command]
pub async fn preview_installer_download(
    game_id: String,
    version_id: String,
    target_platform: Platform,
    install_path: PathBuf,
    emulator_path: Option<PathBuf>,
    state: tauri::State<'_, Mutex<AppState>>,
) -> Result<InstallerDownloadPreview, String> {
    let options = fetch_game_version_options_logic(game_id.clone(), state)
        .await
        .map_err(|e| e.to_string())?;
    let option = options
        .iter()
        .find(|option| {
            option.version_id == version_id
                && option.platform == target_platform
                && option.installer_flow()
        })
        .ok_or("The selected installer is no longer available.")?;
    let version = companion_version(&game_id, &version_id).await?;
    let (base, existing, emulator_base) = {
        let db = borrow_db_checked();
        let apps = &db.applications;
        let selected =
            apps.resolve_install_directory(InstallLocationKind::Game, None, Some(&install_path))?;
        let existing = apps
            .installed_game_version
            .get(&game_id)
            .and_then(|installed| apps.resolve_install_path(installed).ok());
        let base = existing
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or(selected);
        let emulator_base = if option
            .required_content
            .iter()
            .any(|item| item.installed_path.is_none())
        {
            Some(apps.resolve_install_directory(
                InstallLocationKind::Emulator,
                None,
                emulator_path.as_deref(),
            )?)
        } else {
            None
        };
        (base, existing, emulator_base)
    };
    let package = existing.as_deref().unwrap_or(&base);
    let previous = existing
        .as_deref()
        .and_then(|path| DropData::read(path).ok())
        .and_then(|data| {
            if data.companion_only
                || data.game_id != game_id
                || data.target_platform != target_platform
            {
                None
            } else if data.game_version == version_id {
                data.previously_installed_version
            } else {
                Some(data.game_version)
            }
        });
    let main = DownloadInformation::fetch(&game_id, &version_id, false, previous.as_deref())
        .await
        .map_err(|e| e.to_string())?;
    let mut writes = vec![(
        package.to_path_buf(),
        main.required_space(package, &version_id, None)
            .map_err(|e| e.to_string())?,
    )];
    let mut companions = Vec::new();
    let mut counted_assets = HashSet::new();
    for asset in &version.installer_assets {
        let meta = DownloadableMetadata::new(
            game_id.clone(),
            asset.id.clone(),
            target_platform,
            DownloadType::InstallerAsset,
        );
        let (destination, ready, checkpoint) =
            tokio::task::block_in_place(|| preview_asset(&base, existing.as_deref(), &meta, asset))
                .map_err(|e| e.to_string())?;
        let info = DownloadInformation::fetch(&game_id, &asset.id, false, None)
            .await
            .map_err(|e| format!("{}: {e}", asset.name))?;
        // Old-style assets have separate directories even on a fresh install.
        let unique = asset.filesystem_key.is_none() || counted_assets.insert(destination.clone());
        if !ready && unique {
            let needed = info
                .required_space(&destination, &asset.id, checkpoint.as_ref())
                .map_err(|e| e.to_string())?;
            writes.push((destination, needed));
        }
        companions.push(CompanionPreview {
            name: asset.name.clone(),
            source: None,
            size: info.install_size(),
            status: if ready {
                LibraryInputStatus::Ready
            } else {
                LibraryInputStatus::DownloadNeeded
            },
        });
    }

    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for input in version
        .installer_library_inputs
        .into_iter()
        .filter(|input| input.game_id != game_id)
    {
        groups
            .entry((input.game_id.clone(), input.version_id.clone()))
            .or_default()
            .push(input);
    }
    for ((source, pinned), inputs) in groups {
        let info = DownloadInformation::fetch(&source, &pinned, true, None)
            .await
            .map_err(|e| format!("{}: {e}", inputs[0].game_name))?;
        let sizes = info
            .selected_lengths(&pinned, &inputs)
            .map_err(|e| e.to_string())?;
        let (existing, statuses) = {
            let db = borrow_db_checked();
            let apps = &db.applications;
            let existing = apps
                .installed_game_version
                .get(&source)
                .filter(|installed| installed.version == pinned)
                .and_then(|installed| apps.resolve_install_path(installed).ok());
            let statuses = inputs
                .iter()
                .map(|input| {
                    installed_library_input(&db, input)
                        .err()
                        .unwrap_or(LibraryInputStatus::Ready)
                })
                .collect::<Vec<_>>();
            (existing, statuses)
        };
        let checkpoint = existing
            .as_deref()
            .and_then(|path| DropData::read(path).ok())
            .filter(|data| data.game_id == source && data.game_version == pinned);
        let mut counted_files = HashSet::new();
        let mut needed = 0u64;
        for (input, status) in inputs.iter().zip(statuses) {
            let mut size = 0u64;
            for (name, length) in sizes
                .iter()
                .filter(|(name, _)| companion::matches(input, name))
            {
                size = size.saturating_add(*length);
                if matches!(
                    status,
                    LibraryInputStatus::DownloadNeeded | LibraryInputStatus::Missing
                ) && counted_files.insert(name)
                    && !checkpoint.as_ref().is_some_and(|data| {
                        data.companion_files
                            .has_file(&data.base_path, name, *length)
                    })
                {
                    needed = needed.saturating_add(*length);
                }
            }
            companions.push(CompanionPreview {
                name: input
                    .name
                    .clone()
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| {
                        if input.path.is_empty() {
                            "Game folder".into()
                        } else {
                            input.path.clone()
                        }
                    }),
                source: Some(format!("{} · {}", input.game_name, input.version_name)),
                size,
                status,
            });
        }
        if needed > 0 {
            let destination = match existing {
                Some(path) => path,
                None => borrow_db_checked().applications.resolve_install_directory(
                    InstallLocationKind::Game,
                    None,
                    None,
                )?,
            };
            writes.push((destination, needed));
        }
    }
    if let Some(base) = emulator_base {
        let mut counted = HashSet::new();
        for item in option
            .required_content
            .iter()
            .filter(|item| item.installed_path.is_none())
        {
            if counted.insert((&item.game_id, &item.version_id)) {
                let info = DownloadInformation::fetch(&item.game_id, &item.version_id, false, None)
                    .await
                    .map_err(|e| e.to_string())?;
                writes.push((
                    base.clone(),
                    info.required_space(&base, &item.version_id, None)
                        .map_err(|e| e.to_string())?,
                ));
            }
        }
    }
    let mounted = mounted_disks();
    let disks = summarize_space(writes, |dest| {
        disk_space(&mounted, dest).map_err(|e| e.to_string())
    });
    Ok(InstallerDownloadPreview {
        companions,
        disks: disks?,
    })
}

fn summarize_space(
    writes: Vec<(PathBuf, u64)>,
    mut lookup: impl FnMut(&Path) -> Result<(PathBuf, u64), String>,
) -> Result<Vec<DiskPreview>, String> {
    let mut disks = BTreeMap::new();
    for (destination, needed) in writes {
        let (mount, available) = lookup(&destination)?;
        let disk = disks.entry(mount.clone()).or_insert(DiskPreview {
            mount,
            required: 0,
            available,
        });
        disk.required = disk.required.saturating_add(needed);
        disk.available = disk.available.min(available);
    }
    Ok(disks.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_requirements_on_the_same_volume_and_checks_other_volumes_separately() {
        let writes = [("games", 8), ("games/companions", 4), ("emulators", 2)]
            .map(|(path, bytes)| (PathBuf::from(path), bytes))
            .into();
        let disks = summarize_space(writes, |path| {
            Ok(if path.starts_with("games") {
                ("drive-a".into(), 10)
            } else {
                ("drive-b".into(), 5)
            })
        })
        .unwrap();
        assert_eq!((disks[0].required, disks[0].available), (12, 10));
        assert_eq!((disks[1].required, disks[1].available), (2, 5));
    }
}
