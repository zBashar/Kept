//! Kept, a file explorer for Windows. The README says what each file does.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]

pub mod app;
pub mod kit;
pub mod archive;
pub mod bin;
pub mod device;
pub mod net;
pub mod ftp;
pub mod base;
pub mod convert;
pub mod copy;
pub mod describe;
pub mod dialogs;
pub mod download;
pub mod drop;
pub mod explorer;
pub mod extras;
pub mod field;
pub mod files;
pub mod index;
pub mod input;
pub mod jobs;
pub mod keys;
pub mod logos;
pub mod lens;
pub mod look;
pub mod menus;
pub mod paint;
pub mod peek;
pub mod pictures;
pub mod rules;
pub mod settings;
pub mod share;
pub mod sheet;
pub mod shell;
pub mod sound;
pub mod spots;
pub mod start;
pub mod switch;
pub mod tools;
pub mod update;
pub mod veil;
pub mod window;
pub mod words;

pub const NAME: &str = "Kept";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
