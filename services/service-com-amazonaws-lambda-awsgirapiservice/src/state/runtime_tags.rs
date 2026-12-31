// SPDX-License-Identifier: CC0-1.0

//! The tag set of a customer-managed RUNTIME, which is not this service's state.
//!
//! A runtime is minted by the service that owns the runtime surface (`CreateRuntime`, which
//! takes the `Tags` of its request and persists them on the runtime's own record), so the tags
//! of a runtime live in that service's store. The three `/2017-03-31/tags/{Resource}`
//! operations are this service's, and a `Resource` naming a runtime addresses that record: it
//! is read and written there, over the shared engine, so what one of them wrote the next one
//! reads and no second copy of a runtime's tags exists. It is read HERE, in this crate, rather
//! than from the shared `service-common` tree, because the reading needs the owning service's
//! state TYPE.
//!
//! Which ARNs reach this at all is the `Resource` label's own predicate
//! ([`crate::service::published_patterns`], where the alternation that admits a runtime is
//! stated): by the time a handler asks, the value is one of the resource ARNs that predicate
//! admits, and [`super::parse_taggable_resource`] says which.
//!
//! LOCKING: the owning service's store lock is taken and released here, and nothing of this
//! service's own is held while it is — a tagging request names one resource, so exactly one
//! store answers it ([`super::with_resource_tags`], which picks the store from the ARN).

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{TagResolveFailure, RESOURCE_NOT_FOUND_MESSAGE};

/// The resource type a runtime's ARN carries: `arn:<partition>:lambda:<region>:<account>:runtime/<name>`,
/// the resource the runtime surface's own `RuntimeArn` is written with.
pub const RUNTIME_RESOURCE_TYPE: &str = "runtime";

/// Apply `change` to the tag map of the runtime named `name`, in the store of the service that
/// owns runtimes — the same map that service's own create filled in and its own reads report.
///
/// `name` is the runtime's name, which is what that store keys a runtime by and what both forms
/// of a `RuntimeIdentifier` resolve to there, so a request addressing a runtime by its ARN
/// reaches the record the owning service holds under that name.
///
/// The runtime is resolved with every change the clock already owes it materialised, so a
/// runtime whose scheduled deletion has completed holds no tag set: that write was owed at the
/// same instant whether or not anybody called, and the answer is the one every read of an
/// absent resource of this service gives ([`RESOURCE_NOT_FOUND_MESSAGE`]) — which is also the
/// answer when this engine carries no runtime store at all, where no runtime can exist.
pub fn with_runtime_tags<Eng: Send + Sync + 'static, T>(
    engine: &Eng,
    name: &str,
    now: SystemTime,
    change: impl FnOnce(&mut BTreeMap<String, String>) -> T,
) -> Result<T, TagResolveFailure> {
    use ::service_com_amazonaws_lambdacore_lambdacoreapiservice as runtimes;

    let absent = || TagResolveFailure::NotFound(RESOURCE_NOT_FOUND_MESSAGE.to_string());
    let state = runtimes::state::service_state(engine).ok_or_else(absent)?;
    let mut store = state.lock();
    let runtime = store.settled_runtime_mut(name, now).ok_or_else(absent)?;
    Ok(change(&mut runtime.tags))
}
