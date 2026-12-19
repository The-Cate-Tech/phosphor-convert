// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! What a file is. The extension decides the kind; for video and audio,
//! ffprobe adds the duration (needed for the size maths and progress).

use crate::engines::{host_command, Engines};
use std::path::Path;
use std::process::Stdio;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Video,
    Audio,
    Image,
    Heic,
    Office,
    Text,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Video => "Video",
            Kind::Audio => "Audio",
            Kind::Image => "Image",
            Kind::Heic => "HEIC photo",
            Kind::Office => "Document",
            Kind::Text => "Text / Markdown",
            Kind::Other => "Unknown",
        }
    }
}

pub fn kind_of(path: &Path) -> Kind {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "flv" | "mts" | "m2ts" | "3gp" | "mpg"
        | "mpeg" | "ts" | "ogv" | "mxf" => Kind::Video,
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wma" | "aiff" | "aif" | "alac" => {
            Kind::Audio
        }
        "jpg" | "jpeg" | "png" | "webp" | "bmp" | "tif" | "tiff" | "gif" | "avif" | "jxl" | "ico" => Kind::Image,
        "heic" | "heif" | "hif" => Kind::Heic,
        "doc" | "docx" | "odt" | "rtf" | "wpd" | "pages" => Kind::Office,
        "md" | "markdown" | "txt" | "text" => Kind::Text,
        _ => Kind::Other,
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Probe {
    pub duration: Option<f64>,
    pub has_video: bool,
    pub has_audio: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct FileInfo {
    pub path: String,
    pub kind: Kind,
    pub size_bytes: u64,
    pub probe: Option<Probe>,
}

impl FileInfo {
    pub fn summary(&self) -> String {
        let mut parts = vec![self.kind.label().to_string()];
        if let Some(d) = self.probe.as_ref().and_then(|p| p.duration) {
            parts.push(format_duration(d));
        }
        if let Some(p) = &self.probe {
            if let (Some(w), Some(h)) = (p.width, p.height) {
                parts.push(format!("{w}×{h}"));
            }
        }
        parts.push(format_size(self.size_bytes));
        parts.join(" · ")
    }
}

pub fn inspect(path: &Path, engines: &Engines) -> FileInfo {
    let kind = kind_of(path);
    let size_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let probe = match kind {
        Kind::Video | Kind::Audio => ffprobe(path, engines),
        _ => None,
    };
    FileInfo { path: path.to_string_lossy().into_owned(), kind, size_bytes, probe }
}

pub fn ffprobe(path: &Path, engines: &Engines) -> Option<Probe> {
    let l = engines.ffprobe.as_ref()?;
    let out = host_command(&l.program)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_ffprobe(&String::from_utf8_lossy(&out.stdout))
}

pub fn parse_ffprobe(json: &str) -> Option<Probe> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let mut p = Probe::default();
    p.duration = v["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|d| *d > 0.0);
    if let Some(streams) = v["streams"].as_array() {
        for s in streams {
            match s["codec_type"].as_str() {
                Some("video") => {
                    // Cover art in an audio file is a "video" stream with one frame.
                    if s["disposition"]["attached_pic"].as_i64() == Some(1) {
                        continue;
                    }
                    if !p.has_video {
                        p.has_video = true;
                        p.width = s["width"].as_u64().map(|x| x as u32);
                        p.height = s["height"].as_u64().map(|x| x as u32);
                        if p.duration.is_none() {
                            p.duration = s["duration"].as_str().and_then(|x| x.parse().ok());
                        }
                    }
                }
                Some("audio") => p.has_audio = true,
                _ => {}
            }
        }
    }
    Some(p)
}

pub fn format_duration(secs: f64) -> String {
    let t = secs.round() as u64;
    let (h, m, s) = (t / 3600, (t % 3600) / 60, t % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000.0 && i < UNITS.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else if v < 10.0 {
        format!("{v:.1} {}", UNITS[i])
    } else {
        format!("{v:.0} {}", UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(kind_of(Path::new("/a/b/Clip.MOV")), Kind::Video);
        assert_eq!(kind_of(Path::new("x.heic")), Kind::Heic);
        assert_eq!(kind_of(Path::new("x.DOCX")), Kind::Office);
        assert_eq!(kind_of(Path::new("notes.md")), Kind::Text);
        assert_eq!(kind_of(Path::new("song.flac")), Kind::Audio);
        assert_eq!(kind_of(Path::new("noext")), Kind::Other);
    }

    #[test]
    fn probe_parse() {
        let j = r#"{"streams":[{"codec_type":"video","width":1920,"height":1080},
            {"codec_type":"audio"}],"format":{"duration":"62.5"}}"#;
        let p = parse_ffprobe(j).unwrap();
        assert_eq!(p.duration, Some(62.5));
        assert!(p.has_video && p.has_audio);
        assert_eq!((p.width, p.height), (Some(1920), Some(1080)));
    }

    #[test]
    fn cover_art_is_not_video() {
        let j = r#"{"streams":[{"codec_type":"audio"},{"codec_type":"video","width":500,"height":500,
            "disposition":{"attached_pic":1}}],"format":{"duration":"200"}}"#;
        let p = parse_ffprobe(j).unwrap();
        assert!(!p.has_video && p.has_audio);
    }

    #[test]
    fn formatting() {
        assert_eq!(format_duration(62.4), "1:02");
        assert_eq!(format_duration(3725.0), "1:02:05");
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1_500_000), "1.5 MB");
        assert_eq!(format_size(184_000_000), "184 MB");
    }
}
