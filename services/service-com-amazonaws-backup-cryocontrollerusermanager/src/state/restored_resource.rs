// SPDX-License-Identifier: CC0-1.0

//! What becomes of the resource a FINISHED restore created, in the service that owns it.
//!
//! # The rule this module implements
//!
//! A restore produces a resource, and AWS Backup reports that resource — as the job's
//! `CreatedResourceArn`, beside the terminal status the restore came to — only once the restore
//! has finished making it. So a client that waits for the restore job and then reads the resource
//! through the service that owns it finds a resource it can use: the provisioning the owning
//! service would otherwise still be doing is work the restore has already done.
//!
//! This is the other half of what [`super::RestoreOutcome::Created`] records. The job's own
//! terminal status is due at the instant the restore's work ended
//! (`crate::ops::start_restore_job`), and the resource that work created is ready at that same
//! instant — the one instant both halves are keyed to, so a read of the job and a read of the
//! resource can never disagree about whether the restore is done.
//!
//! One arm per resource type whose owning service holds such a phase, exactly as the capture and
//! the restore itself are built ([`super::captured_restore_metadata`],
//! [`super::perform_restore`]); the first is Amazon EFS, whose `CreateFileSystem` leaves a file
//! system `creating` until that service's own span elapses. A type with no arm here, and a
//! resource whose owning service reports no transient phase at all, have nothing to settle: the
//! resource is already what the owning service reports for it.

use std::time::SystemTime;

/// Report the resource `created_resource_arn` names as READY in the service that owns it,
/// because the restore that created it has finished — see the module docs.
///
/// Reached through the SHARED ENGINE rather than over the wire: there is no AWS API for "this
/// resource is provisioned", so the transition is the owning service's own
/// ([`::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::settle_provisioned_file_system`]),
/// applied through that service's own store — the way this service resolves every other fact
/// only another service holds ([`super::captured_auto_scaling`],
/// [`super::default_encryption_key_arn`]).
///
/// Answers whether a transient phase was settled, which is `false` for every resource that had
/// none to settle — a type with no arm, a resource the owning service does not hold, one already
/// past that phase — and changes nothing then.
///
/// LOCKING: this takes the owning service's store lock and no other, with this service's own
/// store NOT held (the restore's record is written before this runs), so the two can never be
/// taken in opposite orders.
pub fn settle_restored_resource<Eng: Send + Sync + 'static>(
    engine: &Eng,
    created_resource_arn: &str,
    now: SystemTime,
) -> bool {
    match super::resource_type_of(created_resource_arn).as_deref() {
        // The file system the restore created in Amazon EFS, named by the ARN that service
        // answered with ([`super::file_system_id_of`]).
        Some(super::RESOURCE_TYPE_EFS) => super::file_system_id_of(created_resource_arn)
            .is_some_and(|file_system_id| {
                ::service_com_amazonaws_efs_magnolioapiservice_v20150201::state::settle_provisioned_file_system(
                    engine,
                    file_system_id,
                    now,
                )
            }),
        _ => false,
    }
}
