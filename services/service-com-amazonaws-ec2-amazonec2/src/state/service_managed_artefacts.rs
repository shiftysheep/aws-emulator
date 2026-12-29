// SPDX-License-Identifier: CC0-1.0

//! The snapshots and AMIs of this account that ANOTHER Amazon Web Services service created and
//! manages, and what a caller's own mutation of one is answered with.
//!
//! # The rule this module implements
//!
//! A service that takes a backup of an Amazon EBS volume or an Amazon EC2 instance does it by
//! having Amazon EC2 create a snapshot or an AMI: that resource exists for a resource of the
//! managing service — an AWS Backup recovery point IS the snapshot or the image — so it is that
//! service's to delete, and a caller that removed it through Amazon EC2's own API would leave
//! the managing service reporting a backup whose data is gone.
//!
//! So a mutation that would REMOVE such a resource is refused, in the class Amazon EC2 answers for
//! that resource type and with the FIXED sentence it states for it — a sentence that carries no
//! value from the request and none from state, not the id the request named: what a caller is told
//! is that the resource belongs to the managing service and which of that service's interfaces to
//! act through instead, which is the same for every snapshot and every image. A snapshot's deletion
//! is refused as a parameter value ([`managed_snapshot_not_permitted`]) and an image's
//! deregistration as an authorization failure ([`managed_image_not_permitted`]), each being the
//! class that resource type's refusal carries. It is the same reading Amazon EC2 gives every
//! resource it holds for another service (a network interface "managed by Amazon Web Services"
//! cannot be shared — [`crate::state::managed_network_interface`]).
//!
//! WHICH resources those are is not this service's to know: the managing service records them, as
//! it creates them, in the register both sides share
//! (`::service_common::service_managed_resources`), and withdraws the record when it performs the
//! removal itself — so that service's own delete is served exactly as a caller's would have been
//! before. A resource no record is held for is one nothing manages, and every call about it is
//! answered exactly as before: this question adds no refusal to a snapshot or an image a caller
//! of this service created.

/// Whether the snapshot `snapshot_id` of `region` is one another service manages, and which
/// service that is — `None` for a snapshot nothing manages, which is every snapshot a caller of
/// this service created.
///
/// The register is keyed by the resource's ARN, which both sides build with the tree's one
/// builder of an account-less ARN ([`snapshot_resource_arn`]), so the snapshot the managing
/// service recorded is the one this resolves.
#[must_use]
pub fn snapshot_managed_by<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    snapshot_id: &str,
) -> Option<String> {
    managing_service(engine, &snapshot_resource_arn(region, snapshot_id))
}

/// The same question for the AMI `image_id` of `region`.
#[must_use]
pub fn image_managed_by<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    image_id: &str,
) -> Option<String> {
    managing_service(engine, &image_resource_arn(region, image_id))
}

/// The service that manages the resource `resource_arn` names, read from the register the
/// managing service wrote it in.
fn managing_service<Eng: Send + Sync + 'static>(engine: &Eng, resource_arn: &str) -> Option<String> {
    ::service_common::service_managed_resources::ManagedResources::of(engine)?.manager(resource_arn)
}

/// The ARN the API addresses the snapshot `snapshot_id` of `region` by:
/// `arn:${Partition}:ec2:${Region}::snapshot/${SnapshotId}` (the Service Authorization
/// Reference's Amazon EC2 resource types), which carries NO account — a snapshot is addressable
/// across the accounts it is shared with.
///
/// Built by the tree's one builder of such an ARN
/// (`::service_common::arn::account_less_arn`), which is what a service that created a snapshot
/// here addresses it by too. This is the form IAM and the API name a snapshot in, NOT the form
/// this service's snapshot EVENTS carry ([`crate::state::snapshot_arn`], which writes the Region
/// in the field an ARN carries the account in) — the events' own form is theirs alone, as that
/// builder says.
#[must_use]
pub fn snapshot_resource_arn(region: &str, snapshot_id: &str) -> String {
    ::service_common::arn::account_less_arn(
        EC2_ARN_NAMESPACE,
        region,
        &format!("snapshot/{snapshot_id}"),
    )
}

/// The same for the AMI `image_id`: `arn:${Partition}:ec2:${Region}::image/${ImageId}`, the form
/// this service's own image state changes name an image by ([`crate::state::image_arn`]).
#[must_use]
pub fn image_resource_arn(region: &str, image_id: &str) -> String {
    ::service_common::arn::account_less_arn(EC2_ARN_NAMESPACE, region, &format!("image/{image_id}"))
}

/// The service namespace those ARNs name.
const EC2_ARN_NAMESPACE: &str = "ec2";

/// Refuse the deletion of a snapshot another service manages: HTTP 400 `InvalidParameterValue`,
/// carrying [`MESSAGE_MANAGED_SNAPSHOT`].
///
/// It takes nothing, because the sentence states nothing of the request: the condition is the
/// same for every snapshot a service manages, so the refusal is one constant answer rather than a
/// template filled per call.
pub fn managed_snapshot_not_permitted<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::invalid_parameter_value(MESSAGE_MANAGED_SNAPSHOT)
}

/// The sentence pair that refusal states, FIXED text: the resource is the backup service's, and
/// the console of that service is where it is removed.
///
/// SOURCE: the recorded refusal of `DeleteSnapshot` on a snapshot AWS Backup manages. Backup is
/// the one service that records a snapshot of this account as its own to manage
/// (`service_com_amazonaws_backup_cryocontrollerusermanager::state::ec2_recovery_point`), so its
/// name is part of the fixed text rather than a value read out of the register.
pub const MESSAGE_MANAGED_SNAPSHOT: &str =
    "This snapshot is managed by the AWS Backup service and cannot be deleted via EC2 APIs. If you \
     wish to delete this snapshot, please do so via the Backup console.";

/// Refuse the deregistration of an AMI another service manages: HTTP 400 `AuthFailure`, carrying
/// [`MESSAGE_MANAGED_IMAGE`].
///
/// The CLASS is this resource type's own: a caller that may not remove an image another service
/// holds is not stating a bad parameter, it is not permitted to act on the resource at all, which
/// is what `AuthFailure` says ([`crate::scaffolded::Scaffolded::auth_failure`]) — and a client
/// branching on the code takes the authorization branch rather than the bad-request one.
pub fn managed_image_not_permitted<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::auth_failure(MESSAGE_MANAGED_IMAGE)
}

/// The sentence pair THAT refusal states, fixed for the same reason and from the same source: the
/// recorded refusal of `DeregisterImage` on an AMI AWS Backup manages.
pub const MESSAGE_MANAGED_IMAGE: &str =
    "This image is managed by AWS Backup and cannot be deleted via EC2 APIs. To delete this image, \
     please use the AWS Backup APIs, CLI, or console.";

#[cfg(test)]
mod tests {
    /// The ARNs this module addresses a snapshot and an AMI by carry the Region in the Region
    /// field and NOTHING in the account field — the form the module docs state, for each of the
    /// two resource types and in more than one Region.
    #[test]
    fn a_managed_artefacts_arn_carries_the_region_and_no_account() {
        for (case, built, expected) in [
            (
                "a snapshot",
                super::snapshot_resource_arn("us-west-2", "snap-0123456789abcdef0"),
                "arn:aws:ec2:us-west-2::snapshot/snap-0123456789abcdef0",
            ),
            (
                "an AMI",
                super::image_resource_arn("eu-central-1", "ami-0abc"),
                "arn:aws:ec2:eu-central-1::image/ami-0abc",
            ),
        ] {
            assert_eq!(
                built, expected,
                "case {case:?}: expected {expected}, got {built:?}"
            );
        }
    }

    /// A resource the register holds no record for is managed by nothing, whichever Region and
    /// resource type it is asked about: the question adds no refusal of its own.
    #[test]
    fn an_unrecorded_artefact_is_managed_by_nothing() {
        let engine = ::engine::InMemoryEngine::new();
        for (case, read) in [
            (
                "a snapshot nothing recorded",
                super::snapshot_managed_by(&engine, "us-west-2", "snap-0123456789abcdef0"),
            ),
            (
                "an AMI nothing recorded",
                super::image_managed_by(&engine, "us-west-2", "ami-0123456789abcdef0"),
            ),
        ] {
            assert!(
                read.is_none(),
                "case {case:?}: expected no managing service, got {read:?}"
            );
        }
    }

    /// A resource a service RECORDED is managed by it, and the refusal that answers a caller's
    /// mutation of one states that call's own fixed sentence pair, with nothing of the request
    /// in it.
    #[test]
    fn a_recorded_artefact_is_refused_in_the_name_of_its_manager() {
        let engine = ::engine::InMemoryEngine::new();
        let register = ::service_common::service_managed_resources::ManagedResources::of(&engine)
            .expect("the engine vends the register");
        register.managing(
            &super::snapshot_resource_arn("us-west-2", "snap-0123456789abcdef0"),
            "AWS Backup",
        );
        register.managing(
            &super::image_resource_arn("us-west-2", "ami-0123456789abcdef0"),
            "AWS Backup",
        );

        let snapshot_manager = super::snapshot_managed_by(&engine, "us-west-2", "snap-0123456789abcdef0");
        assert_eq!(
            snapshot_manager.as_deref(),
            Some("AWS Backup"),
            "case \"a recorded snapshot\": expected its manager, got {snapshot_manager:?}"
        );
        let image_manager = super::image_managed_by(&engine, "us-west-2", "ami-0123456789abcdef0");
        assert_eq!(
            image_manager.as_deref(),
            Some("AWS Backup"),
            "case \"a recorded AMI\": expected its manager, got {image_manager:?}"
        );
        // The same ids in ANOTHER Region are another ARN, which no record was written for.
        let elsewhere = super::snapshot_managed_by(&engine, "eu-west-1", "snap-0123456789abcdef0");
        assert!(
            elsewhere.is_none(),
            "case \"a recorded snapshot asked about in another Region\": expected no manager, got \
             {elsewhere:?}"
        );

        for (case, refusal, expected_code, expected) in [
            (
                "a managed snapshot's delete",
                super::managed_snapshot_not_permitted::<()>(),
                "InvalidParameterValue",
                super::MESSAGE_MANAGED_SNAPSHOT,
            ),
            (
                "a managed AMI's deregistration",
                super::managed_image_not_permitted::<()>(),
                "AuthFailure",
                super::MESSAGE_MANAGED_IMAGE,
            ),
        ] {
            let stated = format!("{refusal:?}");
            assert!(
                stated.contains(expected),
                "case {case:?}: expected the refusal to state {expected:?}, got {stated:?}"
            );
            assert!(
                stated.contains(expected_code),
                "case {case:?}: expected the refusal to carry {expected_code:?}, got {stated:?}"
            );
            // The sentence carries no identifier of a snapshot or an image: it is fixed text.
            assert!(
                !stated.contains("snap-") && !stated.contains("ami-"),
                "case {case:?}: expected the refusal to name no resource id, got {stated:?}"
            );
        }
    }
}
