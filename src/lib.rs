//! Platform-independent browser metadata and policies.
pub mod diagnostics;
pub mod google_passwords;
pub mod import;
pub mod layout;
pub mod navigation;
pub mod network_block;
pub mod newtab;
pub mod notes;
pub mod omnibox;
pub mod page_tools;
pub mod profile;
pub mod search_hints;
pub mod security;
pub mod storage;
pub mod vpn;
#[cfg(any(windows, test))]
mod vpn_file;
#[cfg(windows)]
pub mod vpn_platform;
mod vpn_probe;

pub mod icons;

#[cfg(windows)]
pub mod system_vpn;
#[cfg(any(windows, test))]
mod vpn_readiness;

pub mod protected_data;

pub mod accounts;

pub mod shortcuts;

pub mod local_profiles;

pub mod home;
pub mod i18n;

pub mod split_view;
pub mod tab_groups;
pub mod tab_resources;
pub mod window_session;
pub mod workspaces;

pub mod vpn_hot;

pub mod office_document;

pub mod office_print;

pub mod office_sheet;

pub mod office_export;

pub mod office_image;

pub mod office_capture;

pub mod office_clean_export;

pub mod history_page;
pub mod history_tree;

pub mod history_cursor;

pub mod goal_session;
pub mod work_items;
pub mod work_reminders;

pub mod navigation_context;
pub mod page_evidence;
pub mod task_checkpoint;

pub mod work_center;

pub mod section_rail;
pub mod smart_close;
pub mod split_heading_host;

pub mod checkpoint_scroll;

#[cfg(all(test, not(windows)))]
mod split_heading_ui;

pub mod link_lineage;
pub mod page_evidence_bridge;
pub mod window_close;

#[cfg(test)]
mod goal_session_tests;

pub mod pencil_drawing;
pub mod pencil_host;
pub mod pencil_profile;

pub mod checkpoint_context_transfer;
#[cfg(all(windows, feature = "desktop"))]
pub mod pencil_surface;
pub mod pencil_surface_ink;

#[cfg(all(windows, feature = "desktop"))]
pub mod pencil_adapter;
pub mod pencil_adapter_state;

pub mod checkpoint_copy_protocol;
pub mod vpn_startup_recovery;
