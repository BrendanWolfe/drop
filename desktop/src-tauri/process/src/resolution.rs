//! Side-effect-free command/template and working-directory resolution shared
//! with the normal launcher. Steam adds strict checks; it never guesses an exe.
use crate::{
    ParsedCommand, error::ProcessError, format::DropFormatArgs, process_handlers::WindowsLauncher,
    process_manager::ProcessHandler,
};
use database::{
    Database, DownloadableMetadata, GameDownloadStatus, GameVersion,
    models::data::{InstalledGameType, InstallerLocation},
    platform::Platform,
};
use dynfmt::Format;
use std::path::{Path, PathBuf};

pub struct ResolvedCommand {
    pub command: ParsedCommand,
    pub working_directory: PathBuf,
}

pub fn installer_game_folder(root: &Path, package: &Path) -> Result<PathBuf, String> {
    let root = dunce::canonicalize(root).map_err(|_| "Choose an existing game folder.")?;
    let package = dunce::canonicalize(package).map_err(|_| "The installer folder is missing.")?;
    // The package owns only its top-level files; some installers create a game
    // subfolder right beside setup.exe. Never treat the package itself (or one
    // of its ancestors) as the installed game.
    if !root.is_dir()
        || package.starts_with(&root)
        || root.starts_with(package.join(database::install_records::INSTALLER_ASSET_DIR))
    {
        return Err(
            "Choose the installed game's folder, not the installer download folder itself.".into(),
        );
    }
    Ok(root)
}

pub fn installer_location(
    root: &Path,
    launcher: &Path,
    package: &Path,
    platform: Platform,
    emulated: bool,
) -> Result<InstallerLocation, String> {
    let root = installer_game_folder(root, package)?;
    let launcher = dunce::canonicalize(launcher).map_err(|_| "Choose an existing launch file.")?;
    if (!launcher.is_file() && !(emulated && launcher.is_dir())) || !launcher.starts_with(&root) {
        return Err("Choose a launch file inside the game folder.".into());
    }
    Ok(InstallerLocation {
        root,
        launcher,
        platform,
    })
}

/// A configured hint is relative to the package. Only auto-locate a game in a
/// distinct child folder, never the package root, a companion, or a symlink
/// that would lead out of that child folder.
pub fn hinted_installer_location(
    package: &Path,
    hint: &str,
    platform: Platform,
    emulated: bool,
) -> Option<InstallerLocation> {
    let relative = Path::new(hint);
    if !database::install_records::valid_relative(relative) || relative.components().count() < 2 {
        return None;
    }
    let package = dunce::canonicalize(package).ok()?;
    let root = package.join(relative.components().next()?.as_os_str());
    if dunce::canonicalize(&root).ok()? != root {
        return None;
    }
    let launcher = package.join(relative);
    let location = installer_location(&root, &launcher, &package, platform, emulated).ok()?;
    if location.launcher != launcher {
        return None;
    }
    if !emulated {
        ParsedCommand::for_file(&launcher, "", platform).ok()?;
    }
    Some(location)
}

pub fn located_installer_game(
    db: &Database,
    meta: &DownloadableMetadata,
) -> Option<InstallerLocation> {
    let location = db.applications.installer_locations.get(&meta.id)?;
    if location.platform != meta.target_platform {
        return None;
    }
    let package = db.applications.resolve_install_path(meta).ok()?;
    installer_location(
        &location.root,
        &location.launcher,
        &package,
        location.platform,
        db.applications
            .game_versions
            .get(&meta.version)?
            .setups
            .iter()
            .any(|setup| setup.platform == meta.target_platform && setup.emulator.is_some()),
    )
    .ok()
    .filter(|current| current.root == location.root && current.launcher == location.launcher)
}

pub fn ensure_installer_location(
    db: &mut Database,
    meta: &DownloadableMetadata,
) -> Option<InstallerLocation> {
    if db.applications.installer_locations.contains_key(&meta.id) {
        return located_installer_game(db, meta);
    }
    if db.applications.transient_statuses.contains_key(meta) {
        return None;
    }
    let package = db.applications.resolve_install_path(meta).ok()?;
    let version = db.applications.game_versions.get(&meta.version)?;
    let emulated = version
        .setups
        .iter()
        .any(|setup| setup.platform == meta.target_platform && setup.emulator.is_some());
    let location = hinted_installer_location(
        &package,
        version.installer_launch_path.as_deref()?,
        meta.target_platform,
        emulated,
    )?;
    db.applications
        .installer_locations
        .insert(meta.id.clone(), location.clone());
    Some(location)
}

#[cfg(test)]
mod installer_tests {
    use super::*;

    #[test]
    fn resolves_only_the_configured_nested_installer_launcher() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("package");
        let root = package.join("My Game");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/Play.exe"), b"launcher").unwrap();
        std::fs::write(package.join("Setup.exe"), b"setup").unwrap();
        let hint = |name| hinted_installer_location(&package, name, Platform::Windows, false);
        let location = hint("My Game/bin/Play.exe").unwrap();
        assert_eq!(location.root, dunce::canonicalize(&root).unwrap());
        assert!(hint("Setup.exe").is_none());
        assert!(hint("My Game/bin/missing.exe").is_none());
        assert!(hint("My Game/../Setup.exe").is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, package.join("Link")).unwrap();
            assert!(hint("Link/bin/Play.exe").is_none());
        }
    }

    #[test]
    fn locate_accepts_a_nested_launcher_and_rejects_package_or_outside_files() {
        let temp = tempfile::tempdir().unwrap();
        let package = temp.path().join("download");
        let root = temp.path().join("installed");
        let launcher = root.join("bin/play.exe");
        let installer = package.join("setup.exe");
        std::fs::create_dir(&package).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(&launcher, b"game").unwrap();
        std::fs::write(&installer, b"setup").unwrap();

        assert!(installer_location(&root, &launcher, &package, Platform::Windows, false).is_ok());
        assert!(installer_location(&root, &installer, &package, Platform::Windows, false).is_err());
        assert!(
            installer_location(&package, &installer, &package, Platform::Windows, false).is_err()
        );
        assert!(
            installer_location(temp.path(), &launcher, &package, Platform::Windows, false).is_err()
        );
        assert!(installer_location(&root, &root, &package, Platform::Windows, true).is_ok());
        assert!(installer_location(&root, &root, &package, Platform::Windows, false).is_err());

        let nested = package.join("My Game");
        std::fs::create_dir(&nested).unwrap();
        let nested_launcher = nested.join("play.exe");
        std::fs::write(&nested_launcher, b"game").unwrap();
        assert!(
            installer_location(
                &nested,
                &nested_launcher,
                &package,
                Platform::Windows,
                false
            )
            .is_ok()
        );
        assert!(
            installer_location(&nested, &installer, &package, Platform::Windows, false).is_err()
        );
    }
}

pub fn finish_command(
    target: String,
    install_dir: &String,
    version: &GameVersion,
    local_directory: Option<&Path>,
) -> Result<ResolvedCommand, ProcessError> {
    let mut parsed = ParsedCommand::parse(target.clone())?;
    let executable = parsed.command.clone();
    parsed.make_absolute(install_dir.into());
    let format_args = DropFormatArgs::new(target, install_dir, &executable, parsed.command, None);
    let target = dynfmt::SimpleCurlyFormat
        .format(&version.user_configuration.launch_template, &format_args)
        .map_err(|e| ProcessError::FormatError(e.to_string()))?
        .to_string();
    let target = if local_directory.is_some() {
        target
    } else {
        dynfmt::SimpleCurlyFormat
            .format(&target, format_args)
            .map_err(|e| ProcessError::FormatError(e.to_string()))?
            .to_string()
    };
    let mut command = ParsedCommand::parse(target)?;
    let install = PathBuf::from(install_dir);
    command.make_command_absolute_if_local(&install);
    let working_directory = local_directory.map(Path::to_path_buf).unwrap_or_else(|| {
        let path = Path::new(&command.command);
        match path.parent() {
            Some(parent)
                if path.is_absolute() && parent.starts_with(&install) && parent != install =>
            {
                parent.to_path_buf()
            }
            _ => install,
        }
    });
    Ok(ResolvedCommand {
        command,
        working_directory,
    })
}

pub struct SteamLaunch {
    pub resolved: ResolvedCommand,
    pub launch_id: String,
    pub launch_name: String,
    pub configuration: String,
}

pub fn resolve_steam(
    db: &Database,
    id: &str,
    launch_id: Option<&str>,
    host: Platform,
) -> Result<SteamLaunch, String> {
    if host != Platform::Windows {
        return Err("Steam integration is available on Windows only.".into());
    }
    if db
        .applications
        .transient_statuses
        .keys()
        .any(|meta| meta.id == id)
    {
        return Err("Stop the game or wait for its download/update to finish first.".into());
    }
    let Some(GameDownloadStatus::Installed {
        install_type: InstalledGameType::Installed,
        version_id,
        ..
    }) = db.applications.game_statuses.get(id)
    else {
        return Err("This game must be fully installed with setup complete.".into());
    };
    let meta = db
        .applications
        .installed_game_version
        .get(id)
        .ok_or("Game is not installed.")?;
    let resolved_install_dir = db
        .applications
        .resolve_install_path(meta)?
        .to_string_lossy()
        .into_owned();
    let install_dir = &resolved_install_dir;
    if meta.target_platform != Platform::Windows {
        return Err("Steam shortcuts require a Windows game.".into());
    }
    let version = db
        .applications
        .game_versions
        .get(version_id)
        .ok_or("Installed launch configuration is missing.")?;
    let options = version
        .launches
        .iter()
        .filter(|launch| launch.platform == Platform::Windows)
        .collect::<Vec<_>>();
    let launch = match launch_id {
        Some(id) => options.iter().find(|launch| launch.launch_id == id).copied().ok_or("The selected launch option no longer exists. Select another option and update the shortcut.")?,
        None if options.len() == 1 => options[0],
        _ => return Err("Choose a launch option for the Steam shortcut.".into()),
    };
    if launch.emulator.is_some() {
        return Err("This game requires an emulator/dependency launch configuration, which direct Steam shortcuts do not support.".into());
    }
    let config = &version.user_configuration;
    if !matches!(
        config.override_handler.as_deref(),
        None | Some("windows-auto" | "windows-direct")
    ) || config.override_proton_path.is_some()
    {
        return Err("This game uses a wrapper or compatibility handler. Direct Steam shortcuts cannot represent it.".into());
    }
    // Appending arguments and Drop placeholders can be represented; prepending
    // a command/wrapper, or replacing the command, cannot be exported faithfully.
    if !config.launch_template.starts_with("{}")
        || config.launch_template.matches("{}").count() != 1
    {
        return Err("This custom launch template uses a wrapper or replaces the executable. Direct Steam shortcuts are not supported.".into());
    }
    let parsed = ParsedCommand::parse(launch.command.clone()).map_err(|e| e.to_string())?;
    if !parsed.env.is_empty() {
        return Err(
            "Custom environment variables cannot be represented by a direct Steam shortcut.".into(),
        );
    }
    if !crate::process_handlers::steam_executable_supported(Path::new(&parsed.command)) {
        return Err("This game requires a launch script or a non-.exe launcher. Direct Steam shortcuts are not supported for this configuration yet.".into());
    }
    let target = WindowsLauncher
        .create_launch_process(meta, parsed.reconstruct(), version, install_dir, db)
        .map_err(|e| e.to_string())?;
    let local = db
        .applications
        .local_games
        .get(id)
        .map(|local| local.working_directory.as_path());
    let resolved =
        finish_command(target, install_dir, version, local).map_err(|e| e.to_string())?;
    if !resolved.command.env.is_empty() {
        return Err("Custom environment variables are not supported.".into());
    }
    if !crate::process_handlers::steam_executable_supported(Path::new(&resolved.command.command))
        || resolved
            .command
            .args
            .iter()
            .any(|arg| arg.to_ascii_lowercase().contains("%command%"))
    {
        return Err("This launch requires an interpreter, wrapper, or Steam command substitution and cannot be exported directly.".into());
    }
    if !Path::new(&resolved.command.command).is_absolute()
        || !Path::new(&resolved.command.command).is_file()
    {
        return Err(
            "The configured executable does not exist. Repair or update the game first.".into(),
        );
    }
    if !resolved.working_directory.is_absolute() || !resolved.working_directory.is_dir() {
        return Err("The configured working directory does not exist.".into());
    }
    if resolved.command.command.contains('"')
        || resolved.command.command.contains('\0')
        || resolved.working_directory.to_string_lossy().contains('\0')
    {
        return Err("Invalid executable or working-directory path.".into());
    }
    Ok(SteamLaunch {
        resolved,
        launch_id: launch.launch_id.clone(),
        launch_name: launch.name.clone(),
        configuration: format!(
            "{:?}",
            (
                &config.launch_template,
                &config.override_handler,
                &config.override_proton_path
            )
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Database) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("A Game");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let exe = root.join("bin/play.exe");
        std::fs::write(&exe, b"fixture").unwrap();
        let mut db = Database::new(&root, None, dir.path().join("cache"));
        let command = ParsedCommand {
            env: vec![],
            command: exe.to_string_lossy().into_owned(),
            args: vec!["Player One".into(), "日本語".into()],
        }
        .reconstruct();
        games::local::register(
            &mut db,
            database::models::data::LocalGame {
                id: "local-test".into(),
                name: "A Game".into(),
                root: root.clone(),
                launcher: Some(exe),
                arguments: "'Player One' 日本語".into(),
                working_directory: root,
                platform: Platform::Windows,
                playtime_seconds: 0,
                archive: None,
            },
            Some(command),
        );
        (dir, db)
    }
    fn resolve(db: &Database) -> Result<SteamLaunch, String> {
        resolve_steam(db, "local-test", Some("local-test"), Platform::Windows)
    }
    #[test]
    fn shares_nested_working_directory_rules_and_local_overrides() {
        let (_dir, mut db) = fixture();
        let local = resolve(&db).unwrap();
        assert_eq!(
            local.resolved.working_directory,
            db.applications.local_games["local-test"].root
        );
        assert_eq!(local.resolved.command.args, ["Player One", "日本語"]);
        db.applications.local_games.remove("local-test");
        let server = resolve(&db).unwrap();
        assert_eq!(
            server.resolved.working_directory,
            Path::new(&server.resolved.command.command)
                .parent()
                .unwrap()
        );
    }
    #[test]
    fn resolves_relative_exe_and_supported_template_arguments() {
        let (_dir, mut db) = fixture();
        db.applications.local_games.remove("local-test");
        let version = db.applications.game_versions.get_mut("local-test").unwrap();
        version.launches[0].command = "bin/play.exe --fullscreen".into();
        version.user_configuration.launch_template = "{} --name 'Player One'".into();
        let launch = resolve(&db).unwrap();
        assert!(Path::new(&launch.resolved.command.command).is_absolute());
        assert_eq!(
            launch.resolved.command.args,
            ["--fullscreen", "--name", "Player One"]
        );
    }
    #[test]
    fn refuses_scripts_wrappers_env_emulators_missing_files_and_wrong_platform() {
        let (_dir, db) = fixture();
        assert!(resolve_steam(&db, "local-test", None, Platform::Linux).is_err());
        for command in ["run.bat", "powershell.exe run.ps1", "A=one bin/play.exe"] {
            let mut db = db.clone();
            db.applications
                .game_versions
                .get_mut("local-test")
                .unwrap()
                .launches[0]
                .command = command.into();
            assert!(resolve(&db).is_err(), "{command}");
        }
        for template in ["wrapper {}", "{exe}", "{} {}"] {
            let mut db = db.clone();
            db.applications
                .game_versions
                .get_mut("local-test")
                .unwrap()
                .user_configuration
                .launch_template = template.into();
            assert!(resolve(&db).is_err());
        }
        let mut wrapped = db.clone();
        wrapped
            .applications
            .game_versions
            .get_mut("local-test")
            .unwrap()
            .user_configuration
            .override_handler = Some("windows-cmd".into());
        assert!(resolve(&wrapped).is_err());
        let mut emulator = db.clone();
        emulator
            .applications
            .game_versions
            .get_mut("local-test")
            .unwrap()
            .launches[0]
            .emulator = Some(database::models::data::LaunchConfigurationEmulator {
            launch_id: "emu".into(),
            game_id: "emu".into(),
            version_id: "emu".into(),
        });
        assert!(resolve(&emulator).is_err());
        let mut setup = db.clone();
        if let Some(GameDownloadStatus::Installed { install_type, .. }) =
            setup.applications.game_statuses.get_mut("local-test")
        {
            *install_type = InstalledGameType::SetupRequired;
        }
        assert!(resolve(&setup).is_err());
        let mut missing = db.clone();
        missing
            .applications
            .game_versions
            .get_mut("local-test")
            .unwrap()
            .launches[0]
            .command = "does-not-exist.exe".into();
        assert!(resolve(&missing).is_err());
        let mut wrong = db.clone();
        wrong
            .applications
            .installed_game_version
            .get_mut("local-test")
            .unwrap()
            .target_platform = Platform::Linux;
        assert!(resolve(&wrong).is_err());
    }
    #[test]
    fn requires_explicit_option_and_preserves_local_braces() {
        let (_dir, mut db) = fixture();
        let mut extra = db.applications.game_versions["local-test"].launches[0].clone();
        extra.launch_id = "alternate".into();
        db.applications
            .game_versions
            .get_mut("local-test")
            .unwrap()
            .launches
            .push(extra);
        assert!(resolve_steam(&db, "local-test", None, Platform::Windows).is_err());
        assert!(resolve(&db).is_ok());
        assert!(resolve_steam(&db, "local-test", Some("removed"), Platform::Windows).is_err());
        let version = &db.applications.game_versions["local-test"];
        let target = ParsedCommand {
            env: vec![],
            command: "Game {Deluxe}/play.exe".into(),
            args: vec![],
        }
        .reconstruct();
        let resolved = finish_command(
            target,
            &"/games".into(),
            version,
            Some(Path::new("/custom")),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert!(resolved.command.command.contains("{Deluxe}"));
        assert_eq!(resolved.working_directory, Path::new("/custom"));
    }
}
