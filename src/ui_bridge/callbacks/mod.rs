//! UI callback registration grouped by feature area.

use super::*;

mod document;
mod editor;
mod folder;
mod settings;
mod tabs;

pub(crate) use self::document::*;
pub(crate) use self::editor::*;
pub(crate) use self::folder::*;
pub(crate) use self::settings::*;
pub(crate) use self::tabs::*;
