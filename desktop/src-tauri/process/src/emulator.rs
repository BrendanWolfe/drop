//! Game launches receive literal argv values and private, first-run config files.
//! Template generation never writes to the emulator package or the user's home.
//! Direct-open commands use the emulator's normal config, with no game templates.
use crate::{ParsedCommand, error::ProcessError};
use database::models::data::{EmulatorLaunchMode, LaunchConfiguration};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

fn invalid(message: &str) -> ProcessError {
    ProcessError::InvalidArguments(message.into())
}

#[cfg(windows)]
fn windows_program_candidates(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    std::iter::once(path.to_owned()).chain(
        ["exe", "com", "cmd", "bat"]
            .into_iter()
            .filter(move |_| path.extension().is_none())
            .map(|extension| path.with_extension(extension)),
    )
}

fn resolve_program(
    token: &str,
    emulator_dir: &Path,
    search_path: Option<&std::ffi::OsStr>,
) -> Result<PathBuf, ProcessError> {
    let path = Path::new(token);
    if path.is_absolute() && path.is_file() {
        return Ok(path.to_owned());
    }
    if !path.is_absolute() {
        let local = emulator_dir.join(path);
        #[cfg(windows)]
        let candidates = windows_program_candidates(&local);
        #[cfg(not(windows))]
        let candidates = std::iter::once(local);
        for candidate in candidates {
            if let Ok(resolved) = dunce::canonicalize(&candidate)
                && resolved.starts_with(emulator_dir)
                && resolved.is_file()
            {
                return Ok(candidate);
            }
        }
    }
    // Only a bare program name is searched. Do not resolve empty/relative
    // PATH entries against Drop's working directory.
    if !token.is_empty() && !token.contains(['/', '\\', ':']) {
        for dir in search_path.into_iter().flat_map(std::env::split_paths) {
            if !dir.is_absolute() {
                continue;
            }
            let candidate = dir.join(path);
            #[cfg(unix)]
            if candidate.metadata().is_ok_and(|metadata| {
                use std::os::unix::fs::PermissionsExt;
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            }) {
                return Ok(candidate);
            }
            #[cfg(windows)]
            if let Some(found) = windows_program_candidates(&candidate).find(|p| p.is_file()) {
                return Ok(found);
            }
        }
    }
    Err(invalid(&format!(
        "Emulator command '{token}' was not found. Use an absolute path, a file inside the emulator folder, or a program on PATH."
    )))
}

fn safe_path(path: &str) -> bool {
    !path.is_empty()
        && !path
            .chars()
            .any(|c| c == '\\' || c == ':' || c.is_control())
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

// Create/check each directory separately: create_dir_all alone would follow a
// symlink planted inside a game archive and escape the isolated directory.
fn directory(root: &Path, relative: &str) -> Result<PathBuf, ProcessError> {
    if !safe_path(relative) {
        return Err(invalid("Unsafe emulator configuration path."));
    }
    let mut path = root.to_path_buf();
    for part in relative.split('/') {
        path.push(part);
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return Err(invalid(
                "Emulator configuration directories must not be symlinks.",
            ));
        }
    }
    Ok(path)
}

// One pass, not chained replace: braces in an actual filename are literal.
fn expand(input: &str, values: &[(&str, String)], json: bool) -> String {
    let mut output = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('{') {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        let found = values.iter().find_map(|(name, value)| {
            let token = format!("{{{name}}}");
            if rest.starts_with(&token) {
                return Some((token.len(), value.clone()));
            }
            let token = format!("{{{name}:json}}");
            if json && rest.starts_with(&token) {
                return Some((
                    token.len(),
                    serde_json::to_string(value).expect("string serialization"),
                ));
            }
            None
        });
        if let Some((length, value)) = found {
            output.push_str(&value);
            rest = &rest[length..];
        } else {
            output.push('{');
            rest = &rest[1..];
        }
    }
    output.push_str(rest);
    output
}

/// Standalone commands have no ROM, game directory or per-game config context.
pub fn prepare_direct_open(
    command: &str,
    emulator_dir: &Path,
) -> Result<ParsedCommand, ProcessError> {
    if [
        "{rom}",
        "{gameDir}",
        "{configDir}",
        "{rom:json}",
        "{gameDir:json}",
        "{configDir:json}",
    ]
    .iter()
    .any(|token| command.contains(token))
    {
        return Err(invalid(
            "Direct-open commands cannot use game or per-game configuration placeholders.",
        ));
    }
    let emulator_dir = dunce::canonicalize(emulator_dir)?;
    let values = [("emulatorDir", emulator_dir.to_string_lossy().into_owned())];
    let mut parsed = ParsedCommand::parse(command.into())?;
    parsed.command = expand(&parsed.command, &values, false);
    parsed.command = resolve_program(
        &parsed.command,
        &emulator_dir,
        std::env::var_os("PATH").as_deref(),
    )?
    .to_string_lossy()
    .into_owned();
    parsed.args = parsed
        .args
        .iter()
        .map(|arg| expand(arg, &values, false))
        .collect();
    parsed.env = parsed
        .env
        .iter()
        .map(|env| expand(env, &values, false))
        .collect();
    Ok(parsed)
}

pub fn prepare(
    launch: &LaunchConfiguration,
    target: &ParsedCommand,
    game_dir: &Path,
    emulator_dir: &Path,
    version_id: &str,
) -> Result<ParsedCommand, ProcessError> {
    let game_dir = dunce::canonicalize(game_dir)?;
    let emulator_dir = dunce::canonicalize(emulator_dir)?;
    let profile = launch.emulator_profile.as_ref();
    if let Some(profile) = profile {
        match profile.mode {
            EmulatorLaunchMode::Cli if !launch.command.contains("{rom}") => {
                return Err(invalid("CLI emulator commands must contain {rom}."));
            }
            EmulatorLaunchMode::Ui if launch.command.contains("{rom}") => {
                return Err(invalid(
                    "UI-first emulator commands must not contain {rom}.",
                ));
            }
            _ => {}
        }
        if profile.config_files.len() > 32
            || (!profile.config_files.is_empty() && !launch.command.contains("{configDir}"))
        {
            return Err(invalid("Invalid emulator configuration profile."));
        }
    }
    let rom = game_dir.join(&target.command);
    if !rom.exists() {
        return Err(invalid(
            "The configured emulator game file or folder is missing.",
        ));
    }
    let config_dir = directory(
        &game_dir,
        &format!(".drop-emulator/{version_id}/{}", launch.launch_id),
    )?;
    let values = [
        ("rom", rom.to_string_lossy().into_owned()),
        ("gameDir", game_dir.to_string_lossy().into_owned()),
        ("emulatorDir", emulator_dir.to_string_lossy().into_owned()),
        ("configDir", config_dir.to_string_lossy().into_owned()),
    ];
    let mut command = ParsedCommand::parse(launch.command.clone())?;
    command.command = resolve_program(
        &expand(&command.command, &values, false),
        &emulator_dir,
        std::env::var_os("PATH").as_deref(),
    )?
    .to_string_lossy()
    .into_owned();
    if let Some(profile) = profile {
        for file in &profile.config_files {
            if !safe_path(&file.path) || file.content.len() > 262144 {
                return Err(invalid("Unsafe emulator configuration template."));
            }
            let (parent, filename) = file.path.rsplit_once('/').unwrap_or(("", &file.path));
            let parent = if parent.is_empty() {
                config_dir.clone()
            } else {
                directory(&config_dir, parent)?
            };
            let path = parent.join(filename);
            // create_new refuses existing files, symlinks and hard links. A
            // user's edited config is authoritative after initial generation.
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut handle) => {
                    handle.write_all(expand(&file.content, &values, true).as_bytes())?
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let meta = fs::symlink_metadata(&path)?;
                    if !meta.is_file() || meta.file_type().is_symlink() {
                        return Err(invalid(
                            "Emulator configuration files must not be symlinks.",
                        ));
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
    command.args = command
        .args
        .iter()
        .map(|arg| expand(arg, &values, false))
        .collect();
    command.env = command
        .env
        .iter()
        .map(|env| expand(env, &values, false))
        .collect();
    command.env.extend(target.env.clone());
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use database::{
        models::data::{EmulatorConfigFile, EmulatorProfile},
        platform::Platform,
    };

    fn launch(mode: EmulatorLaunchMode, command: &str) -> LaunchConfiguration {
        LaunchConfiguration {
            proton_compatible: false,
            launch_id: "launch".into(),
            name: "Play".into(),
            command: command.into(),
            platform: Platform::Linux,
            umu_id_override: None,
            emulator: None,
            emulator_profile: Some(EmulatorProfile {
                mode,
                config_files: vec![],
                direct_open_command: None,
            }),
        }
    }

    #[test]
    fn direct_open_is_game_free_and_preserves_literal_paths_and_environment() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Player's {gameDir} emulator");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("emulator gui"), "fixture").unwrap();
        let command = prepare_direct_open(
            "DATA='{emulatorDir}' 'emulator gui' --data '{emulatorDir}/settings' --gui",
            &dir,
        )
        .unwrap();
        assert_eq!(command.command, dir.join("emulator gui").to_string_lossy());
        assert_eq!(
            command.args,
            ["--data", &format!("{}/settings", dir.display()), "--gui"]
        );
        assert_eq!(command.env, [format!("DATA={}", dir.display())]);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let roundtrip = ParsedCommand::parse(command.reconstruct()).unwrap();
        assert_eq!(roundtrip.args[1], format!("{}/settings", dir.display()));
    }

    #[test]
    fn direct_open_rejects_empty_commands_and_game_placeholders() {
        let dir = tempfile::tempdir().unwrap();
        for command in [
            "",
            "  ",
            "emulator '{rom}'",
            "emulator '{gameDir}'",
            "emulator '{configDir}'",
            "emulator '{gameDir:json}'",
            "emulator '{configDir:json}'",
            "emulator '{rom:json}'",
        ] {
            assert!(
                prepare_direct_open(command, dir.path()).is_err(),
                "{command}"
            );
        }
    }

    #[test]
    fn cli_paths_remain_literal_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let rom = dir.path().join("Player's {gameDir}.rom");
        fs::write(&rom, "rom").unwrap();
        fs::write(dir.path().join("emulator"), "fixture").unwrap();
        let command = prepare(
            &launch(EmulatorLaunchMode::Cli, "emulator --run '{rom}'"),
            &ParsedCommand::parse("\"Player's {gameDir}.rom\"".into()).unwrap(),
            dir.path(),
            dir.path(),
            "v1",
        )
        .unwrap();
        assert_eq!(command.args, ["--run", rom.to_str().unwrap()]);
        let parsed = ParsedCommand::parse(command.reconstruct()).unwrap();
        assert_eq!(parsed.args[1], rom.to_str().unwrap());
    }

    #[test]
    fn ui_templates_are_isolated_json_safe_and_preserve_user_edits() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("emulator"), "fixture").unwrap();
        let mut launch = launch(
            EmulatorLaunchMode::Ui,
            "emulator --config '{configDir}/settings.json'",
        );
        launch
            .emulator_profile
            .as_mut()
            .unwrap()
            .config_files
            .push(EmulatorConfigFile {
                path: "settings.json".into(),
                content: "{\"games\": [{gameDir:json}]}".into(),
            });
        let target = ParsedCommand::parse(".".into()).unwrap();
        let command = prepare(&launch, &target, dir.path(), dir.path(), "v1").unwrap();
        let path = &command.args[1];
        let json: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(json["games"][0], dir.path().to_str().unwrap());
        fs::write(path, "user settings").unwrap();
        prepare(&launch, &target, dir.path(), dir.path(), "v1").unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), "user settings");
    }

    #[test]
    fn rejects_cross_platform_traversal_and_invalid_modes() {
        for path in [
            "../config",
            "/config",
            "C:/config",
            "a\\config",
            "a//b",
            "a/./b",
            "a/../b",
            "x\0",
        ] {
            assert!(!safe_path(path), "{path}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(
            prepare(
                &launch(EmulatorLaunchMode::Cli, "emulator"),
                &ParsedCommand::parse(".".into()).unwrap(),
                dir.path(),
                dir.path(),
                "v1"
            )
            .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolves_bare_interpreters_from_path_but_prefers_bundled_programs() {
        use std::os::unix::fs::PermissionsExt;
        let emulator = tempfile::tempdir().unwrap();
        let bin = tempfile::tempdir().unwrap();
        let script = bin.path().join("fixture-interpreter");
        fs::write(&script, "#!/bin/sh").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        let resolve = |token| resolve_program(token, emulator.path(), Some(bin.path().as_os_str()));
        assert_eq!(resolve("fixture-interpreter").unwrap(), script);
        assert_eq!(resolve(script.to_str().unwrap()).unwrap(), script);
        assert!(resolve("./fixture-interpreter").is_err());
        let bundled = emulator.path().join("fixture-interpreter");
        fs::write(&bundled, "fixture").unwrap();
        assert_eq!(resolve("fixture-interpreter").unwrap(), bundled);
        assert!(
            resolve("missing-interpreter")
                .unwrap_err()
                .to_string()
                .contains("PATH")
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlinked_config_directories() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("emulator"), "fixture").unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join(".drop-emulator")).unwrap();
        assert!(
            prepare(
                &launch(EmulatorLaunchMode::Ui, "emulator"),
                &ParsedCommand::parse(".".into()).unwrap(),
                dir.path(),
                dir.path(),
                "v1"
            )
            .is_err()
        );
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
