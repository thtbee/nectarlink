// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
//! The desktop app's logic that needs no Qt, so its tests build and run
//! without linking Qt.

pub mod adb_command;
pub mod app_icons;
pub mod brightness;
pub mod camera_demand;
pub mod decode_place;
pub mod decoder_watch;
pub mod extra_monitor;
pub mod first_unlock;
pub mod fonts;
pub mod held_input;
pub mod home_layout;
pub mod icons;
pub mod link_change;
pub mod mac_input;
pub mod mac_permission;
pub mod mac_tap;
pub mod menu_bar_island;
pub mod motion;
pub mod new_settings;
pub mod palette;
pub mod photo_exif;
pub mod pointer_desk;
pub mod pointer_flow;
pub mod qr;
pub mod quit_watchdog;
pub mod read_ahead;
pub mod rows;
pub mod search;
pub mod section_status;
pub mod settings_search;
pub mod smbios;
pub mod switch_worker;
pub mod video_colors;
pub mod video_file;
pub mod video_tracks;
pub mod wifi_profile;
pub mod window_watch;
