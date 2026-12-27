// SPDX-License-Identifier: CC0-1.0

//! WHAT the role a server instance profile holds has to carry before an initialization counts
//! that profile as established, end to end over HTTP with the IAM service that owns it.
//!
//! THE RULE UNDER TEST: a role is a trust relationship plus the permissions it grants, so the
//! role an initialization establishes for one of this service's server kinds is established
//! only once IAM reports it carrying the AWS-managed policy AWS publishes for that server kind
//! — a role a server can assume and act under, not merely a name filed in the account.
//! Attaching that policy is therefore one of the IAM writes the initialization makes for the
//! caller, so an account short of it has the grant completed by the next attempt whatever else
//! the account already holds, and the policies the account put on that role itself are left
//! where they are.
//!
//! The rows differ along what the rule generalises over: what the account already holds under
//! that role's name — nothing, the profile and its role without the grant, the profile and its
//! role carrying some other published policy — which is the state the attempt reads, this
//! operation carrying no request members at all. Every row reads the grant back through IAM's
//! own `ListAttachedRolePolicies`, the service that OWNS it.
//!
//! The sibling suite `initialization_caller_permissions.rs` pins the refusal for a caller whose
//! policies do not allow that attach; `initialization_establishes_each_profiles_own_role.rs`
//! pins the trust side of the same rule. This one drives the same shared harness.

use crate::account_initialization::{Emulator, SERVER_TRUST_POLICY};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    server_role_policy_arn, SERVER_INSTANCE_PROFILES,
};

/// The status the model states for this operation's success
/// (`smithy_query(query="operation",operation="InitializeService")`: `http` code 204).
const NO_CONTENT_STATUS: u16 = 204;

/// A managed policy AWS publishes that no server role of this service runs under, which one row
/// puts on that role before the initialization runs: the account's own attachment, which the
/// attempt must leave alone. Source: IAM's catalog of what AWS publishes, which carries it under
/// AWS's own policy namespace.
const ANOTHER_PUBLISHED_POLICY: &str = "arn:aws:iam::aws:policy/ReadOnlyAccess";

/// What the account already holds under a server role's name.
#[derive(Debug, Clone, Copy)]
enum AlreadyHeld {
    /// Nothing at all: the account has never been initialized.
    Nothing,
    /// The instance profile holding the role an instance assumes through it, with no grant on
    /// that role — the role exists and can be assumed, and acting under it does nothing.
    TheProfileWithoutItsGrant,
    /// The same, with a published policy of the account's own choosing on that role.
    TheProfileUnderAnotherPolicy,
}

/// Put the instance profile `profile` and the role of that name into the account's IAM, the
/// role carrying `policy` when one is named — through the ONE seeding path the shared harness
/// owns, so this suite's precondition is the sibling suites' precondition.
async fn hold_profile(emulator: &Emulator, profile: &str, policy: Option<&str>) {
    emulator
        .hold_instance_profile(profile, Some((profile, SERVER_TRUST_POLICY)), policy)
        .await;
}

/// RULE: an initialization establishes each server instance profile holding a role that carries
/// the grant AWS publishes for that server kind — whatever the account held under that name
/// before — and leaves the account's own attachments on that role untouched.
#[tokio::test]
async fn an_initialization_establishes_the_grant_each_server_role_runs_under() {
    // (case, what the account already holds under each server role's name)
    let rows: [(&str, AlreadyHeld); 3] = [
        ("the account holds nothing under those names", AlreadyHeld::Nothing),
        (
            "the account holds the profile and its role with no grant on it",
            AlreadyHeld::TheProfileWithoutItsGrant,
        ),
        (
            "the account holds the profile and its role under a policy of its own",
            AlreadyHeld::TheProfileUnderAnotherPolicy,
        ),
    ];

    for (case, already_held) in rows {
        let emulator = Emulator::new();
        // A FIRST initialization of an account nothing has recorded; the seam states that
        // precondition.
        emulator.withdraw_initialization();
        let seeded_policy = match already_held {
            AlreadyHeld::Nothing => None,
            AlreadyHeld::TheProfileWithoutItsGrant => Some(None),
            AlreadyHeld::TheProfileUnderAnotherPolicy => Some(Some(ANOTHER_PUBLISHED_POLICY)),
        };
        if let Some(policy) = seeded_policy {
            for name in SERVER_INSTANCE_PROFILES {
                hold_profile(&emulator, name, policy).await;
            }
        }

        let answer = emulator.initialize().await;
        assert_eq!(
            answer.status,
            NO_CONTENT_STATUS,
            "case {case:?}: expected {NO_CONTENT_STATUS}, got {} with {:?}",
            answer.status,
            answer.text()
        );

        for name in SERVER_INSTANCE_PROFILES {
            // The profile holds the role of its own name, as the sibling suites pin.
            let held = emulator.instance_profile_roles(name).await;
            assert_eq!(
                held.as_deref(),
                Some([(*name).to_string()].as_slice()),
                "case {case:?}: expected IAM to report {name:?} holding the role of that name, \
                 got {held:?}"
            );
            // And that role carries the grant its servers act under, read back from the service
            // that owns it.
            let expected = server_role_policy_arn(name).unwrap_or_else(|| {
                panic!("case {case:?}: AWS publishes a grant for the server role {name:?}")
            });
            let carried = emulator.attached_role_policies(name).await;
            assert!(
                carried.iter().any(|arn| arn == &expected),
                "case {case:?}: expected IAM to report {name:?} carrying {expected:?}, got \
                 {carried:?}"
            );
            // An attachment the account made itself is still there: the attempt added the grant
            // the servers need and took nothing away.
            if matches!(already_held, AlreadyHeld::TheProfileUnderAnotherPolicy) {
                assert!(
                    carried.iter().any(|arn| arn == ANOTHER_PUBLISHED_POLICY),
                    "case {case:?}: expected {name:?} to still carry {ANOTHER_PUBLISHED_POLICY:?}, \
                     got {carried:?}"
                );
            }
        }
    }
}
