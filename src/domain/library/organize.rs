mod executor;
mod planner;
mod template;
mod types;

#[cfg(test)]
mod tests;

#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(test)]
use std::fs;

#[cfg(test)]
use sqlx::Row;

#[cfg(test)]
use crate::core::db::connection::connect;
#[cfg(test)]
use crate::core::error::MeloError;

#[cfg(test)]
use template::MAX_SEGMENT_BYTES;

pub use executor::apply_library_organize;
pub use planner::{discover_track_sidecars, preview_library_organize};
pub use template::{
    OrganizeTemplateContext, ParsedTemplate, RenderedRelativePath, list_organize_presets,
    parse_organize_template, render_relative_path, sanitize_path_segment,
};
pub use types::{
    OrganizeApplyErrorItem, OrganizeApplyRequest, OrganizeApplyResponse, OrganizeConflictPolicy,
    OrganizeItemStatus, OrganizePathRule, OrganizePresetsResponse, OrganizePreviewItem,
    OrganizePreviewRequest, OrganizePreviewResponse, OrganizeSidecarAction, OrganizeSidecarPlan,
    OrganizeTemplatePreset, OrganizeTemplateVariable,
};
