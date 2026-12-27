// SPDX-License-Identifier: CC0-1.0

//! WHICH resources an initialization counts as established, when the account already holds
//! something under one of the names a server instance profile is filed under.
//!
//! THE RULE UNDER TEST: an initialization has established what an initialized account holds
//! only once the service that OWNS those resources reports the very resources the
//! initialization would establish — for a server instance profile, one holding the role an
//! instance assumes through it, which is the role of the profile's own name carrying the
//! trust policy that lets an instance assume it — so an account holding a profile under that
//! name bound to a role of its own, to a role of that name no instance can assume, or to no
//! role at all, has not got that resource yet. An attempt that cannot establish it records
//! nothing and is answered with the modelled `ValidationException` whose sentence names which
//! kind of resource could not be created; one that CAN complete it answers the modelled empty
//! 204 and leaves IAM reporting the profile holding its own role.
//!
//! The rows differ along what IAM already holds under that name — the role the service's
//! servers run under, a role of the account's own, a role of that name no EC2 instance can
//! assume, no role at all — which is what the rule generalises over: not the request (this
//! operation carries no members) but the state the attempt reads. The preconditions are
//! reached through IAM's OWN front door, so each row starts from a state a client could have
//! put the account in.
//!
//! The sibling suite `account_initialization.rs` pins what an initialization establishes and
//! how an attempt IAM refuses is worded; `initialization_refusal_on_the_wire.rs` pins the
//! framing of that refusal. This one is about what COUNTS as already established, and it
//! drives the same shared harness.

use crate::account_initialization::{
    assert_refusal, assert_uninitialized, Emulator, SERVER_TRUST_POLICY,
};
use service_com_amazonaws_mgn_applicationmigrationservice::state::SERVER_INSTANCE_PROFILES;

/// The status the model states for this operation's success
/// (`smithy_query(query="operation",operation="InitializeService")`: `http` code 204).
const NO_CONTENT_STATUS: u16 = 204;

/// A role of the account's OWN, under a name no initialization establishes — what a row
/// binds into a profile filed under a server profile's name.
const ACCOUNT_OWN_ROLE: &str = "a-role-this-account-created-itself";

/// A trust policy that lets some OTHER service principal assume the role, so no EC2 instance
/// can assume it through the profile that holds it — the one knob the last row turns.
const ANOTHER_PRINCIPALS_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":\
     [{\"Effect\":\"Allow\",\"Principal\":{\"Service\":\"lambda.amazonaws.com\"},\
     \"Action\":\"sts:AssumeRole\"}]}";

/// What the account already holds under the server instance profile's name.
#[derive(Debug, Clone, Copy)]
enum AlreadyHeld {
    /// A profile holding the role an instance assumes through it, as an earlier
    /// initialization leaves it.
    TheProfilesOwnRole,
    /// A profile holding a role of the account's own, which this service's servers do not
    /// run under.
    ARoleOfTheAccountsOwn,
    /// A profile holding a role of the profile's own NAME that no EC2 instance can assume,
    /// which hands a server a role it cannot run under.
    ARoleNoInstanceCanAssume,
    /// A profile holding no role, which hands an instance nothing to assume.
    NoRoleAtAll,
}

/// Put `profile` into the account's IAM through IAM's own API, holding the role `role` names
/// under the trust policy it carries when one is named at all — the ONE seeding path the
/// shared harness owns ([`Emulator::hold_instance_profile`]), with no grant on that role,
/// which is the sibling suite `initialization_establishes_each_server_roles_grant.rs`'s knob.
async fn hold_instance_profile(emulator: &Emulator, profile: &str, role: Option<(&str, &str)>) {
    emulator.hold_instance_profile(profile, role, None).await;
}

/// RULE: only a profile holding the role of its own name that an instance can assume is a
/// resource the initialization has established; a profile the account bound to a role of its
/// own, or to a role of that name no instance can assume, is not, and the attempt that cannot
/// complete it is the modelled refusal naming that kind of resource.
#[tokio::test]
async fn an_initialization_establishes_only_a_profile_holding_its_own_role() {
    // The first of the server instance profiles is the one each row seeds; the second is
    // left for the initialization to establish, so a row shows what the attempt DID manage
    // beside what it could not.
    let seeded = SERVER_INSTANCE_PROFILES
        .first()
        .expect("this service names at least one server instance profile");
    let established = SERVER_INSTANCE_PROFILES.get(1);

    // (case, what the account already holds under that name, the sentence the refusal
    // carries — `None` for a row the initialization completes)
    let rows: [(&str, AlreadyHeld, Option<&str>); 4] = [
        (
            "the profile already holds the role an instance assumes through it",
            AlreadyHeld::TheProfilesOwnRole,
            None,
        ),
        (
            "the profile holds a role of the account's own",
            AlreadyHeld::ARoleOfTheAccountsOwn,
            Some("Failed to create instance profiles"),
        ),
        (
            "the profile holds a role of that name no instance can assume",
            AlreadyHeld::ARoleNoInstanceCanAssume,
            Some("Failed to create instance profiles"),
        ),
        (
            "the profile holds no role at all",
            AlreadyHeld::NoRoleAtAll,
            None,
        ),
    ];

    for (case, already_held, refusal) in rows {
        let emulator = Emulator::new();
        // A FIRST initialization of an account nothing has recorded; the seam states that
        // precondition.
        emulator.withdraw_initialization();
        // The role the account itself bound into that profile, which no attempt may take
        // over: the row's own role, under the trust policy the row gives it.
        let bound = match already_held {
            AlreadyHeld::TheProfilesOwnRole => {
                Some(((*seeded).to_string(), SERVER_TRUST_POLICY))
            }
            AlreadyHeld::ARoleOfTheAccountsOwn => {
                Some((ACCOUNT_OWN_ROLE.to_string(), SERVER_TRUST_POLICY))
            }
            AlreadyHeld::ARoleNoInstanceCanAssume => {
                Some(((*seeded).to_string(), ANOTHER_PRINCIPALS_TRUST_POLICY))
            }
            AlreadyHeld::NoRoleAtAll => None,
        };
        hold_instance_profile(
            &emulator,
            seeded,
            bound
                .as_ref()
                .map(|(role, trust_policy)| (role.as_str(), *trust_policy)),
        )
        .await;

        let answer = emulator.initialize().await;
        let held = emulator.instance_profile_roles(seeded).await;

        let Some(expected_message) = refusal else {
            assert_eq!(
                answer.status,
                NO_CONTENT_STATUS,
                "case {case:?}: expected {NO_CONTENT_STATUS}, got {} with {:?}",
                answer.status,
                answer.text()
            );
            // What the account holds under that name is now the resource an initialized
            // account holds: the profile bound to the role of its own name.
            assert_eq!(
                held.as_deref(),
                Some([(*seeded).to_string()].as_slice()),
                "case {case:?}: expected IAM to report {seeded:?} holding the role of that \
                 name, got {held:?}"
            );
            continue;
        };

        assert_refusal(case, &answer, expected_message);
        assert_uninitialized(case, &emulator).await;
        // The account's own binding is untouched: the attempt established nothing here and
        // took nothing over.
        let bound_role = bound
            .as_ref()
            .map(|(role, _)| role.clone())
            .expect("a refused row binds a role of the account's own");
        assert_eq!(
            held.as_deref(),
            Some([bound_role.clone()].as_slice()),
            "case {case:?}: expected {seeded:?} to still hold only {bound_role:?}, got {held:?}"
        );
        // And what the attempt COULD establish it did: the other server profile holds its
        // own role, so the refusal is about the one resource that could not be created.
        if let Some(established) = established {
            let other = emulator.instance_profile_roles(established).await;
            assert_eq!(
                other.as_deref(),
                Some([(*established).to_string()].as_slice()),
                "case {case:?}: expected IAM to report {established:?} holding the role of \
                 that name, got {other:?}"
            );
        }
    }
}
