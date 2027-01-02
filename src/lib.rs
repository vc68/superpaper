//! Superpaper — advanced multi-monitor wallpaper manager.
//!
//! A from-scratch Rust implementation of the Superpaper feature set:
//! multi-monitor spanning with pixel density (PPI), bezel and perspective
//! corrections, per-display images, slideshows, profiles and a modern GUI.

pub mod display_system;
pub mod engine;
pub mod imaging;
pub mod logging;
pub mod monitor;
pub mod paths;
pub mod perspective;
pub mod profile;
pub mod render;
pub mod wallpaper;

pub mod gui;
