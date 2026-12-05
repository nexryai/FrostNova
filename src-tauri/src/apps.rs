//! Desktop entries for opening files in other applications.
//!
//! The window process lists the applications. The launcher helper, which
//! runs without the network restrictions, looks the chosen entry up again
//! by its ID and starts it, so the window never passes a command line.

use crate::{blocking, launcher::Launcher};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopEntry {
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: Option<String>,
    pub mime_types: Vec<String>,
    pub no_display: bool,
    pub terminal: bool,
    pub path: PathBuf,
}

fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

fn env_dir(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

fn env_dirs(name: &str, fallback: &str) -> Vec<PathBuf> {
    let value = env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| fallback.to_owned());
    value
        .split(':')
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

/// The XDG data directories, most important first.
fn data_dirs() -> Vec<PathBuf> {
    let user = env_dir("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share"));
    std::iter::once(user)
        .chain(env_dirs("XDG_DATA_DIRS", "/usr/local/share:/usr/share"))
        .collect()
}

/// Accepts desktop file IDs such as `org.gnome.TextEditor.desktop`.
pub fn valid_id(id: &str) -> bool {
    id.len() <= 255
        && id.ends_with(".desktop")
        && !id.starts_with(['.', '-'])
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-+".contains(&byte))
}

/// Lists the visible and hidden application entries. An entry hides entries
/// with the same ID in less important directories.
pub fn all() -> Vec<DesktopEntry> {
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for directory in data_dirs() {
        collect(
            &directory.join("applications"),
            "",
            0,
            &mut seen,
            &mut entries,
        );
    }
    entries
}

fn collect(
    directory: &Path,
    prefix: &str,
    depth: usize,
    seen: &mut HashSet<String>,
    entries: &mut Vec<DesktopEntry>,
) {
    let Ok(children) = fs::read_dir(directory) else {
        return;
    };
    let mut children: Vec<_> = children.filter_map(Result::ok).collect();
    children.sort_by_key(|child| child.file_name());
    for child in children {
        let Ok(name) = child.file_name().into_string() else {
            continue;
        };
        let path = child.path();
        if path.is_dir() {
            // Subdirectories form IDs such as kde-konsole.desktop.
            if depth < 3 {
                collect(&path, &format!("{prefix}{name}-"), depth + 1, seen, entries);
            }
            continue;
        }
        let id = format!("{prefix}{name}");
        if valid_id(&id)
            && seen.insert(id.clone())
            && let Some(entry) = parse(&path, id)
        {
            entries.push(entry);
        }
    }
}

pub fn find(id: &str) -> Option<DesktopEntry> {
    all().into_iter().find(|entry| entry.id == id)
}

/// Unescapes a desktop entry string value.
fn unescape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match characters.next() {
            Some('s') => output.push(' '),
            Some('n') => output.push('\n'),
            Some('t') => output.push('\t'),
            Some('r') => output.push('\r'),
            Some('\\') => output.push('\\'),
            // Exec keeps other escapes for its own quoting rules.
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
            None => output.push('\\'),
        }
    }
    output
}

/// The locale names to try for localized keys, most specific first.
fn locales() -> Vec<String> {
    let value = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    let base = value.split(['.', '@']).next().unwrap_or_default();
    if base.is_empty() || base == "C" || base == "POSIX" {
        return Vec::new();
    }
    let mut names = vec![base.to_owned()];
    if let Some((language, _)) = base.split_once('_') {
        names.push(language.to_owned());
    }
    names
}

fn parse(path: &Path, id: String) -> Option<DesktopEntry> {
    if fs::metadata(path).ok()?.len() > 1024 * 1024 {
        return None;
    }
    parse_text(&fs::read_to_string(path).ok()?, path, id, &locales())
}

fn parse_text(text: &str, path: &Path, id: String, locales: &[String]) -> Option<DesktopEntry> {
    let mut fields = HashMap::new();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry
            && !line.starts_with('#')
            && let Some((key, value)) = line.split_once('=')
        {
            fields
                .entry(key.trim())
                .or_insert_with(|| value.trim().to_owned());
        }
    }
    let flag = |key: &str| fields.get(key).is_some_and(|value| value == "true");
    if fields.get("Type").map(String::as_str) != Some("Application") || flag("Hidden") {
        return None;
    }
    let name = locales
        .iter()
        .find_map(|locale| fields.get(format!("Name[{locale}]").as_str()))
        .or_else(|| fields.get("Name"))?;
    Some(DesktopEntry {
        name: unescape(name),
        exec: unescape(fields.get("Exec").filter(|exec| !exec.is_empty())?),
        icon: fields.get("Icon").map(|icon| unescape(icon)),
        mime_types: fields
            .get("MimeType")
            .map(|types| {
                types
                    .split(';')
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
        no_display: flag("NoDisplay"),
        terminal: flag("Terminal"),
        path: path.to_owned(),
        id,
    })
}

/// Splits an Exec value into words using its quoting rules.
fn split_exec(exec: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quoted = false;
    let mut characters = exec.chars();
    while let Some(character) = characters.next() {
        if quoted {
            match character {
                '"' => quoted = false,
                '\\' => word.push(characters.next()?),
                _ => word.push(character),
            }
            continue;
        }
        match character {
            '"' => {
                quoted = true;
                started = true;
            }
            ' ' | '\t' => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                word.push(character);
                started = true;
            }
        }
    }
    if quoted {
        return None;
    }
    if started {
        words.push(word);
    }
    Some(words)
}

fn file_uri(path: &str) -> String {
    let mut uri = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// Builds the command line that opens `target` with `entry`.
pub fn arguments(entry: &DesktopEntry, target: &str) -> Option<Vec<String>> {
    let uri = file_uri(target);
    let mut output = Vec::new();
    let mut used = false;
    for word in split_exec(&entry.exec)? {
        match word.as_str() {
            "%f" | "%F" => {
                output.push(target.to_owned());
                used = true;
                continue;
            }
            "%u" | "%U" => {
                output.push(uri.clone());
                used = true;
                continue;
            }
            "%i" => {
                if let Some(icon) = &entry.icon {
                    output.extend(["--icon".to_owned(), icon.clone()]);
                }
                continue;
            }
            _ => {}
        }
        let mut expanded = String::new();
        let mut characters = word.chars();
        while let Some(character) = characters.next() {
            if character != '%' {
                expanded.push(character);
                continue;
            }
            match characters.next() {
                Some('%') => expanded.push('%'),
                Some('f' | 'F') => {
                    expanded.push_str(target);
                    used = true;
                }
                Some('u' | 'U') => {
                    expanded.push_str(&uri);
                    used = true;
                }
                Some('c') => expanded.push_str(&entry.name),
                Some('k') => expanded.push_str(&entry.path.to_string_lossy()),
                // Deprecated and unknown field codes are removed.
                _ => {}
            }
        }
        output.push(expanded);
    }
    if output.first().is_none_or(String::is_empty) {
        return None;
    }
    // Pass the file even when the entry does not declare where it goes.
    if !used {
        output.push(target.to_owned());
    }
    Some(output)
}

fn executable(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Checks that a program name or path can be run.
pub fn program_exists(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_absolute() && executable(Path::new(program));
    }
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|directory| executable(&directory.join(program)))
    })
}

struct Terminal {
    program: &'static str,
    /// Arguments placed before the command to run.
    execute: &'static [&'static str],
    /// Arguments that open a shell in a directory. The directory follows
    /// the last one, joined to it when it ends with `=`. The terminal also
    /// starts in the directory, which covers terminals without these.
    directory: &'static [&'static str],
}

/// Terminal emulators in order of preference.
const TERMINALS: &[Terminal] = &[
    Terminal {
        program: "xdg-terminal-exec",
        execute: &[],
        directory: &[],
    },
    Terminal {
        program: "foot",
        execute: &[],
        directory: &["--working-directory="],
    },
    Terminal {
        program: "kitty",
        execute: &[],
        directory: &["--directory="],
    },
    Terminal {
        program: "ghostty",
        execute: &["-e"],
        directory: &["--working-directory="],
    },
    Terminal {
        program: "alacritty",
        execute: &["-e"],
        directory: &["--working-directory="],
    },
    Terminal {
        program: "wezterm",
        execute: &["start", "--"],
        directory: &["start", "--cwd="],
    },
    Terminal {
        program: "gnome-terminal",
        execute: &["--"],
        directory: &["--working-directory="],
    },
    Terminal {
        program: "konsole",
        execute: &["-e"],
        directory: &["--workdir"],
    },
    Terminal {
        program: "xterm",
        execute: &["-e"],
        directory: &[],
    },
];

fn installed_terminal() -> Option<&'static Terminal> {
    TERMINALS
        .iter()
        .find(|terminal| program_exists(terminal.program))
}

/// The command prefix that runs a program in a terminal emulator.
pub fn terminal() -> Option<Vec<String>> {
    let terminal = installed_terminal()?;
    Some(
        std::iter::once(&terminal.program)
            .chain(terminal.execute.iter())
            .map(|value| (*value).to_owned())
            .collect(),
    )
}

/// The command that opens a shell in `directory`. Start it in `directory`
/// as well.
pub fn terminal_in(directory: &Path) -> Option<Vec<OsString>> {
    terminal_command(installed_terminal()?, directory)
}

fn terminal_command(terminal: &Terminal, directory: &Path) -> Option<Vec<OsString>> {
    if !directory.is_absolute() {
        return None;
    }
    let mut command = vec![OsString::from(terminal.program)];
    if let Some((last, leading)) = terminal.directory.split_last() {
        command.extend(leading.iter().map(OsString::from));
        if last.ends_with('=') {
            let mut joined = OsString::from(last);
            joined.push(directory);
            command.push(joined);
        } else {
            command.extend([OsString::from(last), directory.as_os_str().to_owned()]);
        }
    }
    Some(command)
}

/// The full command line for opening `target`, including a terminal.
pub fn command(entry: &DesktopEntry, target: &str) -> Result<Vec<String>, String> {
    let arguments =
        arguments(entry, target).ok_or("This application has an invalid command line")?;
    if !program_exists(&arguments[0]) {
        return Err(format!("{} is not installed", arguments[0]));
    }
    if !entry.terminal {
        return Ok(arguments);
    }
    let mut command = terminal().ok_or("No terminal emulator was found for this application")?;
    command.extend(arguments);
    Ok(command)
}

pub fn mime_type(path: &Path) -> String {
    if path.is_dir() {
        return "inode/directory".to_owned();
    }
    mime_guess::from_path(path)
        .first_raw()
        .unwrap_or("application/octet-stream")
        .to_owned()
}

fn handles(entry: &DesktopEntry, mime: &str) -> bool {
    let group = mime.split('/').next().unwrap_or_default();
    entry.mime_types.iter().any(|declared| {
        declared == mime
            || declared.strip_suffix("/*") == Some(group)
            || (group == "text" && declared == "text/plain")
    })
}

/// Reads the default applications for `mime` from the mimeapps.list files.
fn default_ids(mime: &str) -> Vec<String> {
    let desktops: Vec<String> = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|name| !name.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut directories =
        vec![env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))];
    directories.extend(env_dirs("XDG_CONFIG_DIRS", "/etc/xdg"));
    directories.extend(
        data_dirs()
            .into_iter()
            .map(|path| path.join("applications")),
    );
    let mut ids = Vec::new();
    for directory in directories {
        let files = desktops
            .iter()
            .map(|desktop| format!("{desktop}-mimeapps.list"))
            .chain(std::iter::once("mimeapps.list".to_owned()));
        for file in files {
            let Ok(text) = fs::read_to_string(directory.join(file)) else {
                continue;
            };
            let mut in_defaults = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with('[') {
                    in_defaults = line == "[Default Applications]";
                } else if in_defaults
                    && let Some((key, value)) = line.split_once('=')
                    && key.trim() == mime
                {
                    ids.extend(
                        value
                            .split(';')
                            .map(str::trim)
                            .filter(|id| valid_id(id))
                            .map(str::to_owned),
                    );
                }
            }
        }
    }
    ids
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    id: String,
    name: String,
    terminal: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choices {
    mime: String,
    default: Option<String>,
    recommended: Vec<AppInfo>,
    others: Vec<AppInfo>,
}

fn info(entry: DesktopEntry) -> AppInfo {
    AppInfo {
        id: entry.id,
        name: entry.name,
        terminal: entry.terminal,
    }
}

fn target(path: &str) -> Result<&Path, String> {
    let target = Path::new(path);
    if target.is_absolute() && target.symlink_metadata().is_ok() {
        Ok(target)
    } else {
        Err("This item is unavailable".to_owned())
    }
}

/// Lists the applications that can open `path`.
#[tauri::command]
pub async fn applications_for(path: String) -> Result<Choices, String> {
    blocking(move || {
        let mime = mime_type(target(&path)?);
        let entries: Vec<_> = all()
            .into_iter()
            .filter(|entry| {
                split_exec(&entry.exec)
                    .and_then(|words| words.into_iter().next())
                    .is_some_and(|program| program_exists(&program))
            })
            .collect();
        let default = default_ids(&mime)
            .into_iter()
            .find(|id| entries.iter().any(|entry| &entry.id == id));
        let (mut recommended, mut others): (Vec<_>, Vec<_>) = entries
            .into_iter()
            .partition(|entry| handles(entry, &mime) || default.as_ref() == Some(&entry.id));
        others.retain(|entry| !entry.no_display);
        recommended.sort_by_key(|entry| {
            (
                default.as_ref() != Some(&entry.id),
                entry.name.to_lowercase(),
            )
        });
        others.sort_by_key(|entry| entry.name.to_lowercase());
        Ok(Choices {
            mime,
            default,
            recommended: recommended.into_iter().map(info).collect(),
            others: others.into_iter().map(info).collect(),
        })
    })
    .await
}

/// Opens `path` with the application `id` through the launcher helper.
#[tauri::command]
pub async fn open_with(
    launcher: tauri::State<'_, Launcher>,
    id: String,
    path: String,
) -> Result<(), String> {
    let checked = path.clone();
    let id = blocking(move || {
        if !valid_id(&id) {
            return Err("Unknown application".to_owned());
        }
        let entry = find(&id).ok_or("This application is no longer installed")?;
        command(&entry, target(&checked)?.to_str().ok_or("Invalid path")?)?;
        Ok(id)
    })
    .await?;
    launcher
        .open_with(&id, Path::new(&path))
        .map_err(|error| format!("Could not open the file: {error}"))
}

/// Opens a terminal in the directory `path` through the launcher helper.
#[tauri::command]
pub async fn open_terminal(
    launcher: tauri::State<'_, Launcher>,
    path: String,
) -> Result<(), String> {
    let checked = path.clone();
    blocking(move || {
        let directory = Path::new(&checked);
        if !directory.is_absolute() || !directory.is_dir() {
            return Err("This folder is unavailable".to_owned());
        }
        installed_terminal()
            .map(|_| ())
            .ok_or_else(|| "No terminal emulator was found".to_owned())
    })
    .await?;
    launcher
        .open_terminal(Path::new(&path))
        .map_err(|error| format!("Could not open a terminal: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_terminals_in_a_directory() {
        let command = |program: &str, directory: &str| {
            let terminal = TERMINALS
                .iter()
                .find(|terminal| terminal.program == program)
                .unwrap();
            terminal_command(terminal, Path::new(directory))
        };
        assert_eq!(
            command("foot", "/tmp/a b").unwrap(),
            ["foot", "--working-directory=/tmp/a b"]
        );
        assert_eq!(
            command("wezterm", "/tmp").unwrap(),
            ["wezterm", "start", "--cwd=/tmp"]
        );
        assert_eq!(
            command("konsole", "/tmp").unwrap(),
            ["konsole", "--workdir", "/tmp"]
        );
        assert_eq!(command("xterm", "/tmp").unwrap(), ["xterm"]);
        assert_eq!(command("foot", "relative"), None);
    }

    const EDITOR: &str = r#"[Desktop Entry]
Type=Application
Name=Text Editor
Name[ja]=テキストエディター
Exec=sh -c "echo \\"%f\\"" --name %c %U
Icon=editor
MimeType=text/plain;application/json;
Terminal=false

[Desktop Action new-window]
Name=New Window
Exec=other
"#;

    fn editor() -> DesktopEntry {
        parse_text(
            EDITOR,
            Path::new("/usr/share/applications/editor.desktop"),
            "editor.desktop".to_owned(),
            &["ja_JP".to_owned(), "ja".to_owned()],
        )
        .unwrap()
    }

    #[test]
    fn parses_the_desktop_entry_section() {
        let entry = editor();
        assert_eq!(entry.name, "テキストエディター");
        assert_eq!(entry.exec, r#"sh -c "echo \"%f\"" --name %c %U"#);
        assert_eq!(entry.mime_types, ["text/plain", "application/json"]);
        assert!(!entry.terminal);
        assert!(handles(&entry, "text/x-rust"));
        assert!(handles(&entry, "application/json"));
        assert!(!handles(&entry, "image/png"));
        let link = "[Desktop Entry]\nType=Link\nName=Site\nURL=https://example.com\n";
        assert!(parse_text(link, Path::new("/x"), "x.desktop".to_owned(), &[]).is_none());
        let hidden = "[Desktop Entry]\nType=Application\nName=A\nExec=a\nHidden=true\n";
        assert!(parse_text(hidden, Path::new("/x"), "x.desktop".to_owned(), &[]).is_none());
    }

    #[test]
    fn expands_field_codes() {
        let entry = editor();
        assert_eq!(
            arguments(&entry, "/tmp/a b.txt").unwrap(),
            [
                "sh",
                "-c",
                "echo \"/tmp/a b.txt\"",
                "--name",
                "テキストエディター",
                "file:///tmp/a%20b.txt"
            ]
        );
        let plain = DesktopEntry {
            exec: "viewer --new-window".to_owned(),
            ..entry
        };
        assert_eq!(
            arguments(&plain, "/tmp/x").unwrap(),
            ["viewer", "--new-window", "/tmp/x"]
        );
        assert_eq!(split_exec("a \"unterminated"), None);
        assert_eq!(unescape(r"a\sb\\c"), r"a b\c");
    }

    #[test]
    fn validates_ids() {
        assert!(valid_id("org.gnome.TextEditor.desktop"));
        assert!(valid_id("kde-org.kde.kate.desktop"));
        for id in [
            "../x.desktop",
            "a/b.desktop",
            "x",
            ".desktop",
            "a b.desktop",
        ] {
            assert!(!valid_id(id), "{id}");
        }
    }
}
