// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding and classifying installed browsers.
//!
//! Everything that reads the process environment or runs a program lives in
//! the few functions at the bottom; the rest takes its inputs as arguments so
//! it can be tested without touching the environment.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::{Browser, Family, process};

/// How long `xdg-settings` and `<browser> --version` may take. Both are
/// usually instant, but `xdg-settings` is a shell script that asks the
/// desktop, which can stall.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);

/// Program file names this crate recognises without running them, with the
/// name shown to the user. Also the order in which `PATH` is searched when
/// the desktop names no usable default browser.
const WELL_KNOWN: &[(&str, &str, Family)] = &[
    ("firefox", "Firefox", Family::Firefox),
    ("firefox-esr", "Firefox ESR", Family::Firefox),
    ("firefox-developer-edition", "Firefox Developer Edition", Family::Firefox),
    ("firefox-nightly", "Firefox Nightly", Family::Firefox),
    ("librewolf", "LibreWolf", Family::Firefox),
    ("floorp", "Floorp", Family::Firefox),
    ("zen-browser", "Zen Browser", Family::Firefox),
    ("zen", "Zen Browser", Family::Firefox),
    ("waterfox", "Waterfox", Family::Firefox),
    ("icecat", "GNU IceCat", Family::Firefox),
    ("chromium", "Chromium", Family::Chromium),
    ("chromium-browser", "Chromium", Family::Chromium),
    ("ungoogled-chromium", "Chromium", Family::Chromium),
    ("google-chrome", "Google Chrome", Family::Chromium),
    ("google-chrome-stable", "Google Chrome", Family::Chromium),
    ("google-chrome-beta", "Google Chrome Beta", Family::Chromium),
    ("google-chrome-unstable", "Google Chrome Dev", Family::Chromium),
    ("brave", "Brave", Family::Chromium),
    ("brave-browser", "Brave", Family::Chromium),
    ("brave-browser-stable", "Brave", Family::Chromium),
    ("vivaldi", "Vivaldi", Family::Chromium),
    ("vivaldi-stable", "Vivaldi", Family::Chromium),
    ("microsoft-edge", "Microsoft Edge", Family::Chromium),
    ("microsoft-edge-stable", "Microsoft Edge", Family::Chromium),
    ("microsoft-edge-beta", "Microsoft Edge Beta", Family::Chromium),
    ("helium", "Helium", Family::Chromium),
    ("helium-browser", "Helium", Family::Chromium),
    ("thorium-browser", "Thorium", Family::Chromium),
    ("cromite", "Cromite", Family::Chromium),
];

/// Flatpak application identifiers of browsers this crate can drive, with the
/// name shown to the user. A desktop where every browser comes as a Flatpak —
/// the Steam Deck is one — has no browser program on `PATH` at all, so the
/// identifiers are the only way to notice one.
///
/// No Firefox is listed: Chromium hands its debugging pipe to the browser
/// through the sandbox, while Firefox's BiDi needs a file inside the profile,
/// and a sandboxed browser's home directory is not the host's, as the `bidi`
/// module describes.
const FLATPAK: &[(&str, &str, Family)] = &[
    ("com.google.Chrome", "Google Chrome", Family::Chromium),
    ("com.google.Chrome.beta", "Google Chrome Beta", Family::Chromium),
    ("com.google.Chrome.unstable", "Google Chrome Dev", Family::Chromium),
    ("org.chromium.Chromium", "Chromium", Family::Chromium),
    ("com.brave.Browser", "Brave", Family::Chromium),
    ("com.vivaldi.Vivaldi", "Vivaldi", Family::Chromium),
    ("com.microsoft.Edge", "Microsoft Edge", Family::Chromium),
    ("com.operasoftware.Opera", "Opera", Family::Chromium),
];

/// The browser a program file name stands for, if it is a well-known one.
pub(crate) fn classify_name(file_name: &str) -> Option<(&'static str, Family)> {
    let file_name = file_name.to_ascii_lowercase();
    WELL_KNOWN
        .iter()
        .find(|(program, _, _)| *program == file_name)
        .map(|&(_, name, family)| (name, family))
}

/// The browser a `--version` line describes, e.g. `Mozilla Firefox 161.0`
/// or `Helium 0.20.1.1 (Chromium 156.0.8078.47)`. Forks name their base
/// engine there, which is what makes unfamiliar names classifiable.
pub(crate) fn classify_version(output: &str) -> Option<(String, Family)> {
    let line = output.lines().map(str::trim).find(|line| !line.is_empty())?;
    let lower = line.to_ascii_lowercase();
    let firefox = ["firefox", "mozilla", "librewolf", "waterfox", "floorp", "icecat", "zen browser"];
    let family = if firefox.iter().any(|word| lower.contains(word)) {
        Family::Firefox
    } else if lower.contains("chromium") || lower.contains("chrome") {
        Family::Chromium
    } else {
        return None;
    };
    // The name is everything before the version number.
    let name = line
        .split_whitespace()
        .take_while(|word| !word.starts_with(|c: char| c.is_ascii_digit()))
        .collect::<Vec<_>>()
        .join(" ");
    let name = if name.is_empty() {
        match family {
            Family::Firefox => "Firefox".to_owned(),
            Family::Chromium => "Chromium".to_owned(),
            // Never the result of classifying a browser's version text.
            Family::Embedded => "openbnet".to_owned(),
        }
    } else {
        name
    };
    Some((name, family))
}

/// A regular file (after following symlinks) with any execute bit set.
pub(crate) fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

/// The first executable `name` in the directories of `path` (a `PATH`
/// value).
pub(crate) fn find_in_path(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        // An empty entry would mean the current directory; never run a
        // browser from wherever the launcher happens to be started.
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable_file(candidate))
}

/// A program as written in a desktop entry or `OPENBNET_BROWSER`: a path
/// when it contains a `/`, otherwise a name looked up on `path`.
pub(crate) fn resolve_program(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    if program.contains('/') {
        let program = PathBuf::from(program);
        is_executable_file(&program).then_some(program)
    } else {
        find_in_path(program, path)
    }
}

/// The `applications` directories desktop entries are looked up in, most
/// important first, per the XDG base directory specification.
pub(crate) fn application_dirs(
    data_home: Option<&OsStr>,
    home: Option<&OsStr>,
    data_dirs: Option<&OsStr>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match data_home.filter(|value| !value.is_empty()) {
        Some(data_home) => dirs.push(PathBuf::from(data_home)),
        None => {
            if let Some(home) = home.filter(|value| !value.is_empty()) {
                dirs.push(Path::new(home).join(".local/share"));
            }
        }
    }
    match data_dirs.filter(|value| !value.is_empty()) {
        Some(data_dirs) => dirs.extend(std::env::split_paths(data_dirs)),
        None => dirs.extend([PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]),
    }
    dirs.into_iter()
        // The specification only allows absolute paths here.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("applications"))
        .collect()
}

/// The file for desktop-entry `id` (e.g. `firefox.desktop`) in the first of
/// `dirs` that has it.
pub(crate) fn find_desktop_file(id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    if id.is_empty() || id.contains('/') {
        return None;
    }
    dirs.iter()
        .map(|dir| dir.join(id))
        .find(|candidate| candidate.is_file())
}

/// The `Exec=` value of a desktop entry's main group, with the
/// string-level escapes of the desktop-entry format undone.
pub(crate) fn desktop_entry_exec(contents: &str) -> Option<String> {
    let mut in_main_group = false;
    for line in contents.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "Exec" {
            return Some(unescape_string(value.trim()));
        }
    }
    None
}

/// Undoes `\s`, `\n`, `\t`, `\r` and `\\`; any other escape is left for the
/// `Exec` quoting rules.
fn unescape_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// Splits an `Exec` value into arguments: whitespace separates them, double
/// quotes group them (with `\"`, `` \` ``, `\$` and `\\` escapes inside),
/// and field codes such as `%U` are dropped.
pub(crate) fn split_exec(exec: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args.into_iter()
        .filter(|arg| !is_field_code(arg))
        .map(|arg| arg.replace("%%", "%"))
        .collect()
}

fn is_field_code(arg: &str) -> bool {
    let mut chars = arg.chars();
    chars.next() == Some('%')
        && matches!(chars.next(), Some(c) if c != '%')
        && chars.next().is_none()
}

/// The arguments of an `Exec` value, with a leading `env` and its variable
/// assignments dropped so that the program comes first.
pub(crate) fn strip_env(args: &mut Vec<&str>) {
    if args.first().is_none_or(|program| file_name(program) != "env") {
        return;
    }
    // `env [-i] [-u NAME] VAR=value… program`
    let mut until = 1;
    while let Some(arg) = args.get(until) {
        match *arg {
            "-u" | "--unset" => until += 2,
            arg if arg.starts_with('-') || arg.contains('=') => until += 1,
            _ => break,
        }
    }
    args.drain(..until.min(args.len()));
}

/// The browser program an `Exec` value starts, skipping an `env VAR=value`
/// prefix.
///
/// `None` for Flatpak and Snap launchers: neither is a browser itself, and
/// Snap's sandbox hides both the profile and the debugging pipes. A Flatpak
/// browser is found by [`flatpak_app`] and [`find_flatpak_launcher`] instead.
pub(crate) fn exec_program(exec: &str) -> Option<String> {
    let parts = split_exec(exec);
    let mut args = parts.iter().map(String::as_str).collect();
    strip_env(&mut args);
    let program = *args.first()?;
    let sandboxed = name_is(program, "flatpak")
        || name_is(program, "snap")
        || program.starts_with("/snap/")
        || program.contains("/flatpak/exports/bin/");
    (!sandboxed).then(|| program.to_owned())
}

fn name_is(program: &str, name: &str) -> bool {
    file_name(program) == name
}

/// The Flatpak application an `Exec` value starts, when it is one of the
/// browsers in [`FLATPAK`]: the identifier, as `flatpak run` takes it.
pub(crate) fn flatpak_app(exec: &str) -> Option<String> {
    let parts = split_exec(exec);
    let mut args = parts.iter().map(String::as_str).collect();
    strip_env(&mut args);
    let program = *args.first()?;
    // The launcher flatpak exports is named after the application and runs
    // it, so that name says it on its own.
    if program.contains("/flatpak/exports/bin/") || args.len() == 1 {
        return known_flatpak(file_name(program));
    }
    if !name_is(program, "flatpak") {
        return None;
    }
    let mut at = 1;
    if args.get(at) == Some(&"run") {
        at += 1;
    }
    // The options come before the application, and a desktop entry writes
    // them as `--option=value`, never as `--option value`.
    while args.get(at).is_some_and(|arg| arg.starts_with('-')) {
        at += 1;
    }
    known_flatpak(args.get(at)?)
}

fn known_flatpak(name: &str) -> Option<String> {
    FLATPAK.iter().find(|(id, _, _)| *id == name).map(|(id, _, _)| (*id).to_owned())
}

/// The directories `flatpak` links the launchers of installed applications
/// in, the user's own first.
pub(crate) fn flatpak_exports_dirs(data_home: Option<&OsStr>, home: Option<&OsStr>) -> Vec<PathBuf> {
    let user = match data_home.filter(|value| !value.is_empty()) {
        Some(data_home) => PathBuf::from(data_home),
        None => match home.filter(|value| !value.is_empty()) {
            Some(home) => Path::new(home).join(".local/share"),
            None => return vec![PathBuf::from("/var/lib/flatpak/exports/bin")],
        },
    };
    vec![user.join("flatpak/exports/bin"), PathBuf::from("/var/lib/flatpak/exports/bin")]
}

/// The launcher installed for the Flatpak application `id`, when it is a
/// browser this crate can drive and one of `exports` has it.
pub(crate) fn find_flatpak_launcher(id: &str, exports: &[PathBuf]) -> Option<PathBuf> {
    known_flatpak(id).filter(|known| known == id)?;
    exports.iter().map(|dir| dir.join(id)).find(|launcher| is_executable_file(launcher))
}

/// The browser a sandboxed `Exec` value starts: the launcher flatpak exports
/// for it, named and classified by [`FLATPAK`] so that no browser has to be
/// started to learn what it is.
fn flatpak_browser(exec: &str, exports: &[PathBuf]) -> Option<Browser> {
    let id = flatpak_app(exec)?;
    let program = find_flatpak_launcher(&id, exports)?;
    let (_, name, family) = FLATPAK.iter().find(|(browser, _, _)| *browser == id)?;
    Some(Browser { name: (*name).to_owned(), family: *family, program })
}

fn file_name(program: &str) -> &str {
    program.rsplit('/').next().unwrap_or(program)
}

/// The first well-known browser on `path`.
pub(crate) fn well_known(path: Option<&OsStr>) -> Option<Browser> {
    WELL_KNOWN.iter().find_map(|&(program, name, family)| {
        find_in_path(program, path).map(|program| Browser {
            name: name.to_owned(),
            family,
            program,
        })
    })
}

/// The desktop's default browser, when it is one this crate can drive.
pub(crate) fn default_browser(path: Option<&OsStr>) -> Option<Browser> {
    let mut query = Command::new(find_in_path("xdg-settings", path)?);
    query.args(["get", "default-web-browser"]);
    let id = process::output_with_timeout(query, QUERY_TIMEOUT)?;
    let data_home = std::env::var_os("XDG_DATA_HOME");
    let home = std::env::var_os("HOME");
    let dirs = application_dirs(data_home.as_deref(), home.as_deref(), std::env::var_os("XDG_DATA_DIRS").as_deref());
    let file = find_desktop_file(id.trim(), &dirs)?;
    let exec = desktop_entry_exec(&fs::read_to_string(file).ok()?)?;
    match exec_program(&exec) {
        Some(program) => Browser::from_program(&resolve_program(&program, path)?).ok(),
        // A browser installed as a Flatpak is started through the launcher
        // flatpak exports for it, which takes the browser's own arguments and
        // hands the debugging pipe through the sandbox.
        None => flatpak_browser(&exec, &flatpak_exports_dirs(data_home.as_deref(), home.as_deref())),
    }
}

/// The browser to fall back on when the desktop named none and no well-known
/// name is on `PATH`: one installed as a Flatpak application.
pub(crate) fn flatpak_installed() -> Option<Browser> {
    let exports = flatpak_exports_dirs(
        std::env::var_os("XDG_DATA_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    );
    flatpak_well_known(&exports)
}

/// The first browser of [`FLATPAK`] whose launcher one of `exports` has.
pub(crate) fn flatpak_well_known(exports: &[PathBuf]) -> Option<Browser> {
    FLATPAK.iter().find_map(|&(id, name, family)| {
        find_flatpak_launcher(id, exports).map(|program| Browser {
            name: name.to_owned(),
            family,
            program,
        })
    })
}

/// What `program --version` prints, if it answers in time.
pub(crate) fn version_output(program: &Path) -> Option<String> {
    let mut command = Command::new(program);
    command.arg("--version");
    process::output_with_timeout(command, QUERY_TIMEOUT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_well_known_names() {
        assert_eq!(classify_name("firefox"), Some(("Firefox", Family::Firefox)));
        assert_eq!(classify_name("librewolf"), Some(("LibreWolf", Family::Firefox)));
        assert_eq!(classify_name("helium"), Some(("Helium", Family::Chromium)));
        assert_eq!(
            classify_name("google-chrome-stable"),
            Some(("Google Chrome", Family::Chromium))
        );
        assert_eq!(classify_name("Chromium"), Some(("Chromium", Family::Chromium)));
        assert_eq!(classify_name("epiphany"), None);
        assert_eq!(classify_name(""), None);
    }

    #[test]
    fn classifies_version_output() {
        assert_eq!(
            classify_version("Mozilla Firefox 161.0\n"),
            Some(("Mozilla Firefox".to_owned(), Family::Firefox))
        );
        assert_eq!(
            classify_version("Helium 0.20.1.1 (Chromium 156.0.8078.47)\n"),
            Some(("Helium".to_owned(), Family::Chromium))
        );
        assert_eq!(
            classify_version("Google Chrome 120.0.6099.109 \n"),
            Some(("Google Chrome".to_owned(), Family::Chromium))
        );
        assert_eq!(
            classify_version("Brave Browser 1.61.104 Chromium: 120.0.6099.144"),
            Some(("Brave Browser".to_owned(), Family::Chromium))
        );
        assert_eq!(
            classify_version("\nMozilla LibreWolf 130.0-1"),
            Some(("Mozilla LibreWolf".to_owned(), Family::Firefox))
        );
        assert_eq!(classify_version("Web 46.0"), None);
        assert_eq!(classify_version(""), None);
    }

    #[test]
    fn parses_exec_lines() {
        assert_eq!(split_exec("helium %U"), ["helium"]);
        assert_eq!(split_exec("/usr/bin/firefox --name firefox %u"), [
            "/usr/bin/firefox",
            "--name",
            "firefox"
        ]);
        assert_eq!(split_exec(r#""/opt/My Browser/browser" --flag "%f""#), [
            "/opt/My Browser/browser",
            "--flag"
        ]);
        assert_eq!(split_exec(r#""/a \"b\"/c" 100%%"#), [r#"/a "b"/c"#, "100%"]);
        assert_eq!(split_exec("  "), Vec::<String>::new());
        assert_eq!(split_exec(r#""""#), [""]);
    }

    #[test]
    fn finds_the_program_of_an_exec_line() {
        assert_eq!(exec_program("helium %U").as_deref(), Some("helium"));
        assert_eq!(
            exec_program(r#""/opt/My Browser/browser" %U"#).as_deref(),
            Some("/opt/My Browser/browser")
        );
        assert_eq!(
            exec_program("env MOZ_ENABLE_WAYLAND=1 GDK_BACKEND=wayland firefox %u").as_deref(),
            Some("firefox")
        );
        assert_eq!(
            exec_program("/usr/bin/env -u FOO BAR=1 brave-browser").as_deref(),
            Some("brave-browser")
        );
        assert_eq!(exec_program("env A=1"), None);
        assert_eq!(exec_program(""), None);
    }

    #[test]
    fn skips_sandboxed_launchers() {
        assert_eq!(
            exec_program(
                "/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=firefox \
                 org.mozilla.firefox @@u %u @@"
            ),
            None
        );
        assert_eq!(exec_program("flatpak run org.chromium.Chromium"), None);
        assert_eq!(exec_program("/snap/bin/firefox %u"), None);
        assert_eq!(exec_program("snap run chromium %U"), None);
        assert_eq!(
            exec_program("/var/lib/flatpak/exports/bin/org.mozilla.firefox %u"),
            None
        );
        assert_eq!(exec_program("env BAMF_DESKTOP_FILE_HINT=x /snap/bin/chromium %U"), None);
    }

    #[test]
    fn finds_flatpak_browsers() {
        let chrome = "flatpak run --branch=stable --arch=x86_64 --command=google-chrome-stable com.google.Chrome";
        assert_eq!(flatpak_app(chrome).as_deref(), Some("com.google.Chrome"));
        assert_eq!(
            flatpak_app("/usr/bin/flatpak run org.chromium.Chromium @@u %U @@").as_deref(),
            Some("org.chromium.Chromium")
        );
        assert_eq!(
            flatpak_app("env BAMF=x flatpak run com.brave.Browser %U").as_deref(),
            Some("com.brave.Browser")
        );
        // The exported launcher is the application under its own name.
        assert_eq!(
            flatpak_app("/var/lib/flatpak/exports/bin/com.google.Chrome %U").as_deref(),
            Some("com.google.Chrome")
        );
        // Not a browser, or not sandboxed at all.
        assert_eq!(flatpak_app("flatpak run org.videolan.VLC"), None);
        assert_eq!(flatpak_app("/snap/bin/chromium %U"), None);
        assert_eq!(flatpak_app("firefox %u"), None);
        assert_eq!(flatpak_app(""), None);
    }

    #[test]
    fn uses_the_exported_launcher_of_an_installed_browser() {
        let user = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        let dirs = [user.path().to_path_buf(), system.path().to_path_buf()];
        let exports = flatpak_exports_dirs(None, Some(user.path().as_os_str()));
        assert_eq!(exports[0], user.path().join(".local/share/flatpak/exports/bin"));
        assert_eq!(exports[1], PathBuf::from("/var/lib/flatpak/exports/bin"));
        assert_eq!(
            flatpak_exports_dirs(Some(OsStr::new("/data")), None)[0],
            PathBuf::from("/data/flatpak/exports/bin")
        );

        // Nothing installed yet: no browser, whatever the entry says.
        let exec = "flatpak run com.google.Chrome %U";
        assert_eq!(flatpak_browser(exec, &dirs), None);
        assert_eq!(find_flatpak_launcher("com.google.Chrome", &dirs), None);
        // Not one of the browsers this crate drives.
        assert_eq!(find_flatpak_launcher("org.videolan.VLC", &dirs), None);

        // A launcher that is there but not executable is no installation
        // either; the real one is a script flatpak links.
        fs::write(user.path().join("com.google.Chrome"), "").unwrap();
        assert_eq!(flatpak_browser(exec, &dirs), None);
        let launcher = executable(system.path(), "com.google.Chrome");
        let browser = flatpak_browser(exec, &dirs).unwrap();
        assert_eq!(browser.program, launcher);
        assert_eq!(browser.name, "Google Chrome");
        assert_eq!(browser.family, Family::Chromium);
        assert_eq!(flatpak_well_known(&dirs), Some(browser));
    }

    #[test]
    fn reads_exec_from_the_main_group_only() {
        let entry = "\
[Desktop Entry]
Name=Helium
Exec[de]=wrong
Exec=helium\\s--flag %U
Type=Application

[Desktop Action new-private-window]
Exec=helium --incognito
";
        assert_eq!(desktop_entry_exec(entry).as_deref(), Some("helium --flag %U"));

        let action_first = "[Desktop Action x]\nExec=nope\n[Desktop Entry]\nExec = real %u\n";
        assert_eq!(desktop_entry_exec(action_first).as_deref(), Some("real %u"));
        assert_eq!(desktop_entry_exec("[Desktop Entry]\nName=x\n"), None);
    }

    #[test]
    fn application_dirs_follow_the_xdg_defaults() {
        assert_eq!(
            application_dirs(None, Some(OsStr::new("/home/u")), None),
            [
                PathBuf::from("/home/u/.local/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
                PathBuf::from("/usr/share/applications"),
            ]
        );
        assert_eq!(
            application_dirs(
                Some(OsStr::new("/data")),
                Some(OsStr::new("/home/u")),
                Some(OsStr::new("/a:relative:/b"))
            ),
            [
                PathBuf::from("/data/applications"),
                PathBuf::from("/a/applications"),
                PathBuf::from("/b/applications"),
            ]
        );
    }

    fn executable(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    #[test]
    fn resolves_programs_on_path() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let found = executable(second.path(), "firefox");
        // Not executable, so it must be passed over.
        fs::write(first.path().join("firefox"), "").unwrap();
        let path = std::env::join_paths(["", first.path().to_str().unwrap(), second.path().to_str().unwrap()])
            .unwrap();

        assert_eq!(find_in_path("firefox", Some(&path)), Some(found.clone()));
        assert_eq!(find_in_path("chromium", Some(&path)), None);
        assert_eq!(find_in_path("firefox", None), None);
        assert_eq!(resolve_program("firefox", Some(&path)), Some(found.clone()));
        assert_eq!(resolve_program(found.to_str().unwrap(), None), Some(found));
        assert_eq!(resolve_program("/nonexistent/firefox", Some(&path)), None);

        let browser = well_known(Some(&path)).unwrap();
        assert_eq!(browser.family, Family::Firefox);
        assert_eq!(browser.name, "Firefox");
    }

    #[test]
    fn finds_desktop_files_in_order() {
        let home = tempfile::tempdir().unwrap();
        let system = tempfile::tempdir().unwrap();
        fs::write(system.path().join("b.desktop"), "").unwrap();
        fs::write(home.path().join("b.desktop"), "").unwrap();
        fs::write(system.path().join("c.desktop"), "").unwrap();
        let dirs = [home.path().to_path_buf(), system.path().to_path_buf()];

        assert_eq!(find_desktop_file("b.desktop", &dirs), Some(home.path().join("b.desktop")));
        assert_eq!(find_desktop_file("c.desktop", &dirs), Some(system.path().join("c.desktop")));
        assert_eq!(find_desktop_file("a.desktop", &dirs), None);
        assert_eq!(find_desktop_file("../b.desktop", &dirs), None);
        assert_eq!(find_desktop_file("", &dirs), None);
    }
}
