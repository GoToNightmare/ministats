//! Showing the readings: how they are written as text, and where that text goes (the menu bar
//! or the terminal). The measuring itself is in [`crate::metrics`].

pub mod cli;
pub mod menu_bar;
mod process_list;
mod sections;
mod text;
