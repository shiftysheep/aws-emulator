// SPDX-License-Identifier: CC0-1.0

//! Type definitions reached only by the `get_predictive_scaling_forecast` operation.
//!
//! Hand-written at a generated path, and so NOT re-rendered by a model refresh, for one
//! reason: AWS answers a policy no forecast has been computed for WITHOUT the `UpdateTime`
//! member the on-disk model snapshot marks required, so this service has to be able to leave
//! it out. The snapshot is kept EXACTLY as the refresh wrote it (see
//! `smithy-model/LOCAL-ADDITIONS.md`), so that one output shape is generated from the small
//! overlay model `smithy-model/local-additions.json`, which restates it with that member
//! optional and with every other member against the snapshot's own targets and traits.
//!
//! Nothing about the wire is hand-written: every shape this operation reaches is still
//! declared by `#[smithy_macros::smithy]` from a model file. The two model files are named
//! from two submodules rather than from one file because `smithy_macros::smithy_model!`
//! defines the local `smithy!` macro that `#[smithy]` expands into, and that definition
//! covers the whole file it appears in — nested modules included — so a module naming two
//! models cannot resolve the attribute.
//!
//! * [`snapshot`] — every shape as the upstream model declares it.
//! * [`overlay`] — `GetPredictiveScalingForecastOutput`, the one shape stated with a member
//!   the answer may leave out.
//!
//! Each structure/union is declared exactly once across this service's `types/`
//! modules, and `types/mod.rs` re-exports them all.

mod overlay;
mod snapshot;

#[allow(unused_imports)]
pub use overlay::*;
#[allow(unused_imports)]
pub use snapshot::*;
