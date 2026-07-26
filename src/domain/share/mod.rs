//! 只读分享链接：限时 token、scope、撤销。

pub mod service;

pub use service::{
    CreateShareInput, ShareRecord, ShareScopeKind, ShareService, ShareTokenLookup,
};
