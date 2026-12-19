// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! The ten goals (D5). People pick what they want, not a format.

use crate::media::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    Small,
    Phone,
    Pdf,
    Mp3,
    Jpg,
    Web,
    DocPdf,
    Clip,
    HeicJpg,
    Docx,
}

/// Which option controls a goal shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    TargetSize,
    MaxEdge,
    ClipRange,
    Strip,
}

impl Goal {
    pub const ALL: [Goal; 10] = [
        Goal::Small,
        Goal::Phone,
        Goal::Pdf,
        Goal::Mp3,
        Goal::Jpg,
        Goal::Web,
        Goal::DocPdf,
        Goal::Clip,
        Goal::HeicJpg,
        Goal::Docx,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Goal::Small => "small",
            Goal::Phone => "phone",
            Goal::Pdf => "pdf",
            Goal::Mp3 => "mp3",
            Goal::Jpg => "jpg",
            Goal::Web => "web",
            Goal::DocPdf => "doc_pdf",
            Goal::Clip => "clip",
            Goal::HeicJpg => "heic_jpg",
            Goal::Docx => "docx",
        }
    }

    pub fn from_id(id: &str) -> Option<Goal> {
        Goal::ALL.into_iter().find(|g| g.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Goal::Small => "Smaller for email or Discord",
            Goal::Phone => "Plays on any phone",
            Goal::Pdf => "Make it a PDF",
            Goal::Mp3 => "Pull the audio out",
            Goal::Jpg => "Make it a JPG",
            Goal::Web => "Shrink for the web",
            Goal::DocPdf => "Word or ODT to PDF",
            Goal::Clip => "Short clip for chat",
            Goal::HeicJpg => "iPhone photo to JPG",
            Goal::Docx => "Text to a Word document",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Goal::Small => "Video squeezed under a size limit",
            Goal::Phone => "MP4 / M4A that every phone plays",
            Goal::Pdf => "Photos, scans, Markdown and documents",
            Goal::Mp3 => "MP3 from a video or any audio file",
            Goal::Jpg => "PNG, WebP, GIF, TIFF and more",
            Goal::Web => "Smaller pictures, data removed",
            Goal::DocPdf => "DOC, DOCX, ODT and RTF",
            Goal::Clip => "Silent, looping MP4 instead of a GIF",
            Goal::HeicJpg => "HEIC / HEIF to JPG",
            Goal::Docx => "Markdown or plain text to DOCX",
        }
    }

    /// Kinds this goal takes.
    pub fn accepts(self) -> &'static [Kind] {
        match self {
            Goal::Small | Goal::Clip => &[Kind::Video],
            Goal::Phone | Goal::Mp3 => &[Kind::Video, Kind::Audio],
            Goal::Pdf => &[Kind::Image, Kind::Heic, Kind::Office, Kind::Text],
            Goal::Jpg | Goal::Web => &[Kind::Image, Kind::Heic],
            Goal::DocPdf => &[Kind::Office],
            Goal::HeicJpg => &[Kind::Heic],
            Goal::Docx => &[Kind::Text],
        }
    }

    pub fn accepts_kind(self, k: Kind) -> bool {
        self.accepts().contains(&k)
    }

    pub fn options(self) -> &'static [OptionKind] {
        match self {
            Goal::Small => &[OptionKind::TargetSize, OptionKind::Strip],
            Goal::Phone | Goal::Jpg | Goal::Pdf | Goal::HeicJpg => &[OptionKind::Strip],
            Goal::Mp3 => &[OptionKind::Strip],
            Goal::Web => &[OptionKind::MaxEdge],
            Goal::Clip => &[OptionKind::ClipRange, OptionKind::Strip],
            Goal::DocPdf | Goal::Docx => &[],
        }
    }

    /// Hidden data (GPS, camera, creation tool) is removed by default, except
    /// for music, where the tags are the point (D8).
    pub fn default_strip(self) -> bool {
        !matches!(self, Goal::Mp3)
    }

    /// Plain description of the output, shown under "Advanced".
    pub fn format_note(self) -> &'static str {
        match self {
            Goal::Small => "MP4 · H.264 video sized to fit (two-pass with x264) · AAC 96 kb/s audio",
            Goal::Phone => "MP4 · H.264 High, long edge ≤ 1920, ≤ 60 fps · AAC 160 kb/s · fast start. Audio-only files become M4A (AAC 192 kb/s)",
            Goal::Pdf => "Images: JPEG quality 92 on a Letter or A4 page. Markdown: Pandoc → DOCX → LibreOffice PDF. Documents: LibreOffice PDF",
            Goal::Mp3 => "MP3 · LAME VBR quality 2 (about 190 kb/s) · ID3v2.3 tags",
            Goal::Jpg => "JPEG quality 92 · transparency filled with white · rotated upright",
            Goal::Web => "Long edge shrunk to the size you pick (never enlarged) · JPEG 82 progressive, PNG and WebP keep their format · metadata removed",
            Goal::DocPdf => "PDF from LibreOffice, run headless with its own throw-away profile",
            Goal::Clip => "MP4 · H.264, no sound, long edge ≤ 1280, ≤ 30 fps · fast start",
            Goal::HeicJpg => "JPEG quality 92 · rotated upright",
            Goal::Docx => "DOCX from Pandoc (Markdown reader)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Options {
    /// Goal Small: the limit in megabytes (1 MB = 1,000,000 bytes).
    pub target_mb: u32,
    /// Goal Web: longest edge in pixels.
    pub max_edge: u32,
    /// Goal Clip: start and length in seconds.
    pub clip_start: f64,
    pub clip_len: f64,
    /// Remove location, camera and other hidden data.
    pub strip: bool,
}

impl Options {
    pub fn defaults_for(goal: Goal) -> Options {
        Options { target_mb: 10, max_edge: 1920, clip_start: 0.0, clip_len: 10.0, strip: goal.default_strip() }
    }
}

pub const TARGET_SIZES: [(u32, &str); 4] =
    [(8, "8 MB"), (10, "10 MB — Discord"), (25, "25 MB — most email"), (50, "50 MB")];
pub const MAX_EDGES: [(u32, &str); 3] = [(1280, "1280 px — small"), (1920, "1920 px — full HD"), (2560, "2560 px — large")];
pub const CLIP_LENGTHS: [(f64, &str); 4] = [(6.0, "6 seconds"), (10.0, "10 seconds"), (15.0, "15 seconds"), (30.0, "30 seconds")];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_unique_goals() {
        let mut ids: Vec<_> = Goal::ALL.iter().map(|g| g.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 10);
        for g in Goal::ALL {
            assert_eq!(Goal::from_id(g.id()), Some(g));
            assert!(!g.accepts().is_empty());
        }
    }

    #[test]
    fn music_keeps_tags_by_default() {
        assert!(!Options::defaults_for(Goal::Mp3).strip);
        assert!(Options::defaults_for(Goal::Phone).strip);
    }
}
