//! Pictures attached to a message. A picture shows in the input as a tag such as
//! `[Image #1]`; the session keeps the file each number stands for and sends the
//! files with the message.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The file endings taken as pictures.
const ENDINGS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];

/// The tag that stands for picture `number` in the input.
pub fn image_tag(number: usize) -> String {
    format!("[Image #{number}]")
}

/// The picture numbers tagged in a text, in order.
pub fn tagged_numbers(text: &str) -> Vec<usize> {
    text.split("[Image #").skip(1).filter_map(|rest| rest.split_once(']').and_then(|(digits, _)| digits.parse().ok())).collect()
}

/// How many characters before `cursor` make one whole tag; 0 when none ends there.
pub fn tag_before(chars: &[char], cursor: usize) -> usize {
    let before: String = chars[..cursor.min(chars.len())].iter().collect();
    let Some(start) = before.rfind("[Image #") else { return 0 };
    let tag = &before[start..];
    let number = tag.strip_prefix("[Image #").and_then(|rest| rest.strip_suffix(']'));
    if number.is_some_and(|digits| !digits.is_empty() && digits.chars().all(|digit| digit.is_ascii_digit())) { tag.chars().count() } else { 0 }
}

/// The pictures a pasted text names, when the text is nothing but picture files
/// (as dragging files into a terminal pastes them); empty otherwise.
pub fn image_paths(text: &str) -> Vec<PathBuf> {
    let paths: Vec<PathBuf> = words(text.trim()).into_iter().map(|word| PathBuf::from(word.strip_prefix("file://").unwrap_or(&word))).collect();
    if !paths.is_empty() && paths.iter().all(|path| is_image(path)) { paths } else { Vec::new() }
}

fn is_image(path: &Path) -> bool {
    let ending = path.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    ending.is_some_and(|ending| ENDINGS.contains(&ending.as_str())) && path.is_file()
}

/// Split as a shell does: spaces part words, except inside quotes or after a backslash
/// (not on Windows, where a backslash parts folders and a dragged path comes in quotes).
fn words(text: &str) -> Vec<String> {
    let (mut words, mut word, mut quote, mut chars) = (Vec::new(), String::new(), None, text.chars());
    while let Some(character) = chars.next() {
        match (character, quote) {
            ('\\', None) if !cfg!(windows) => word.extend(chars.next()),
            ('\'' | '"', None) => quote = Some(character),
            (_, Some(open)) if character == open => quote = None,
            (_, None) if character.is_whitespace() => words.extend((!word.is_empty()).then(|| std::mem::take(&mut word))),
            _ => word.push(character),
        }
    }
    words.extend((!word.is_empty()).then_some(word));
    words
}

/// Save the picture on the clipboard as a PNG file. False when the clipboard holds no picture.
pub fn clipboard_image(file: &Path) -> bool {
    let target = file.to_string_lossy().into_owned();
    let saved = if cfg!(target_os = "macos") {
        run("osascript", &mac_script(&target), None)
    } else if cfg!(windows) {
        let script = "$i = Get-Clipboard -Format Image; if ($i) { $i.Save($env:TRITON_CLIPBOARD_FILE) } else { exit 1 }";
        run("powershell", &["-NoProfile".to_string(), "-Command".to_string(), script.to_string()], Some(("TRITON_CLIPBOARD_FILE", &target)))
    } else {
        save_output("wl-paste", &["--type", "image/png"], file) || save_output("xclip", &["-selection", "clipboard", "-t", "image/png", "-o"], file)
    };
    saved && std::fs::metadata(file).is_ok_and(|meta| meta.len() > 0)
}

fn mac_script(target: &str) -> Vec<String> {
    let lines = [
        "on run argv",
        "set f to open for access POSIX file (item 1 of argv) with write permission",
        "set eof f to 0",
        "try",
        "write (the clipboard as «class PNGf») to f",
        "on error",
        "close access f",
        "error number 1",
        "end try",
        "close access f",
        "end run",
    ];
    let mut args: Vec<String> = lines.into_iter().flat_map(|line| ["-e".to_string(), line.to_string()]).collect();
    args.extend(["--".to_string(), target.to_string()]);
    args
}

fn run(program: &str, args: &[String], extra_env: Option<(&str, &str)>) -> bool {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some((key, value)) = extra_env {
        command.env(key, value);
    }
    command.status().is_ok_and(|status| status.success())
}

fn save_output(program: &str, args: &[&str], file: &Path) -> bool {
    let output = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
    output.is_ok_and(|output| output.status.success() && !output.stdout.is_empty() && std::fs::write(file, output.stdout).is_ok())
}
