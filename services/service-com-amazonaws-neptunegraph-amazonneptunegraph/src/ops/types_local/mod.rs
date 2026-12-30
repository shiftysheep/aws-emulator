// SPDX-License-Identifier: CC0-1.0

//! The declaration of this service's HAND-WRITTEN type modules.
//!
//! WHY THIS MODULE EXISTS. The two graph-minting requests are read against this crate's
//! overlay model rather than against the published snapshot, because the snapshot marks
//! `computeConfiguration` `@required` AND `@clientOptional` while the deprecated member
//! beside it still names the same quantity (the module below says why in full). What cannot
//! live in `types/mod.rs` is their DECLARATION: that file carries `@generated`, so a model
//! update rewrites it listing exactly the modules the generator rendered and drops every
//! hand-written module's `mod` line from it. The `mod` line lives here instead, in a module
//! the generator does not write, declared from `src/service.rs` — one of the files this
//! crate's scaffold emits once and never regenerates.
//!
//! The module keeps its file where the shapes it belongs with live (a file at a generated
//! path without the `@generated` marker is hand-written, and an update neither overwrites
//! nor deletes one), so the `#[path]` below points back into `types/`. It is re-exported
//! here, so `use crate::service::types_local::*;` in a handler resolves what the model's own
//! rendering reads differently.

/// The graph-minting requests as the request boundary reads them.
#[path = "../types/graph_compute_boundary.rs"]
pub mod graph_compute_boundary;

#[allow(unused_imports)]
pub use graph_compute_boundary::*;
