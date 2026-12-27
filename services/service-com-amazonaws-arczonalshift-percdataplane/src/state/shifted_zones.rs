// SPDX-License-Identifier: CC0-1.0

//! Which Availability Zones a shift has taken out of rotation for a resource, as the service that
//! OWNS the resource has to see it.
//!
//! A zonal shift is this service's record, but what it DOES happens in the service that owns the
//! resource: "when you start a zonal shift, traffic for the resource is no longer routed to the
//! Availability Zone" (the `StartZonalShift` documentation in this service's Smithy model). Only
//! the owning service can stop routing there — the resource's nodes, their addresses and the
//! answers its published names resolve to are its own records — and it cannot see this store, so
//! the fact is recorded where it can read it: the ONE shared register
//! ([`::service_common::arc_zonal_shifts::ZonalTrafficShiftRegister`]), which the engine keys by
//! TYPE, so a copy of its own in this service's state would be invisible to the reader.
//!
//! It is the companion of [`super::published_resources`], which carries the other direction of the
//! same hand-off: the owner registers which of its resources ARC manages and the zones each one
//! spans, and this reading answers which of those zones a shift has taken out of rotation.
//!
//! DERIVED, NEVER ACCUMULATED. The reading is made over this store at the instant the question is
//! asked, so a shift a caller cancelled, one the clock has expired and one another shift takes
//! precedence over are all answered out of what this store holds NOW. The zone answered is the one
//! whose applied weight is zero — the zone the shift IN EFFECT moves traffic away from
//! ([`ZonalShiftState::applied_shift`], which is also what `appliedWeights` is derived from) — so
//! the control plane's report of a shift and the data plane's answer cannot disagree.
//!
//! A READ CHANGES NOTHING. A shift whose expiry the clock has passed is filtered out here rather
//! than moved to `EXPIRED` in the store: this reading is made for another service's resolver, not
//! by a request of this service's own, so it writes nothing and a later caller of this service sees
//! exactly what it would have seen anyway (the expiry is materialised by the operations that take
//! this store, [`ZonalShiftState::expire_due_shifts`]).
//!
//! LOCK ORDER: the register is recorded once, when the service is mounted, and this store is taken
//! on its own when a question is asked — nothing else is held while it is, and this service never
//! reaches the asking service's store.

use std::sync::Arc;
use std::time::SystemTime;

use ::service_common::arc_zonal_shifts::{ZonalTrafficShiftRegister, ZonalTrafficShifts};

use super::ComAmazonawsArczonalshiftPercdataplaneState as ZonalShiftState;

/// The signing name this service is recorded under, which is the name its own model gives it
/// (`smithy_query(query="service_info")`: `sigv4Name` `arc-zonal-shift`).
const SIGNING_NAME: &str = "arc-zonal-shift";

/// Record this service as the holder of its resources' zonal shifts on `engine`, so the service
/// that owns a shifted resource reads out of this store which of the resource's zones is out of
/// rotation.
///
/// Called when the service is mounted; mounting it again records the same reading over the same
/// store. Nothing is recorded on an engine that vends no register, where a shift then has no
/// observable effect outside this service's own answers, as it did before one existed.
pub fn record_shifted_zones<Eng: Send + Sync + 'static>(engine: &Eng) {
    let Some(register) = ZonalTrafficShiftRegister::of(engine) else {
        return;
    };
    let Some(state) = super::service_state(engine) else {
        return;
    };
    register.recording(SIGNING_NAME, Arc::new(ShiftedZones { state }));
}

/// The zones this service's shifts have taken out of rotation, read off the ONE shared store its
/// own operations write — so a shift a start has just persisted and one a cancel has just ended
/// are both answered out of what that store holds now.
struct ShiftedZones {
    /// The store every operation of this service reads and writes.
    state: ::engine::ServiceState<ZonalShiftState>,
}

impl ZonalTrafficShifts for ShiftedZones {
    fn zones_shifted_away(&self, resource_arn: &str) -> Vec<String> {
        shifted_zones_of(&self.state.lock(), resource_arn, SystemTime::now())
    }
}

/// The Availability Zones traffic is shifted away from for `resource_arn` at `now`: the zone the
/// shift IN EFFECT for the resource moves traffic away from, and none for a resource no shift is
/// in effect for.
///
/// A shift whose expiry `now` has passed is one "the expiry time was exceeded" for
/// (`ZonalShiftStatus`) whether or not anybody has called, so it moves no traffic here either —
/// filtered rather than written, because this reading answers another service's question and may
/// not change what a later caller of this one sees.
#[must_use]
pub fn shifted_zones_of(
    store: &ZonalShiftState,
    resource_arn: &str,
    now: SystemTime,
) -> Vec<String> {
    store
        .applied_shift_at(resource_arn, now)
        .map(|shift| vec![shift.away_from.clone()])
        .unwrap_or_default()
}
