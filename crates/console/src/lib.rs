//! Evidence Console: a desktop app for running the pipeline one case at a
//! time, as a guided wizard, with every past run kept inspectable (`D-080`).

pub mod accounts;
pub mod app;
pub mod bg;
pub mod compare;
pub mod config;
pub mod data;
pub mod export;
pub mod help;
pub mod history;
pub mod icon;
pub mod inspect;
pub mod literature;
pub mod models;
pub mod reviews;
pub mod runner;
pub mod score;
pub mod theme;
pub mod widgets;
pub mod wizard;
pub mod workspace;

pub use app::ConsoleApp;
