// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Finding the conversion engines. Convert links none of them: each is a
//! separate program the user installs from their own distro (DECISIONS D3).
//! Inside a Flatpak, every engine runs on the host through
//! `flatpak-spawn --host` (D14).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineId {
    Ffmpeg,
    ImageMagick,
    Pandoc,
    LibreOffice,
    Heif,
}

impl EngineId {
    pub const ALL: [EngineId; 5] = [
        EngineId::Ffmpeg,
        EngineId::ImageMagick,
        EngineId::Pandoc,
        EngineId::LibreOffice,
        EngineId::Heif,
    ];

    pub fn name(self) -> &'static str {
        match self {
            EngineId::Ffmpeg => "FFmpeg",
            EngineId::ImageMagick => "ImageMagick",
            EngineId::Pandoc => "Pandoc",
            EngineId::LibreOffice => "LibreOffice",
            EngineId::Heif => "libheif tools",
        }
    }

    pub fn purpose(self) -> &'static str {
        match self {
            EngineId::Ffmpeg => "Video and audio",
            EngineId::ImageMagick => "Images and image PDFs",
            EngineId::Pandoc => "Markdown and text documents",
            EngineId::LibreOffice => "Word, ODT and RTF to PDF",
            EngineId::Heif => "iPhone HEIC photos",
        }
    }

    pub fn licence(self) -> &'static str {
        match self {
            EngineId::Ffmpeg => "LGPL-2.1-or-later or GPL, depending on the build",
            EngineId::ImageMagick => "ImageMagick License (Apache-2.0 style)",
            EngineId::Pandoc => "GPL-2.0-or-later",
            EngineId::LibreOffice => "MPL-2.0",
            EngineId::Heif => "LGPL-3.0 (library) / MIT (tools)",
        }
    }
}

/// How to start an engine: the program plus any fixed leading arguments
/// (e.g. `flatpak run org.libreoffice.LibreOffice`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Launcher {
    pub program: String,
    pub prefix: Vec<String>,
}

impl Launcher {
    pub fn plain(program: impl Into<String>) -> Launcher {
        Launcher { program: program.into(), prefix: Vec::new() }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct FfmpegCaps {
    pub encoders: BTreeSet<String>,
    /// The H.264 encoder that actually opened in a test encode. Listed is not
    /// enough: Rocky's libopenh264 is a stub until Cisco's library is
    /// installed, and NVENC needs an NVIDIA driver (D9).
    pub h264_working: Option<String>,
}

impl FfmpegCaps {
    pub fn has(&self, enc: &str) -> bool {
        self.encoders.contains(enc)
    }
    /// The H.264 encoder Convert will use (D9).
    pub fn h264(&self) -> Option<&str> {
        self.h264_working.as_deref()
    }
    pub fn aac(&self) -> Option<&'static str> {
        ["aac", "libfdk_aac"].into_iter().find(|e| self.has(e))
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Engines {
    pub ffmpeg: Option<Launcher>,
    pub ffprobe: Option<Launcher>,
    pub ffmpeg_caps: FfmpegCaps,
    pub magick: Option<Launcher>,
    /// ImageMagick 7 uses `magick`; 6 uses `convert`.
    pub magick_is_v6: bool,
    pub magick_heic: bool,
    pub pandoc: Option<Launcher>,
    pub soffice: Option<Launcher>,
    pub heif_dec: Option<Launcher>,
}

impl Engines {
    pub fn has(&self, id: EngineId) -> bool {
        match id {
            EngineId::Ffmpeg => self.ffmpeg.is_some() && self.ffprobe.is_some(),
            EngineId::ImageMagick => self.magick.is_some(),
            EngineId::Pandoc => self.pandoc.is_some(),
            EngineId::LibreOffice => self.soffice.is_some(),
            EngineId::Heif => self.heif_dec.is_some() || self.magick_heic,
        }
    }

    pub fn launcher_text(&self, id: EngineId) -> Option<String> {
        let l = match id {
            EngineId::Ffmpeg => self.ffmpeg.as_ref(),
            EngineId::ImageMagick => self.magick.as_ref(),
            EngineId::Pandoc => self.pandoc.as_ref(),
            EngineId::LibreOffice => self.soffice.as_ref(),
            EngineId::Heif => self.heif_dec.as_ref().or(self.magick.as_ref().filter(|_| self.magick_heic)),
        }?;
        let mut s = l.program.clone();
        for p in &l.prefix {
            s.push(' ');
            s.push_str(p);
        }
        Some(s)
    }

    /// Detects everything. Cheap enough to call at start-up and on "Check again".
    pub fn detect() -> Engines {
        let mut e = Engines::default();
        if let Some(p) = find_program("ffmpeg") {
            e.ffmpeg_caps = ffmpeg_caps(&p);
            e.ffmpeg = Some(Launcher::plain(p));
        }
        e.ffprobe = find_program("ffprobe").map(Launcher::plain);
        if let Some(p) = find_program("magick") {
            e.magick = Some(Launcher::plain(p));
        } else if let Some(p) = find_program("convert") {
            // `convert` is a common name; only accept ImageMagick's.
            if output_contains(&Launcher::plain(p.clone()), &["-version"], "ImageMagick") {
                e.magick = Some(Launcher::plain(p));
                e.magick_is_v6 = true;
            }
        }
        if let Some(m) = &e.magick {
            e.magick_heic = magick_has_heic(m, e.magick_is_v6);
        }
        e.pandoc = find_program("pandoc").map(Launcher::plain);
        e.soffice = find_libreoffice();
        e.heif_dec = find_program("heif-dec").or_else(|| find_program("heif-convert")).map(Launcher::plain);
        e
    }
}

pub fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// A `Command` for a host program, wrapped for Flatpak when needed, and with
/// the AppImage's GTK environment removed so engines (LibreOffice above all)
/// load the host's own libraries and settings, not ours (D17).
pub fn host_command(program: &str) -> Command {
    let mut c = if in_flatpak() {
        let mut c = Command::new("flatpak-spawn");
        c.arg("--host").arg("--watch-bus").arg(program);
        c
    } else {
        Command::new(program)
    };
    clean_appimage_env(&mut c);
    c
}

/// Variables linuxdeploy's AppRun and GTK hook set for the bundled GTK.
const APPIMAGE_VARS: [&str; 14] = [
    "GTK_DATA_PREFIX", "GTK_THEME", "GDK_BACKEND", "GTK_EXE_PREFIX", "GTK_PATH", "GTK_IM_MODULE_FILE",
    "GDK_PIXBUF_MODULE_FILE", "GSETTINGS_SCHEMA_DIR", "GI_TYPELIB_PATH", "GIO_MODULE_DIR",
    "GIO_EXTRA_MODULES", "PYTHONHOME", "PYTHONPATH", "PERLLIB",
];

pub fn clean_appimage_env(c: &mut Command) {
    let Some(appdir) = std::env::var_os("APPDIR").map(|d| d.to_string_lossy().into_owned()) else { return };
    if appdir.is_empty() {
        return;
    }
    for v in APPIMAGE_VARS {
        c.env_remove(v);
    }
    for v in ["PATH", "LD_LIBRARY_PATH", "XDG_DATA_DIRS", "QT_PLUGIN_PATH"] {
        if let Ok(val) = std::env::var(v) {
            let kept = strip_appdir(&val, &appdir);
            if kept.is_empty() {
                c.env_remove(v);
            } else {
                c.env(v, kept);
            }
        }
    }
}

pub fn strip_appdir(list: &str, appdir: &str) -> String {
    list.split(':').filter(|e| !e.is_empty() && !e.starts_with(appdir)).collect::<Vec<_>>().join(":")
}

/// Looks a program up on the (host) PATH. Returns its name or full path.
pub fn find_program(name: &str) -> Option<String> {
    if in_flatpak() {
        let out = Command::new("flatpak-spawn")
            .args(["--host", "sh", "-c", &format!("command -v {name}")])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        return if out.status.success() && !s.is_empty() { Some(s) } else { None };
    }
    let path = std::env::var_os("PATH")?;
    let appdir = std::env::var("APPDIR").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        // Inside an AppImage, never pick up a program from the AppImage itself.
        if !appdir.is_empty() && dir.starts_with(&appdir) {
            continue;
        }
        let cand = dir.join(name);
        if is_executable(&cand) {
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

fn run_capture(l: &Launcher, args: &[&str]) -> Option<String> {
    let mut c = host_command(&l.program);
    c.args(&l.prefix).args(args).stdin(Stdio::null()).stderr(Stdio::piped());
    let out = c.output().ok()?;
    let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
    s.push_str(&String::from_utf8_lossy(&out.stderr));
    Some(s)
}

fn output_contains(l: &Launcher, args: &[&str], needle: &str) -> bool {
    run_capture(l, args).map(|s| s.contains(needle)).unwrap_or(false)
}

fn ffmpeg_caps(program: &str) -> FfmpegCaps {
    let mut caps = FfmpegCaps::default();
    if let Some(s) = run_capture(&Launcher::plain(program), &["-hide_banner", "-encoders"]) {
        caps.encoders = parse_encoders(&s);
    }
    for enc in H264_ORDER {
        if caps.has(enc) && encoder_opens(program, enc) {
            caps.h264_working = Some(enc.to_string());
            break;
        }
    }
    caps
}

/// Best first: x264 (quality per bit, two-pass), NVIDIA's encoder, then OpenH264.
pub const H264_ORDER: [&str; 3] = ["libx264", "h264_nvenc", "libopenh264"];

/// Encodes a fifth of a second of black to nowhere. True if the encoder opened.
fn encoder_opens(program: &str, enc: &str) -> bool {
    let mut c = host_command(program);
    c.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=black:s=256x144:d=0.2", "-c:v", enc, "-f", "null", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c.status().map(|s| s.success()).unwrap_or(false)
}

/// Parses `ffmpeg -encoders`: lines like ` V....D libx264   libx264 H.264 ...`.
pub fn parse_encoders(text: &str) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let mut started = false;
    for line in text.lines() {
        if line.trim_start().starts_with("------") {
            started = true;
            continue;
        }
        if !started {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(flags), Some(name)) = (parts.next(), parts.next()) else { continue };
        if flags.len() == 6 && flags.chars().next().is_some_and(|c| "VAS".contains(c)) {
            set.insert(name.to_string());
        }
    }
    set
}

fn magick_has_heic(m: &Launcher, v6: bool) -> bool {
    let args: &[&str] = if v6 { &["-list", "format"] } else { &["-list", "format"] };
    let Some(s) = run_capture(m, args) else { return false };
    s.lines().any(|l| {
        let t = l.trim_start();
        (t.starts_with("HEIC") || t.starts_with("HEIF")) && t.contains("rw")
    })
}

fn find_libreoffice() -> Option<Launcher> {
    for name in ["soffice", "libreoffice"] {
        if let Some(p) = find_program(name) {
            return Some(Launcher::plain(p));
        }
    }
    // Official tarball/RPM installs (common on Rocky 10, which has no LibreOffice package).
    if !in_flatpak() {
        if let Ok(rd) = std::fs::read_dir("/opt") {
            let mut dirs: Vec<PathBuf> = rd.flatten().map(|d| d.path()).collect();
            dirs.sort();
            for d in dirs.into_iter().rev() {
                let n = d.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                if n.starts_with("libreoffice") {
                    let s = d.join("program/soffice");
                    if is_executable(&s) {
                        return Some(Launcher::plain(s.to_string_lossy()));
                    }
                }
            }
        }
    }
    // Flathub LibreOffice (has host file access, so it can read and write our files).
    if let Some(fp) = find_program("flatpak") {
        let ok = Command::new(&fp)
            .args(["info", "org.libreoffice.LibreOffice"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Some(Launcher {
                program: fp,
                prefix: vec!["run".into(), "--command=soffice".into(), "org.libreoffice.LibreOffice".into()],
            });
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Install hints

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Distro {
    El,
    Fedora,
    Debian,
    Arch,
    Unknown,
}

impl Distro {
    pub fn detect() -> Distro {
        let text = std::fs::read_to_string("/run/host/os-release")
            .or_else(|_| std::fs::read_to_string("/etc/os-release"))
            .unwrap_or_default();
        Distro::from_os_release(&text)
    }

    pub fn from_os_release(text: &str) -> Distro {
        let mut ids = String::new();
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("ID=").or_else(|| line.strip_prefix("ID_LIKE=")) {
                ids.push(' ');
                ids.push_str(&v.trim_matches('"').to_lowercase());
            }
        }
        let has = |w: &str| ids.split_whitespace().any(|x| x == w);
        if has("fedora") && !has("rhel") && !has("centos") {
            Distro::Fedora
        } else if has("rhel") || has("centos") || has("rocky") || has("almalinux") {
            Distro::El
        } else if has("debian") || has("ubuntu") {
            Distro::Debian
        } else if has("arch") {
            Distro::Arch
        } else {
            Distro::Unknown
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Distro::El => "Rocky / RHEL / Alma 10",
            Distro::Fedora => "Fedora",
            Distro::Debian => "Debian / Ubuntu",
            Distro::Arch => "Arch",
            Distro::Unknown => "your distro",
        }
    }
}

/// The command that installs an engine, as the user would type it (D12).
pub fn install_command(d: Distro, id: EngineId) -> String {
    use EngineId::*;
    match d {
        Distro::El => match id {
            Ffmpeg => "sudo dnf install epel-release && sudo dnf install ffmpeg-free".into(),
            ImageMagick => "sudo dnf install epel-release && sudo dnf install ImageMagick".into(),
            Pandoc => "sudo dnf install epel-release && sudo dnf install pandoc".into(),
            Heif => "sudo dnf install epel-release && sudo dnf install libheif-tools".into(),
            LibreOffice => "flatpak install flathub org.libreoffice.LibreOffice".into(),
        },
        Distro::Fedora => match id {
            Ffmpeg => "sudo dnf install ffmpeg-free".into(),
            ImageMagick => "sudo dnf install ImageMagick".into(),
            Pandoc => "sudo dnf install pandoc".into(),
            Heif => "sudo dnf install libheif-tools".into(),
            LibreOffice => "sudo dnf install libreoffice-writer".into(),
        },
        Distro::Debian => match id {
            Ffmpeg => "sudo apt install ffmpeg".into(),
            ImageMagick => "sudo apt install imagemagick".into(),
            Pandoc => "sudo apt install pandoc".into(),
            Heif => "sudo apt install libheif-examples".into(),
            LibreOffice => "sudo apt install libreoffice-writer-nogui".into(),
        },
        Distro::Arch => match id {
            Ffmpeg => "sudo pacman -S ffmpeg".into(),
            ImageMagick => "sudo pacman -S imagemagick".into(),
            Pandoc => "sudo pacman -S pandoc-cli".into(),
            Heif => "sudo pacman -S libheif".into(),
            LibreOffice => "sudo pacman -S libreoffice-fresh".into(),
        },
        Distro::Unknown => format!("Install {} with your package manager", id.name()),
    }
}

/// Codec notice text: shown only when FFmpeg has no H.264 encoder, and only
/// as information. Convert never installs or bundles codecs (D10).
pub fn h264_notice(d: Distro) -> String {
    let how = match d {
        Distro::El => "On Rocky/RHEL 10, the EPEL build (ffmpeg-free) leaves out x264 for patent reasons. \
With an NVIDIA card and its driver installed, its encoder (NVENC) works with ffmpeg-free and this notice goes away. \
Otherwise, RPM Fusion's full FFmpeg replaces it:\n\
sudo dnf install epel-release\n\
sudo dnf install rpmfusion-free-release\n\
sudo dnf install --allowerasing ffmpeg\n\
(On RHEL, set up RPM Fusion from rpmfusion.org/Configuration instead of the second command.)",
        Distro::Fedora => "Fedora's ffmpeg-free leaves out H.264. Either enable Cisco's OpenH264 \
(sudo dnf config-manager setopt fedora-cisco-openh264.enabled=1 && sudo dnf install openh264), \
or swap to RPM Fusion's full FFmpeg (sudo dnf install --allowerasing ffmpeg after enabling RPM Fusion Free).",
        Distro::Debian => "Debian and Ubuntu's ffmpeg already includes H.264; try reinstalling ffmpeg.",
        Distro::Arch => "Arch's ffmpeg already includes H.264; try reinstalling ffmpeg.",
        Distro::Unknown => "Install an FFmpeg build that includes libx264 or libopenh264.",
    };
    format!(
        "Your FFmpeg has no H.264 video encoder, so the MP4 goals can't run. \
H.264 is covered by patents in some countries, which is why some distros ship without it. \
Phosphor Convert never downloads or bundles codecs; whether to add them is your choice.\n\n{how}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoders_parse() {
        let text = "Encoders:\n V..... = Video\n ------\n V....D libx264              libx264 H.264\n A....D aac                  AAC\n A....D libmp3lame           MP3\n";
        let s = parse_encoders(text);
        assert!(s.contains("libx264") && s.contains("aac") && s.contains("libmp3lame"));
        assert_eq!(s.len(), 3);
    }

    #[test]
    fn appimage_paths_are_stripped() {
        assert_eq!(strip_appdir("/tmp/.mount_X/usr/bin:/usr/bin:/bin", "/tmp/.mount_X"), "/usr/bin:/bin");
        assert_eq!(strip_appdir("/tmp/.mount_X/usr/lib", "/tmp/.mount_X"), "");
    }

    #[test]
    fn distro_detection() {
        assert_eq!(Distro::from_os_release("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n"), Distro::El);
        assert_eq!(Distro::from_os_release("ID=fedora\n"), Distro::Fedora);
        assert_eq!(Distro::from_os_release("ID=debian\n"), Distro::Debian);
        assert_eq!(Distro::from_os_release("ID=ubuntu\nID_LIKE=debian\n"), Distro::Debian);
        assert_eq!(Distro::from_os_release("ID=arch\n"), Distro::Arch);
        assert_eq!(Distro::from_os_release("ID=almalinux\nID_LIKE=\"rhel centos fedora\"\n"), Distro::El);
        assert_eq!(Distro::from_os_release("ID=nixos\n"), Distro::Unknown);
    }

    #[test]
    fn h264_choice() {
        let mut c = FfmpegCaps::default();
        c.encoders.insert("libopenh264".into());
        assert_eq!(c.h264(), None, "listed but untested is not usable");
        c.h264_working = Some("h264_nvenc".into());
        assert_eq!(c.h264(), Some("h264_nvenc"));
        assert_eq!(H264_ORDER[0], "libx264");
    }
}
