// SPDX-License-Identifier: CC0-1.0

//! What a stored pair of instants projects to on a modelled `Interval` member.
//!
//! Several reads of this service hold a period as two stored instants beside a
//! record — a contract's term, the window an outcome can be attested in — and
//! report it on a member targeting `Interval`, "a time period bounded by an
//! inclusive start date and an inclusive end date". Both ends are `@required`
//! and both are a `Timestamp`, so every such read reports the same thing about
//! a stored period: the earlier instant on `startDateInclusive` ("the start date
//! of the interval. This date is included in the interval") and the later one on
//! `endDateInclusive`, each rendered by the one timestamp projection of this
//! crate ([`super::timestamp`]).
//!
//! Which members a read projects this way stays beside that read, next to the
//! modelled member they are reported on; how a stored pair becomes a modelled
//! interval is this one computation, so no two reads can report one stored
//! period two ways.

use std::time::SystemTime;

use crate::ops::types::Interval;

/// A stored pair of instants as the modelled `Interval` the wire carries: the
/// period's own two inclusive ends, each as the modeled `Timestamp`
/// [`super::timestamp`] renders a stored instant as.
pub fn interval(start_inclusive: SystemTime, end_inclusive: SystemTime) -> Interval {
    Interval {
        start_date_inclusive: super::timestamp(start_inclusive),
        end_date_inclusive: super::timestamp(end_inclusive),
    }
}
