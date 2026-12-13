//! A repo's tab: its model, and the views around it.
//!
//! - `model.rs`: what is loaded and picked. Every view reads it.
//! - `tab.rs`: the layout: top bar, canvas, side panels, dialog,
//!   overlay and toasts, and the keys.
//! - `top_bar.rs`: the bar across the top.

pub mod model;
pub mod tab;
pub mod top_bar;
