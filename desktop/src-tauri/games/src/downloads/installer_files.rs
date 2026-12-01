use database::{
    DownloadableMetadata,
    install_records::INSTALLER_ASSET_DIR,
    models::data::{InstallerAsset, InstallerLibraryInputKind},
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use super::{
    drop_data::{DROPDATA_PATH, DropData},
    server_archive::{read_named_inventory, write_named_inventory},
};

const INVENTORY: &str = ".drop-installer-files";

fn asset_storage(
    package: &Path,
    meta: &DownloadableMetadata,
    asset: &InstallerAsset,
) -> io::Result<(PathBuf, DownloadableMetadata)> {
    let base = package
        .parent()
        .ok_or_else(|| io::Error::other("Missing install directory"))?;
    asset_location(base, Some(package), meta, asset)
}

fn asset_location(
    base: &Path,
    package: Option<&Path>,
    meta: &DownloadableMetadata,
    asset: &InstallerAsset,
) -> io::Result<(PathBuf, DownloadableMetadata)> {
    if let Some(key) = &asset.filesystem_key {
        if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(io::Error::other("Invalid filesystem companion key"));
        }
        let unit = format!(
            "{:x}",
            Sha256::digest(format!("{key}/{}", asset.target_path))
        );
        Ok((
            base.join(INSTALLER_ASSET_DIR).join(&unit),
            DownloadableMetadata::new(
                "filesystem-companion".into(),
                unit,
                database::platform::Platform::HOST,
                database::DownloadType::InstallerAsset,
            ),
        ))
    } else {
        Ok((
            asset_root(package.unwrap_or(base), &meta.version)?,
            meta.clone(),
        ))
    }
}

pub fn asset_root(package: &Path, id: &str) -> io::Result<PathBuf> {
    let suffix = id.strip_prefix("installer-asset-").unwrap_or("");
    if suffix.len() != 36
        || !suffix.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
    {
        return Err(io::Error::other("Invalid installer companion ID"));
    }
    Ok(package.join(INSTALLER_ASSET_DIR).join(id))
}

pub(super) fn prepare_asset_root(
    package: &Path,
    meta: &DownloadableMetadata,
    asset: &InstallerAsset,
) -> io::Result<(PathBuf, DownloadableMetadata)> {
    validate_root(package)?;
    let (root, meta) = asset_storage(package, meta, asset)?;
    let parent = root.parent().unwrap();
    if let Err(error) = fs::create_dir(parent)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    validate_root(parent)?;
    match fs::create_dir(&root) {
        Ok(()) => DropData::new(
            meta.id.clone(),
            meta.version.clone(),
            meta.target_platform,
            root.clone(),
            Default::default(),
            None,
        )
        .write(),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => validate_root(&root)?,
        Err(error) => return Err(error),
    }
    let data = DropData::read(&root)?;
    if data.game_id != meta.id
        || data.game_version != meta.version
        || data.target_platform != meta.target_platform
    {
        return Err(io::Error::other(
            "Companion folder belongs to a different download",
        ));
    }
    Ok((root, meta))
}

pub fn ready_asset(package: &Path, game: &str, asset: &InstallerAsset) -> Option<PathBuf> {
    asset_payload(package, game, asset).map(|(payload, _, _)| payload)
}

fn asset_payload(
    package: &Path,
    game: &str,
    asset: &InstallerAsset,
) -> Option<(PathBuf, PathBuf, DropData)> {
    validate_root(package).ok()?;
    let meta = DownloadableMetadata::new(
        game.into(),
        asset.id.clone(),
        database::platform::Platform::HOST,
        database::DownloadType::InstallerAsset,
    );
    let (root, meta) = asset_storage(package, &meta, asset).ok()?;
    let data = read_asset_inventory(&root, &meta.id, &meta.version)?;
    let payload = ready_payload(&data, &root, &asset.target_path)?;
    Some((payload, root, data))
}

/// Check the shared payload once, then resolve each requested item against its
/// completed inventory. A missing or unsafe alias never exposes a local path.
pub fn ready_asset_copy_paths(
    package: &Path,
    game: &str,
    asset: &InstallerAsset,
) -> Option<(PathBuf, Vec<Option<PathBuf>>)> {
    let (payload, root, data) = asset_payload(package, game, asset)?;
    let files = data.installer_asset_files.as_ref()?;
    let copy_paths = asset
        .copy_paths
        .iter()
        .map(|copy| {
            let name = if copy.path.is_empty() {
                if copy.kind != InstallerLibraryInputKind::Folder {
                    return None;
                }
                asset.target_path.clone()
            } else {
                if !database::install_records::valid_relative(Path::new(&copy.path)) {
                    return None;
                }
                format!("{}/{}", asset.target_path, copy.path)
            };
            let path = super::integrity::payload_path(&root, &name).ok()?;
            let present = match copy.kind {
                InstallerLibraryInputKind::File => files.contains_key(&name) && path.is_file(),
                InstallerLibraryInputKind::Folder => {
                    path.is_dir()
                        && files.keys().any(|file| {
                            file.strip_prefix(&name)
                                .is_some_and(|rest| rest.starts_with('/'))
                        })
                }
            };
            if !present {
                return None;
            }
            let path = path.canonicalize().ok()?;
            path.starts_with(&payload).then_some(path)
        })
        .collect();
    Some((payload, copy_paths))
}

/// Inspect the destination without creating a package or reserving a download.
pub fn preview_asset(
    base: &Path,
    package: Option<&Path>,
    meta: &DownloadableMetadata,
    asset: &InstallerAsset,
) -> io::Result<(PathBuf, bool, Option<DropData>)> {
    if package.is_none() && asset.filesystem_key.is_none() {
        return Ok((base.to_path_buf(), false, None));
    }
    let (root, owner) = asset_location(base, package, meta, asset)?;
    let data = validate_root(root.parent().unwrap())
        .and_then(|_| validate_root(&root))
        .and_then(|_| DropData::read(&root))
        .ok()
        .filter(|data| {
            data.game_id == owner.id
                && data.game_version == owner.version
                && data.target_platform == owner.target_platform
        });
    let ready = data
        .as_ref()
        .is_some_and(|data| ready_payload(data, &root, &asset.target_path).is_some());
    Ok((root, ready, data))
}

pub(super) fn ready_asset_payload(
    root: &Path,
    owner: &str,
    version: &str,
    target_path: &str,
) -> Option<PathBuf> {
    let data = read_asset_inventory(root, owner, version)?;
    ready_payload(&data, root, target_path)
}

fn read_asset_inventory(root: &Path, owner: &str, version: &str) -> Option<DropData> {
    validate_root(root.parent()?).ok()?;
    validate_root(root).ok()?;
    let data = DropData::read(root).ok()?;
    if data.game_id != owner || data.game_version != version {
        return None;
    }
    Some(data)
}

fn ready_payload(data: &DropData, root: &Path, target_path: &str) -> Option<PathBuf> {
    let files = data.installer_asset_files.as_ref()?;
    if files.is_empty()
        || !files.iter().all(|(name, length)| {
            super::integrity::payload_path(root, name)
                .and_then(fs::symlink_metadata)
                .is_ok_and(|info| info.is_file() && info.len() == *length)
        })
    {
        return None;
    }
    let target = super::integrity::payload_path(root, target_path).ok()?;
    target.canonicalize().ok()
}

pub fn delete_asset(
    package: &Path,
    meta: &DownloadableMetadata,
    asset: &InstallerAsset,
    protected: impl IntoIterator<Item = PathBuf>,
) -> io::Result<()> {
    validate_root(package)?;
    let (root, owner) = asset_storage(package, meta, asset)?;
    validate_root(root.parent().unwrap())?;
    validate_root(&root)?;
    let root = root.canonicalize()?;
    if protected.into_iter().any(|path| overlaps(&root, &path)) {
        return Err(io::Error::other(
            "This companion overlaps a registered game location and cannot be deleted.",
        ));
    }
    let data = DropData::read(&root)?;
    if data.game_id != owner.id
        || data.game_version != owner.version
        || data.target_platform != owner.target_platform
    {
        return Err(io::Error::other(
            "Companion folder belongs to a different download",
        ));
    }
    let files = data
        .installer_asset_files
        .ok_or_else(|| io::Error::other("No completed companion download to delete"))?;
    // Validate all paths before modifying any, and never remove files the user added.
    let paths = files
        .keys()
        .map(|name| super::integrity::payload_path(&root, name))
        .collect::<io::Result<Vec<_>>>()?;
    for path in paths {
        match fs::remove_file(&path) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
        for directory in path.ancestors().skip(1).take_while(|path| *path != root) {
            let _ = fs::remove_dir(directory); // Only empty managed subfolders.
        }
    }
    // Keep the completed inventory: the worker sees the missing payload and
    // resets its completed chunks before redownloading it.
    Ok(())
}

pub(super) fn overlaps(root: &Path, protected: &Path) -> bool {
    let canonical = protected.canonicalize();
    let protected = dunce::simplified(canonical.as_deref().unwrap_or(protected));
    let root = dunce::simplified(root);
    protected.starts_with(root) || root.starts_with(protected)
}

fn remove_assets(package: &Path, game: &str, installed_game: Option<&Path>) -> io::Result<()> {
    let dir = package.join(INSTALLER_ASSET_DIR);
    if validate_root(&dir).is_err() {
        return Ok(());
    }
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if asset_root(package, name).is_ok()
            && entry.file_type()?.is_dir()
            && !installed_game.is_some_and(|game| {
                overlaps(
                    &entry.path().canonicalize().unwrap_or_else(|_| entry.path()),
                    game,
                )
            })
            && DropData::read(&entry.path())
                .is_ok_and(|data| data.game_id == game && data.game_version == name)
        {
            fs::remove_dir_all(entry.path())?;
        }
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

pub fn has_inventory(root: &Path) -> bool {
    root.join(INVENTORY).symlink_metadata().is_ok()
}

/// Managed package internals are never candidates for a located game. The
/// package directory itself can still hold the game installed by setup.
pub fn is_installer_internal_path(package: &Path, path: &Path) -> bool {
    path.strip_prefix(package)
        .ok()
        .and_then(|relative| relative.components().next())
        .and_then(|part| part.as_os_str().to_str())
        .is_some_and(|part| {
            [
                INSTALLER_ASSET_DIR,
                droplet_types::ARCHIVE_CACHE_DIR,
                droplet_types::ARCHIVE_INVENTORY,
                ".drop-archive-files.tmp",
                INVENTORY,
                ".drop-installer-files.tmp",
                DROPDATA_PATH,
                ".dropdata.tmp",
            ]
            .iter()
            .any(|name| part.eq_ignore_ascii_case(name))
        })
}

fn validate_root(root: &Path) -> io::Result<()> {
    if !root.symlink_metadata()?.is_dir() {
        return Err(io::Error::other(
            "The installer folder is not a regular directory",
        ));
    }
    Ok(())
}

fn validate_names(files: impl Iterator<Item = impl AsRef<str>>) -> io::Result<()> {
    for file in files {
        let file = file.as_ref();
        if file.split(['/', '\\']).any(|part| {
            part.eq_ignore_ascii_case(INVENTORY) || part.eq_ignore_ascii_case(INSTALLER_ASSET_DIR)
        }) {
            return Err(io::Error::other(
                "Installer content uses a reserved Drop path",
            ));
        }
        super::extract::safe_relative(file)?;
    }
    Ok(())
}

/// List only declared files still present in the package. Older downloads have
/// only the installer inventory, so they use it as a fallback.
pub fn companion_files(
    root: &Path,
    id: &str,
    current: Option<&[String]>,
    legacy_executable: Option<&str>,
) -> io::Result<Vec<(String, std::path::PathBuf)>> {
    validate_root(root)?;
    let inventory = read_named_inventory(root, id, INVENTORY)?;
    let names = current.unwrap_or(&inventory);
    validate_names(names.iter())?;
    let root = fs::canonicalize(root)?;
    Ok(names
        .iter()
        .filter(|name| current.is_some() || Some(name.as_str()) != legacy_executable)
        .filter_map(|name| {
            let path = root.join(name);
            if !path.symlink_metadata().is_ok_and(|meta| meta.is_file()) {
                return None;
            }
            let path = fs::canonicalize(path).ok()?;
            (path.parent() == Some(root.as_path())).then(|| (name.clone(), path))
        })
        .collect())
}

pub(super) fn record<'a>(
    root: &Path,
    id: &str,
    files: impl IntoIterator<Item = &'a String>,
) -> io::Result<()> {
    validate_root(root)?;
    let mut all: BTreeSet<String> = read_named_inventory(root, id, INVENTORY)?
        .into_iter()
        .collect();
    all.extend(files.into_iter().cloned());
    validate_names(all.iter())?;
    write_named_inventory(root, id, all.into_iter().collect(), INVENTORY)
}

pub fn resolve_library_input(
    root: &Path,
    kind: InstallerLibraryInputKind,
    path: &str,
) -> Option<PathBuf> {
    validate_root(root).ok()?;
    let root = fs::canonicalize(root).ok()?;
    if path.is_empty() {
        return (kind == InstallerLibraryInputKind::Folder).then_some(root);
    }
    if path.len() > 4096
        || path.split('/').any(|part| {
            part.is_empty()
                || part.starts_with('.')
                || part.ends_with(['.', ' '])
                || part
                    .chars()
                    .any(|c| c.is_control() || "\\:<>\"|?*".contains(c))
        })
    {
        return None;
    }
    let relative = droplet_types::archive_relative_path(path).ok()?;
    let mut candidate = root.clone();
    for part in relative.components() {
        candidate.push(part);
        if candidate.symlink_metadata().ok()?.is_symlink() {
            return None;
        }
    }
    let target = fs::canonicalize(candidate).ok()?;
    if !target.starts_with(&root) || target == root {
        return None;
    }
    let matches = match kind {
        InstallerLibraryInputKind::File => target.is_file(),
        InstallerLibraryInputKind::Folder => target.is_dir(),
    };
    matches.then_some(target)
}

pub fn remove(root: &Path, id: &str, installed_game: Option<&Path>) -> io::Result<()> {
    validate_root(root)?;
    let canonical_root = dunce::canonicalize(root)?;
    let root = canonical_root.as_path();
    let installed_game = installed_game.map(|path| {
        dunce::canonicalize(path).unwrap_or_else(|_| dunce::simplified(path).to_path_buf())
    });
    let files = read_named_inventory(root, id, INVENTORY)?;
    validate_names(files.iter())?;
    let archive = super::server_archive::read_inventory(root, id)?;
    validate_names(archive.iter())?;
    remove_assets(root, id, installed_game.as_deref())?;
    // If the game lives in the package root itself, even inventoried payloads
    // may now be in use by the game. Keep them all in that case.
    let shared_root = installed_game
        .as_deref()
        .is_some_and(|game| root.starts_with(game));
    for name in files.iter().chain(&archive).filter(|_| !shared_root) {
        let payload = super::integrity::payload_path(root, name)?;
        if installed_game.as_deref().is_some_and(|game| payload.starts_with(game)) {
            continue;
        }
        match fs::remove_file(payload) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    super::server_archive::cleanup(root);
    for name in [DROPDATA_PATH, INVENTORY, droplet_types::ARCHIVE_INVENTORY] {
        match fs::remove_file(root.join(name)) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (),
            Err(error) => return Err(error),
        }
    }
    if shared_root {
        return Ok(());
    }
    // An installer may have left other files here. Never remove them.
    match fs::remove_dir(root) {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_companions_have_independent_queue_keys_and_cleanup() {
        let package = tempfile::tempdir().unwrap();
        let game = "fixture".to_owned();
        let files = [
            "installer-asset-07560332-cbb2-4f0b-a763-ebac9856ed00",
            "installer-asset-07560332-cbb2-4f0b-a763-ebac9856ed01",
        ];
        let metas = files.map(|id| {
            DownloadableMetadata::new(
                game.clone(),
                id.into(),
                database::platform::Platform::HOST,
                database::DownloadType::InstallerAsset,
            )
        });
        let jobs: std::collections::HashSet<_> = metas.iter().collect();
        assert_eq!(jobs.len(), 2);
        let asset = InstallerAsset {
            filesystem_key: None,
            copy_paths: vec![],
            id: files[0].into(),
            name: "test".into(),
            target_path: "roms/data.nup".into(),
        };
        let (first, _) = prepare_asset_root(package.path(), &metas[0], &asset).unwrap();
        let (second, _) = prepare_asset_root(package.path(), &metas[1], &asset).unwrap();
        fs::create_dir(first.join("roms")).unwrap();
        fs::write(first.join(&asset.target_path), b"rom").unwrap();
        assert!(ready_asset(package.path(), &game, &asset).is_none());
        let mut data = DropData::read(&first).unwrap();
        data.installer_asset_files = Some([(asset.target_path.clone(), 3)].into());
        data.write();
        assert_eq!(
            ready_asset(package.path(), &game, &asset),
            first.join(&asset.target_path).canonicalize().ok()
        );
        fs::create_dir(package.path().join("Installed Game")).unwrap();
        record(package.path(), &game, std::iter::empty()).unwrap();
        remove(package.path(), &game, None).unwrap();
        assert!(!first.exists() && !second.exists());
        assert!(package.path().join("Installed Game").is_dir());
    }

    #[test]
    fn reuses_an_installed_game_folder_or_the_exact_file_without_copying() {
        let file = InstallerLibraryInputKind::File;
        let folder = InstallerLibraryInputKind::Folder;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let rom = "roms/Game Name.z64";
        fs::create_dir(root.join("roms")).unwrap();
        fs::write(root.join(rom), b"fixture").unwrap();
        assert_eq!(
            resolve_library_input(root, file, rom),
            fs::canonicalize(root.join(rom)).ok()
        );
        assert_eq!(
            resolve_library_input(root, folder, "roms"),
            fs::canonicalize(root.join("roms")).ok()
        );
        assert_eq!(
            resolve_library_input(root, folder, ""),
            fs::canonicalize(root).ok()
        );
        assert!(resolve_library_input(root, file, "missing.z64").is_none());
        assert!(resolve_library_input(root, file, "roms").is_none());
        assert!(resolve_library_input(root, file, "roms/../.dropdata").is_none());
        #[cfg(unix)]
        {
            let outside = tempfile::NamedTempFile::new().unwrap();
            std::os::unix::fs::symlink(outside.path(), root.join("other.z64")).unwrap();
            assert!(resolve_library_input(root, file, "other.z64").is_none());
        }
    }

    #[test]
    fn lists_only_current_downloaded_companions_with_absolute_paths() {
        let package = tempfile::tempdir().unwrap();
        let root = package.path();
        for name in ["setup.exe", "game data.bin", "old.bin", "untracked.dat"] {
            fs::write(root.join(name), b"fixture").unwrap();
        }
        record(
            root,
            "game",
            &["setup.exe".into(), "old.bin".into(), "game data.bin".into()],
        )
        .unwrap();
        let files = companion_files(
            root,
            "game",
            Some(&["game data.bin".into(), "missing.bin".into()]),
            None,
        )
        .unwrap();
        assert_eq!(
            files,
            vec![(
                "game data.bin".into(),
                fs::canonicalize(root.join("game data.bin")).unwrap()
            )]
        );
        let legacy = companion_files(root, "game", None, Some("setup.exe")).unwrap();
        assert_eq!(
            legacy.into_iter().map(|(name, _)| name).collect::<Vec<_>>(),
            ["game data.bin", "old.bin"]
        );
        assert!(companion_files(root, "game", Some(&["../outside".into()]), None).is_err());
        assert!(companion_files(root, "other", None, None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn does_not_return_a_companion_replaced_by_a_symlink() {
        let package = tempfile::tempdir().unwrap();
        let external = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(external.path(), package.path().join("data.bin")).unwrap();
        assert!(
            companion_files(package.path(), "game", Some(&["data.bin".into()]), None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn removes_only_downloaded_files_and_tracks_files_across_package_updates() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("package");
        fs::create_dir(&package).unwrap();
        fs::create_dir(package.join("installed game")).unwrap();
        fs::write(package.join("installed game/play.exe"), b"game").unwrap();
        for name in [
            "setup v1.exe",
            "setup.exe",
            "data.bin",
            "user.txt",
            DROPDATA_PATH,
        ] {
            fs::write(package.join(name), b"fixture").unwrap();
        }
        record(&package, "game", &["setup v1.exe".into()]).unwrap();
        record(&package, "game", &["setup.exe".into(), "data.bin".into()]).unwrap();
        assert!(remove(&package, "other game", None).is_err());
        assert!(package.join("setup.exe").exists());
        remove(&package, "game", None).unwrap();
        assert_eq!(fs::read_dir(&package).unwrap().count(), 2);
        assert!(package.join("installed game/play.exe").is_file());
        assert!(package.join("user.txt").is_file());
    }

    #[test]
    fn retry_reuses_completed_chunks_without_exposing_a_partial_folder() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("installer");
        fs::create_dir(&package).unwrap();
        let asset = InstallerAsset {
            id: "asset".into(),
            name: "CUSA03173".into(),
            target_path: "CUSA03173".into(),
            filesystem_key: Some("b".repeat(64)),
            copy_paths: vec![],
        };
        let meta = DownloadableMetadata::new(
            "installer".into(),
            asset.id.clone(),
            database::platform::Platform::HOST,
            database::DownloadType::InstallerAsset,
        );
        let (root, _) = prepare_asset_root(&package, &meta, &asset).unwrap();
        fs::create_dir(root.join(&asset.target_path)).unwrap();
        fs::write(root.join("CUSA03173/finished.bin"), b"done").unwrap();
        let data = DropData::read(&root).unwrap();
        data.set_context("completed-chunk".into(), true);
        data.write();
        assert!(ready_asset(&package, "installer", &asset).is_none());

        let retry = super::super::download_agent::GameDownloadAgent::new_installer_asset(
            meta,
            &package,
            &asset,
            tokio::sync::mpsc::channel(4).0,
            std::sync::Arc::new(download_manager::depot_manager::DepotManager::new()),
        )
        .unwrap();
        assert_eq!(retry.dropdata.base_path, root);
        assert_eq!(
            retry.dropdata.get_contexts().get("completed-chunk"),
            Some(&true)
        );
        assert!(
            !retry
                .dropdata
                .get_contexts()
                .contains_key("unfinished-chunk")
        );
        let mut data = DropData::read(&root).unwrap();
        data.installer_asset_files = Some([("CUSA03173/finished.bin".into(), 4)].into());
        data.write();
        assert_eq!(
            ready_asset(&package, "installer", &asset),
            Some(root.join("CUSA03173").canonicalize().unwrap())
        );
    }

    #[test]
    fn zip_copy_paths_share_a_checked_inventory_and_never_expose_untracked_files() {
        use database::models::data::InstallerAssetCopyPath;

        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("package");
        fs::create_dir(&package).unwrap();
        let mut asset = InstallerAsset {
            id: "zip-group".into(),
            name: "Bundle".into(),
            target_path: "Bundle".into(),
            filesystem_key: Some("b".repeat(64)),
            copy_paths: vec![],
        };
        let meta = DownloadableMetadata::new("installer".into(), asset.id.clone(), database::platform::Platform::HOST, database::DownloadType::InstallerAsset);
        let (root, _) = prepare_asset_root(&package, &meta, &asset).unwrap();
        let payload = root.join("Bundle");
        fs::create_dir_all(payload.join("nested")).unwrap();
        fs::write(payload.join("game.bin"), b"test").unwrap();
        fs::write(payload.join("nested/metadata.bin"), b"meta").unwrap();
        fs::write(payload.join("untracked.bin"), b"user").unwrap();
        assert!(ready_asset_copy_paths(&package, "installer", &asset).is_none());
        let mut inventory = DropData::read(&root).unwrap();
        inventory.installer_asset_files = Some([("Bundle/game.bin".into(), 4), ("Bundle/nested/metadata.bin".into(), 4)].into());
        inventory.write();
        assert_eq!(ready_asset_copy_paths(&package, "installer", &asset), Some((payload.canonicalize().unwrap(), vec![])));
        asset.copy_paths = ["game.bin", "nested/metadata.bin", "untracked.bin", "../escape"].into_iter().map(|path| InstallerAssetCopyPath {
            name: path.into(), path: path.into(), kind: InstallerLibraryInputKind::File,
        }).collect();
        let (ready, paths) = ready_asset_copy_paths(&package, "installer", &asset).unwrap();
        assert_eq!(paths, [Some(ready.join("game.bin")), Some(ready.join("nested/metadata.bin")), None, None]);
        delete_asset(&package, &meta, &asset, std::iter::empty()).unwrap();
        assert!(ready_asset_copy_paths(&package, "installer", &asset).is_none());
        assert!(payload.join("untracked.bin").is_file());
    }

    #[test]
    fn filesystem_companion_is_reused_by_another_installer_and_survives_removal() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("first");
        let second = temp.path().join("second");
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();
        let asset = InstallerAsset {
            id: "asset1".into(),
            name: "Game".into(),
            target_path: "Game".into(),
            filesystem_key: Some("a".repeat(64)),
            copy_paths: vec![],
        };
        let metadata = DownloadableMetadata::new(
            "first".into(),
            asset.id.clone(),
            database::platform::Platform::HOST,
            database::DownloadType::InstallerAsset,
        );
        let (root, _) = prepare_asset_root(&first, &metadata, &asset).unwrap();
        fs::create_dir(root.join("Game")).unwrap();
        fs::write(root.join("Game/eboot.bin"), b"boot").unwrap();
        let mut data = DropData::read(&root).unwrap();
        data.installer_asset_files = Some([("Game/eboot.bin".into(), 4)].into());
        data.write();
        let first_path = ready_asset(&first, "first", &asset).unwrap();
        let (planned, reused_before_install, _) =
            preview_asset(temp.path(), None, &metadata, &asset).unwrap();
        assert_eq!(planned, root);
        assert!(reused_before_install);
        let second_asset = InstallerAsset {
            id: "asset2".into(),
            ..asset
        };
        assert_eq!(
            ready_asset(&second, "second", &second_asset),
            Some(first_path.clone())
        );
        remove(&first, "first", None).unwrap();
        assert!(first_path.is_dir());
    }

    #[test]
    fn deleting_one_companion_preserves_other_files_and_allows_a_fresh_retry() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("installer");
        fs::create_dir(&package).unwrap();
        fs::write(package.join("setup.exe"), b"setup").unwrap();
        let asset = InstallerAsset {
            id: "managed".into(),
            name: "Game".into(),
            target_path: "Game".into(),
            filesystem_key: Some("a".repeat(64)),
            copy_paths: vec![],
        };
        let meta = DownloadableMetadata::new(
            "installer".into(),
            asset.id.clone(),
            database::platform::Platform::HOST,
            database::DownloadType::InstallerAsset,
        );
        let (root, _) = prepare_asset_root(&package, &meta, &asset).unwrap();
        fs::create_dir_all(root.join("Game/sub")).unwrap();
        fs::write(root.join("Game/boot.bin"), b"boot").unwrap();
        fs::write(root.join("Game/sub/data.bin"), b"data").unwrap();
        fs::write(root.join("Game/save.txt"), b"save").unwrap();
        let mut data = DropData::read(&root).unwrap();
        data.installer_asset_files =
            Some([("Game/boot.bin".into(), 4), ("Game/sub/data.bin".into(), 4)].into());
        data.set_context("complete".into(), true);
        data.write();

        assert!(delete_asset(&package, &meta, &asset, [root.join("Game")]).is_err());
        assert!(ready_asset(&package, &meta.id, &asset).is_some());
        delete_asset(&package, &meta, &asset, []).unwrap();
        assert!(ready_asset(&package, &meta.id, &asset).is_none());
        assert!(!root.join("Game/boot.bin").exists());
        assert!(!root.join("Game/sub").exists());
        assert!(root.join("Game/save.txt").is_file());
        assert!(package.join("setup.exe").is_file());
        let retry = super::super::download_agent::GameDownloadAgent::new_installer_asset(
            meta,
            &package,
            &asset,
            tokio::sync::mpsc::channel(4).0,
            std::sync::Arc::new(download_manager::depot_manager::DepotManager::new()),
        )
        .unwrap();
        assert!(retry.dropdata.get_contexts().is_empty());
    }

    #[test]
    fn removes_extracted_release_files_but_leaves_the_located_game() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let game = root.join("release/game");
        fs::create_dir_all(&game).unwrap();
        fs::write(root.join("release/setup.exe"), b"setup").unwrap();
        fs::write(game.join("play.exe"), b"game").unwrap();
        super::super::server_archive::write_inventory(
            root,
            "test",
            vec!["release/setup.exe".into(), "release/game/play.exe".into()],
        )
        .unwrap();
        remove(root, "test", Some(&game)).unwrap();
        assert!(!root.join("release/setup.exe").exists());
        assert!(game.join("play.exe").is_file());
    }

    #[test]
    fn removing_a_registration_for_a_shared_root_keeps_all_colocated_payloads() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for name in ["setup.exe", "game.dll", "play.exe", "save.dat"] {
            fs::write(root.join(name), name).unwrap();
        }
        record(root, "test", &["setup.exe".into(), "game.dll".into()]).unwrap();
        super::super::server_archive::write_inventory(root, "test", vec!["play.exe".into()])
            .unwrap();
        remove(root, "test", Some(&root.join("."))).unwrap();
        for name in ["setup.exe", "game.dll", "play.exe", "save.dat"] {
            assert_eq!(fs::read(root.join(name)).unwrap(), name.as_bytes());
        }
        assert!(!has_inventory(root));
    }
}
