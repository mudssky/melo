mod codec;
mod manager;
mod matcher;
mod resolve;
mod store;
mod types;

#[cfg(test)]
mod tests;

pub use codec::{
    compress_chromaprint_base64, compute_chromaprint_from_path, decode_raw_fingerprint,
    decompress_chromaprint_base64, encode_raw_fingerprint,
};
pub use manager::{FingerprintManager, run_fingerprint_compute_sync};
pub use matcher::{canonical_pair, compute_fingerprint_similarity};
#[cfg(test)]
pub(crate) use matcher::{
    detect_duplicates_in_memory, is_conflict_copy_filename, score_track_quality,
};
pub use resolve::{dismiss_duplicate_group, resolve_duplicate_group, undismiss_duplicate_group};
pub(crate) use store::upsert_tag_fingerprint_in_tx;
pub use store::{
    find_library_duplicates, find_library_duplicates_with_cache, get_fingerprint_coverage,
};
#[cfg(test)]
pub(crate) use types::DuplicateCandidateRow;
pub use types::{
    ComputedFingerprint, DEFAULT_MIN_SIMILARITY, DuplicateGroup, DuplicateMatchKind,
    DuplicateTrackItem, DuplicatesReport, FingerprintComputeOptions, FingerprintCoverageSummary,
    FingerprintJobSnapshot, FingerprintJobStatus, MAX_FINGERPRINT_SECONDS, ResolveDuplicateRequest,
    ResolveDuplicateResult,
};
