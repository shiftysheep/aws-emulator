// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! router already mounts, and the rule it read is read there over a WIDER table.
//!
//! The rule — an update that asks a resource for a value one of its create-only properties
//! cannot take REPLACES it, and what becomes of the OLD physical resource is the deployed
//! declaration's `UpdateReplacePolicy`: under `Retain` nothing is asked of the owning service, so
//! no delete is issued, the resource keeps its contents and no refusal such a delete would have
//! drawn can fail the update; under any other value the owning service deletes it, and either way
//! the update settles `UPDATE_COMPLETE` with the logical resource publishing the NEW physical id
//! — is read, over an `AWS::S3::Bucket` and through Amazon S3's own wire, by the CloudFormation
//! crate's own test target, whose router mounts Amazon S3 beside CloudFormation exactly as
//! `core/router/src/lib.rs` does:
//!
//! * `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/retained_resource_of_a_replacing_update.rs`
//!   renames a bucket under each value the attribute takes and under a declaration stating none,
//!   with the replaced bucket HOLDING an object in the `Retain` row — the case a delete would
//!   have been refused for;
//! * `…/tests/all/replacement_policy_of_the_deployed_template.rs` adds the axis of WHERE the
//!   attribute is declared (a revision that adds `Retain`, one that drops it, one that turns it
//!   into `Delete`, both revisions declaring it), over a bucket in use and an empty one;
//! * `…/tests/all/bucket_replacement_cleanup.rs` pins the cleanup phase itself, including the
//!   refusal Amazon S3 publishes for a bucket that still holds objects and what the stack records
//!   when a cleanup delete is refused;
//! * and `…/tests/all/replacement_update_retention.rs` reads the same attribute over a bucket and
//!   an SSM parameter together, so the rule is not read for one type alone.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at its link ceiling, so a suite
//! whose rule is read in the crate that owns it is not kept here as well. Nothing imported
//! anything from it.
