//! Core types shared by every VILLADION crate: errors, geometry, frames,
//! application paths and atomic JSON storage.

pub mod errors;
pub mod frame;
pub mod geometry;
pub mod io;
pub mod paths;
pub mod storage;
pub mod time;

pub use errors::{CoreError, Result};
pub use frame::{Frame, FrameId, FrameSource};
pub use geometry::{Point, Rect};
pub use paths::{app_data_dir, ensure_dir, APP_NAME, APP_VERSION, DATA_DIR_ENV};
pub use storage::StorageLayout;
pub use time::{now_unix_secs, unix_to_iso, utc_now_iso};
