//! Repository implementations. Tables belong to the `workspace` feature and
//! are read through its `directory` read model, never declared here. Flags,
//! audit entries and health counters belong to their shared modules.

pub mod ops_impl;
pub mod plan_copy;
pub mod repository_impl;
