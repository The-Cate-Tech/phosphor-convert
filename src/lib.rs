// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Dennis Walter Godowsky
//! Phosphor Convert's engine-independent core. The GTK window lives in the
//! binary (src/main.rs, src/ui.rs); everything here is testable headless.

pub mod bus;
pub mod engines;
pub mod goals;
pub mod media;
pub mod pdfwrap;
pub mod plan;
pub mod runner;
pub mod selftest;
pub mod settings;

pub const APP_ID: &str = "io.github.the_cate_tech.PhosphorConvert";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
