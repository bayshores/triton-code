//! Triton Code: an unofficial terminal coding agent for UC San Diego's TritonAI
//! gateway. It draws the screen and asks for approvals; the open-source Codex
//! engine, run as a child program, talks to the model and runs the tools.

pub mod ansi;
pub mod approval;
pub mod args;
pub mod branch;
pub mod clipboard;
pub mod clock;
pub mod commands;
pub mod config;
pub mod dock;
pub mod editor;
pub mod engine;
pub mod env;
pub mod fault;
pub mod feed;
pub mod files;
pub mod hints;
pub mod inputlog;
pub mod keys;
pub mod look;
pub mod markdown;
pub mod models;
pub mod modes;
pub mod oneshot;
pub mod outcome;
pub mod pager;
pub mod paths;
pub mod plain;
pub mod plugins;
pub mod pointer;
pub mod printer;
pub mod protocol;
pub mod report;
pub mod rows;
pub mod screen;
pub mod servers;
pub mod session;
pub mod table;
pub mod theme;
pub mod transcript;
pub mod tui;
pub mod view;
pub mod width;
pub mod words;
