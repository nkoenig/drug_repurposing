//! Evidence Console: a desktop app for running the pipeline one case at a
//! time, as a guided wizard, with every past run kept inspectable (`D-080`).

pub mod app;
pub mod bg;
pub mod compare;
pub mod config;
pub mod export;
pub mod history;
pub mod icon;
pub mod inspect;
pub mod runner;
pub mod theme;
pub mod widgets;
pub mod wizard;
pub mod workspace;

pub use app::ConsoleApp;
