//! Opt-in cleanup after setup, never during setup or before the game is located.
use std::{
    collections::HashSet,
    path::PathBuf,
    time::{Duration, SystemTime},
};

use database::{
    Database, DownloadType, DownloadableMetadata, GameDownloadStatus, borrow_db_checked,
    borrow_db_mut_checked,
    models::data::{InstalledGameType, InstallerLibraryInput},
};
use remote::{auth::authorization_header_for, utils::DROP_CLIENT_ASYNC};
use serde::Deserialize;
use tauri::{AppHandle, Emitter};

use super::{drop_data::DropData, installer_files};

fn same_build(a: &DownloadableMetadata, b: &DownloadableMetadata) -> bool {
    a == b && a.version == b.version && a.target_platform == b.target_platform
}

fn owns_payload(data: &DropData, meta: &DownloadableMetadata) -> bool {
    data.game_id == meta.id
        && data.game_version == meta.version
        && data.target_platform == meta.target_platform
}

fn cleanup_package(db: &Database, meta: &DownloadableMetadata) -> Option<DropData> {
    let apps = &db.applications;
    let version = apps.game_versions.get(&meta.version)?;
    if meta.download_type != DownloadType::Game
        || !apps
            .installed_game_version
            .get(&meta.id)
            .is_some_and(|installed| same_build(installed, meta))
        || !matches!(apps.game_statuses.get(&meta.id), Some(GameDownloadStatus::Installed {
            version_id, install_type: InstalledGameType::Installed, ..
        }) if version_id == &meta.version)
        || apps.transient_statuses.keys().any(|key| key.id == meta.id)
        || !version.locate_after_setup
    {
        return None;
    }
    let package = apps.resolve_install_path(meta).ok()?;
    let location = apps.installer_locations.get(&meta.id)?;
    let game_root = location.root.canonicalize().ok()?;
    let launcher = location.launcher.canonicalize().ok()?;
    let package_root = package.canonicalize().ok()?;
    let emulated = version
        .setups
        .iter()
        .any(|setup| setup.platform == meta.target_platform && setup.emulator.is_some());
    if location.platform != meta.target_platform
        || !game_root.is_dir()
        || !(launcher.is_file() || emulated && launcher.is_dir())
        || dunce::simplified(&game_root) != location.root
        || dunce::simplified(&launcher) != location.launcher
        || !launcher.starts_with(&game_root)
        || (game_root != package_root && package_root.starts_with(&game_root))
        || installer_files::is_installer_internal_path(&package_root, &game_root)
        || installer_files::is_installer_internal_path(&package_root, &launcher)
    {
        return None;
    }
    let data = DropData::read(&package).ok()?;
    (data.installer_cleanup_pending.is_some()
        && data.setup_completed == Some(true)
        && owns_payload(&data, meta))
    .then_some(data)
}

fn eligible_partial(db: &Database, input: &InstallerLibraryInput) -> Option<DownloadableMetadata> {
    let apps = &db.applications;
    let meta = apps.installed_game_version.get(&input.game_id)?;
    if meta.version != input.version_id
        || meta.download_type != DownloadType::Game
        || apps.local_games.contains_key(&input.game_id)
        || apps
            .transient_statuses
            .keys()
            .any(|key| key.id == input.game_id)
        || !matches!(apps.game_statuses.get(&input.game_id), Some(GameDownloadStatus::Installed {
            version_id, install_type: InstalledGameType::PartiallyInstalled { companion_only: true, .. }, ..
        }) if version_id == &input.version_id)
    {
        return None;
    }
    Some(meta.clone())
}

fn clean(db: &Database, meta: &DownloadableMetadata, setup: SystemTime, enabled: bool) -> bool {
    let Some(mut package) = cleanup_package(db, meta) else {
        return false;
    };
    if package.installer_cleanup_pending != Some(setup)
        || crate::library::validate_managed_directory(db, meta, &package.base_path).is_err()
    {
        return false;
    }
    // One cleanup per successful setup. Don't remove anything the user later
    // re-downloads, even if some paths were busy during this pass.
    package.installer_cleanup_pending = None;
    package.write();
    if !enabled
        || !DropData::read(&package.base_path)
            .is_ok_and(|data| data.installer_cleanup_pending.is_none())
    {
        return false;
    }
    let apps = &db.applications;
    let version = &apps.game_versions[&meta.version];
    // If a different queued install's metadata is not known yet, it might use
    // the same files. Preserve the files rather than guessing.
    if apps.transient_statuses.keys().any(|key| {
        key.download_type == DownloadType::InstallerAsset
            || (key.download_type == DownloadType::Game
                && !apps.game_versions.contains_key(&key.version))
    }) {
        return false;
    }
    let others: Vec<_> = apps
        .installed_game_version
        .values()
        .chain(apps.transient_statuses.keys())
        .filter(|other| other.id != meta.id)
        .filter_map(|other| apps.game_versions.get(&other.version))
        .collect();
    let protected: Vec<PathBuf> = apps
        .installer_locations
        .values()
        .flat_map(|location| [location.root.clone(), location.launcher.clone()])
        .chain(
            apps.local_games
                .values()
                .flat_map(|game| std::iter::once(game.root.clone()).chain(game.launcher.clone())),
        )
        .collect();
    let mut removed = false;
    for asset in &version.installer_assets {
        if asset.filesystem_key.is_some()
            && others.iter().any(|other| {
                other.installer_assets.iter().any(|used| {
                    used.filesystem_key == asset.filesystem_key
                        && used.target_path == asset.target_path
                })
            })
        {
            continue;
        }
        if installer_files::ready_asset(&package.base_path, &meta.id, asset).is_some() {
            let asset_meta = DownloadableMetadata::new(
                meta.id.clone(),
                asset.id.clone(),
                meta.target_platform,
                DownloadType::InstallerAsset,
            );
            removed |= installer_files::delete_asset(
                &package.base_path,
                &asset_meta,
                asset,
                protected.iter().cloned(),
            )
            .is_ok();
        }
    }
    let mut handled = HashSet::new();
    for input in &version.installer_library_inputs {
        if input.game_id == meta.id || !handled.insert((&input.game_id, &input.version_id)) {
            continue;
        }
        let Some(source) = eligible_partial(db, input) else {
            continue;
        };
        let Ok(root) = apps.resolve_install_path(&source) else {
            continue;
        };
        if crate::library::validate_managed_directory(db, &source, &root).is_err() {
            continue;
        }
        let Ok(canonical) = root.canonicalize() else {
            continue;
        };
        if protected
            .iter()
            .any(|path| installer_files::overlaps(&canonical, path))
        {
            continue;
        }
        let Ok(mut data) = DropData::read(&root) else {
            continue;
        };
        if !data.companion_only || data.emulator || !owns_payload(&data, &source) {
            continue;
        }
        let same_source = |item: &&InstallerLibraryInput| {
            item.game_id == source.id && item.version_id == source.version
        };
        let selected: Vec<_> = version
            .installer_library_inputs
            .iter()
            .filter(same_source)
            .collect();
        let retained: Vec<_> = others
            .iter()
            .flat_map(|other| &other.installer_library_inputs)
            .filter(same_source)
            .collect();
        if data.companion_files.prune(&root, &selected, &retained) {
            // A removed file can have contributed to more than one completed
            // chunk. Clearing the partial checkpoints prevents false reuse.
            data.set_contexts(&[]);
            data.write();
            removed = true;
        }
    }
    removed
}

#[derive(Deserialize)]
struct Policy {
    enabled: bool,
}

/// Consult the live policy so disabling it also protects older installed builds.
pub fn schedule(app: AppHandle, meta: DownloadableMetadata) {
    tauri::async_runtime::spawn(async move {
        let session = {
            let db = borrow_db_checked();
            if db.settings.force_offline {
                return;
            }
            cleanup_package(&db, &meta)
                .and_then(|data| data.installer_cleanup_pending)
                .zip(db.auth.clone())
                .map(|(setup, auth)| (db.base_url.clone(), setup, auth))
        };
        let Some((server, setup, auth)) = session else {
            return;
        };
        let (Ok(mut url), Ok(header)) = (
            url::Url::parse(&server).and_then(|url| url.join("/api/v1/client/game/")),
            authorization_header_for(Some(&auth)),
        ) else {
            return;
        };
        {
            let Ok(mut segments) = url.path_segments_mut() else {
                return;
            };
            segments.pop_if_empty().extend([
                meta.id.as_str(),
                "version",
                meta.version.as_str(),
                "companion-cleanup",
            ]);
        }
        let Ok(response) = DROP_CLIENT_ASYNC
            .get(url)
            .header("Authorization", header)
            .timeout(Duration::from_secs(5))
            .send()
            .await
        else {
            return;
        };
        let enabled = if response.status().as_u16() == 404 {
            false
        } else {
            let Ok(response) = response.error_for_status() else {
                return;
            };
            let Ok(policy) = response.json::<Policy>().await else {
                return;
            };
            policy.enabled
        };
        let game = meta.id.clone();
        let removed = tokio::task::spawn_blocking(move || {
            let db = borrow_db_mut_checked();
            if db.base_url != server
                || db.settings.force_offline
                || db
                    .auth
                    .as_ref()
                    .is_none_or(|current| current.client_id != auth.client_id)
            {
                return false;
            }
            clean(&db, &meta, setup, enabled)
        })
        .await
        .unwrap_or(false);
        if removed {
            let _ = app.emit("update_library", ());
            let _ = app.emit("installer_companions_cleaned", game);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use database::{
        ApplicationTransientStatus, GameVersion,
        models::data::{
            InstallerAsset, InstallerAssetCopyPath, InstallerLibraryInputKind, InstallerLocation,
        },
        platform::Platform,
    };
    use std::{fs, path::Path};

    struct Fixture {
        _temp: tempfile::TempDir,
        db: Database,
        installer: DownloadableMetadata,
        source: DownloadableMetadata,
        package: PathBuf,
        source_root: PathBuf,
        location: InstallerLocation,
        asset_root: PathBuf,
        setup: SystemTime,
    }

    fn meta(id: &str, version: &str) -> DownloadableMetadata {
        DownloadableMetadata::new(
            id.into(),
            version.into(),
            Platform::HOST,
            DownloadType::Game,
        )
    }

    fn record(
        db: &mut Database,
        meta: &DownloadableMetadata,
        root: &Path,
        kind: InstalledGameType,
    ) {
        db.applications.record_installation(
            meta,
            GameDownloadStatus::Installed {
                install_type: kind,
                version_id: meta.version.clone(),
                install_dir: root.to_string_lossy().into_owned(),
                update_available: true,
            },
        );
    }

    fn data(meta: &DownloadableMetadata, path: &Path) -> DropData {
        DropData::new(
            meta.id.clone(),
            meta.version.clone(),
            meta.target_platform,
            path.into(),
            Default::default(),
            None,
        )
    }

    impl Fixture {
        fn new() -> Self {
            let temp = tempfile::tempdir().unwrap();
            let root = dunce::canonicalize(temp.path()).unwrap();
            let mut db = Database::new(root.to_str().unwrap(), None, "cache".into());
            let installer = meta("installer", "setup-v1");
            let source = meta("source", "pinned");
            let package = root.join("package");
            let source_root = root.join("source");
            let game_root = root.join("game");
            let launcher = game_root.join("play.exe");
            for path in [&package, &source_root, &game_root] {
                fs::create_dir(path).unwrap();
            }
            fs::write(package.join("setup.exe"), b"setup").unwrap();
            fs::write(&launcher, b"game").unwrap();
            fs::write(source_root.join("game.nup"), b"rom").unwrap();
            fs::write(source_root.join("save.bin"), b"keep").unwrap();
            let pin = InstallerLibraryInput {
                name: None,
                game_id: source.id.clone(),
                version_id: source.version.clone(),
                game_name: "Source".into(),
                version_name: "Pinned".into(),
                kind: InstallerLibraryInputKind::File,
                path: "game.nup".into(),
            };
            let mut source_data = data(&source, &source_root);
            source_data.companion_only = true;
            source_data
                .companion_files
                .record(
                    &source_root,
                    std::slice::from_ref(&pin),
                    [(pin.path.clone(), 3)].into(),
                )
                .unwrap();
            source_data.write();
            record(
                &mut db,
                &source,
                &source_root,
                InstalledGameType::PartiallyInstalled {
                    configuration: Default::default(),
                    companion_only: true,
                },
            );
            record(&mut db, &installer, &package, InstalledGameType::Installed);
            let location = InstallerLocation {
                root: game_root,
                launcher,
                platform: Platform::HOST,
            };
            let setup = SystemTime::now();
            let mut checkpoint = data(&installer, &package);
            checkpoint.setup_completed = Some(true);
            checkpoint.installer_cleanup_pending = Some(setup);
            checkpoint.write();

            let asset = InstallerAsset {
                id: "installer-asset-00000000-0000-0000-0000-000000000001".into(),
                name: "ZIP folder".into(),
                target_path: "archive".into(),
                filesystem_key: Some("a".repeat(64)),
                copy_paths: ["one.bin", "two.bin"]
                    .into_iter()
                    .map(|file| InstallerAssetCopyPath {
                        name: file.into(),
                        path: file.into(),
                        kind: InstallerLibraryInputKind::File,
                    })
                    .collect(),
            };
            let asset_meta = DownloadableMetadata::new(
                installer.id.clone(),
                asset.id.clone(),
                Platform::HOST,
                DownloadType::InstallerAsset,
            );
            let (asset_root, owner) =
                installer_files::prepare_asset_root(&package, &asset_meta, &asset).unwrap();
            fs::create_dir(asset_root.join("archive")).unwrap();
            for name in ["one.bin", "two.bin", "keep.txt"] {
                fs::write(asset_root.join("archive").join(name), b"data").unwrap();
            }
            let mut asset_data = data(&owner, &asset_root);
            asset_data.installer_asset_files =
                Some([("archive/one.bin".into(), 4), ("archive/two.bin".into(), 4)].into());
            asset_data.write();
            db.applications.game_versions.insert(
                installer.version.clone(),
                GameVersion {
                    game_id: installer.id.clone(),
                    version_id: installer.version.clone(),
                    display_name: None,
                    version_path: String::new(),
                    only_setup: true,
                    locate_after_setup: true,
                    installer_companion_files: None,
                    installer_library_inputs: vec![pin],
                    installer_launch_path: None,
                    installer_assets: vec![asset],
                    version_index: 0,
                    delta: false,
                    user_configuration: Default::default(),
                    launches: vec![],
                    setups: vec![],
                },
            );
            Self {
                _temp: temp,
                db,
                installer,
                source,
                package,
                source_root,
                location,
                asset_root,
                setup,
            }
        }

        fn locate(&mut self) {
            self.db
                .applications
                .installer_locations
                .insert(self.installer.id.clone(), self.location.clone());
        }

        fn clean(&self, enabled: bool) -> bool {
            clean(&self.db, &self.installer, self.setup, enabled)
        }

        fn checkpoint(&self) -> DropData {
            DropData::read(&self.package).unwrap()
        }
    }

    #[test]
    fn waits_for_a_successful_current_setup_and_a_valid_locate() {
        let mut fixture = Fixture::new();
        assert!(!fixture.clean(true));
        assert_eq!(
            fixture.checkpoint().installer_cleanup_pending,
            Some(fixture.setup)
        );
        let valid = fixture.location.clone();
        fixture.location.launcher = fixture.location.root.clone();
        fixture.locate();
        assert!(!fixture.clean(true));
        fixture.location = valid;
        fixture.locate();
        assert!(!clean(
            &fixture.db,
            &fixture.installer,
            fixture.setup + Duration::from_secs(1),
            true
        ));
        let mut checkpoint = fixture.checkpoint();
        checkpoint.setup_completed = Some(false);
        checkpoint.write();
        assert!(!fixture.clean(true));
        checkpoint.setup_completed = Some(true);
        checkpoint.installer_cleanup_pending = None;
        checkpoint.write();
        assert!(!fixture.clean(true));
        assert!(fixture.source_root.join("game.nup").is_file());
    }

    #[test]
    fn disabled_policy_preserves_files_and_consumes_the_pending_run() {
        let mut fixture = Fixture::new();
        fixture.locate();
        assert!(!fixture.clean(false));
        assert!(fixture.checkpoint().installer_cleanup_pending.is_none());
        assert!(!fixture.clean(true));
        assert!(fixture.asset_root.join("archive/one.bin").is_file());
        assert!(fixture.source_root.join("game.nup").is_file());
    }

    #[test]
    fn cleanup_can_remove_separate_companions_when_game_uses_the_package_root() {
        let mut fixture = Fixture::new();
        fixture.location.root = fixture.package.clone();
        fixture.location.launcher = fixture.package.join("Play.exe");
        fs::write(&fixture.location.launcher, b"game").unwrap();
        fixture.locate();

        assert!(fixture.clean(true));
        assert!(!fixture.asset_root.join("archive/one.bin").exists());
        assert!(fixture.location.launcher.is_file());
        assert!(fixture.package.join("setup.exe").is_file());
    }

    #[test]
    fn removes_grouped_zip_and_exact_partial_files_without_touching_installer_or_game() {
        let mut fixture = Fixture::new();
        fixture.locate();
        assert!(fixture.clean(true));
        for file in [
            fixture.asset_root.join("archive/one.bin"),
            fixture.asset_root.join("archive/two.bin"),
            fixture.source_root.join("game.nup"),
        ] {
            assert!(!file.exists(), "{}", file.display());
        }
        for file in [
            fixture.package.join("setup.exe"),
            fixture.location.launcher.clone(),
            fixture.asset_root.join("archive/keep.txt"),
            fixture.source_root.join("save.bin"),
        ] {
            assert!(file.is_file(), "{}", file.display());
        }
        let version = &fixture.db.applications.game_versions[&fixture.installer.version];
        let asset = &version.installer_assets[0];
        let pin = &version.installer_library_inputs[0];
        assert!(
            installer_files::ready_asset(&fixture.package, &fixture.installer.id, asset).is_none()
        );
        assert!(
            !DropData::read(&fixture.source_root)
                .unwrap()
                .companion_files
                .contains(&fixture.source_root, pin)
        );
        // A retry can restore the same grouped download without a stale setup
        // completion deleting it again.
        for name in ["archive/one.bin", "archive/two.bin"] {
            fs::write(fixture.asset_root.join(name), b"data").unwrap();
        }
        assert!(
            installer_files::ready_asset(&fixture.package, &fixture.installer.id, asset).is_some()
        );
        assert!(!fixture.clean(true));
    }

    #[test]
    fn preserves_full_different_version_or_busy_library_installs() {
        for reason in ["full", "different version", "busy"] {
            let mut fixture = Fixture::new();
            fixture.locate();
            match reason {
                "full" => record(
                    &mut fixture.db,
                    &fixture.source,
                    &fixture.source_root,
                    InstalledGameType::Installed,
                ),
                "different version" => record(
                    &mut fixture.db,
                    &meta("source", "other"),
                    &fixture.source_root,
                    InstalledGameType::PartiallyInstalled {
                        configuration: Default::default(),
                        companion_only: true,
                    },
                ),
                _ => {
                    let mut version =
                        fixture.db.applications.game_versions[&fixture.installer.version].clone();
                    version.game_id = fixture.source.id.clone();
                    version.version_id = fixture.source.version.clone();
                    version.locate_after_setup = false;
                    version.installer_assets.clear();
                    version.installer_library_inputs.clear();
                    fixture
                        .db
                        .applications
                        .game_versions
                        .insert(fixture.source.version.clone(), version);
                    fixture.db.applications.transient_statuses.insert(
                        fixture.source.clone(),
                        ApplicationTransientStatus::Running {},
                    );
                }
            }
            assert!(
                fixture.clean(true),
                "the independent ZIP is still removable: {reason}"
            );
            assert!(fixture.source_root.join("game.nup").is_file(), "{reason}");
        }
    }

    #[test]
    fn preserves_companions_while_another_queued_install_has_unknown_metadata() {
        let mut fixture = Fixture::new();
        fixture.locate();
        let other = meta("other-installer", "unknown");
        fixture.db.applications.transient_statuses.insert(
            other.clone(),
            ApplicationTransientStatus::Queued {
                version_id: other.version,
            },
        );
        assert!(!fixture.clean(true));
        assert!(fixture.asset_root.join("archive/one.bin").is_file());
        assert!(fixture.source_root.join("game.nup").is_file());
    }

    #[test]
    fn preserves_zip_and_library_selections_used_by_another_installer() {
        let mut fixture = Fixture::new();
        fixture.locate();
        let other = meta("other-installer", "setup-v2");
        let mut version = fixture.db.applications.game_versions[&fixture.installer.version].clone();
        version.game_id = other.id.clone();
        version.version_id = other.version.clone();
        fixture
            .db
            .applications
            .game_versions
            .insert(other.version.clone(), version);
        fixture.db.applications.transient_statuses.insert(
            other.clone(),
            ApplicationTransientStatus::Queued {
                version_id: other.version,
            },
        );
        assert!(!fixture.clean(true));
        assert!(fixture.asset_root.join("archive/one.bin").is_file());
        assert!(fixture.source_root.join("game.nup").is_file());
    }
}
