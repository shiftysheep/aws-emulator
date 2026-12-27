// SPDX-License-Identifier: CC0-1.0

//! The `DetailedStatus` a stack event carries about the stage of provisioning it reports.
//!
//! `StackEvent$DetailedStatus` is "an optional field that contains information about the
//! detailed status of the stack event", and the model's `DetailedStatus` enum gives it two
//! values: `VALIDATION_FAILED`, which the pre-deployment stage's own failure event carries
//! ([`super::DETAILED_STATUS_VALIDATION_FAILED`]), and [`CONFIGURATION_COMPLETE`].
//!
//! ## The rule this module implements
//!
//! A resource's provisioning records exactly two `*_IN_PROGRESS` events for its logical id —
//! the one that opens the transition, carrying no reason, and the one that reports the work
//! INITIATED in the service that owns the resource ([`super::RESOURCE_CREATION_INITIATED`]) —
//! and then the `*_COMPLETE` or `*_FAILED` that ends it. Nothing stands between the initiation
//! and that terminal record, whatever the resource type and whichever operation is creating
//! it, so a client reading the stream positionally — a console tail, a progress printer, a
//! deployment gate keying on the record behind the initiation — sees one in-progress pair per
//! resource and no phantom retry.
//!
//! So no record of a provisioning reports a stage of its own, and none of them carries a
//! detailed status: the one event this service reports a `DetailedStatus` on is the failure of
//! a pre-deployment validation, which is marked on the event itself rather than through a
//! resource transition ([`super::detailed_status_of`] is the one reading of it, shared by every
//! reader of a recorded event).

/// `CONFIGURATION_COMPLETE`, the model's other `DetailedStatus` value — the one a reader
/// reports for an event that carries it.
///
/// No event this service records carries it: a provisioning's records report no stage of their
/// own (above). It is stated here because the value is the model's, and every reader of a
/// recorded event — the two event views and the Amazon SNS notification a stack's
/// `NotificationARNs` receive — serialises whatever detailed status an event holds through one
/// reading ([`super::detailed_status_of`]).
pub const CONFIGURATION_COMPLETE: &str = "CONFIGURATION_COMPLETE";
