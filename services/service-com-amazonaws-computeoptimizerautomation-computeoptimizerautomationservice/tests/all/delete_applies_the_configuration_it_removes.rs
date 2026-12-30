// SPDX-License-Identifier: CC0-1.0

//! Deleting an organization enrollment configuration is itself one of the calls
//! at which that configuration's effects on the accounts it covers are
//! materialised — so a member account's enrollment status and the organization
//! rule mode an earlier association set on it can both move while this delete is
//! served.
//!
//! RULE: a stored organization enrollment configuration enables Automation for
//! every affected member account that has opted in to Compute Optimizer and takes
//! precedence over the mode an association set on every account it covers,
//! resolved against the organization and the opt-ins AS THEY STAND at whatever
//! call of this service observes them — both facts being records other services
//! own — so the effect was owed from the instant the account became affected and
//! is applied by any such call, a delete included, before the configuration goes.
//! After the delete "Automation stays enabled for affected accounts and earlier
//! account associations aren't restored"
//! (`smithy_query(query="doc",shape="DeleteOrganizationEnrollmentConfiguration")`),
//! the affected accounts being the ones the configuration covered right up to
//! its removal, "including accounts that join later"
//! (`smithy_query(query="doc",shape="PutOrganizationEnrollmentConfiguration")`).
//!
//! The rows span what the rule generalises over: which half the delete has left
//! to apply (the enabling one, the rule-mode one, or both), which node the
//! configuration sits on (an OU, an OU nested under it, the organization root),
//! both `OrganizationRuleMode` values, and when the opt-in arrives (before the
//! put, after it, never — the enabling half turns on it, the rule-mode half does
//! not). The rows where the account ends up outside the configuration's reach are
//! the control: nothing of theirs moves, so no row passes by writing to every
//! enrollment in the store.
//!
//! Each case reads the store WHERE THE HANDLERS WRITE IT between the two calls,
//! never over the wire: every wire read of this service observes the organization
//! too, and such a read would be the call that applied the configuration instead
//! of the delete under test.
//!
//! Where each account sits and what it opted in to are PRECONDITIONS written
//! where the services that own them write them — the hierarchy in the
//! Organizations store, the opt-in in Compute Optimizer's — because the
//! Organizations operations that place an account under a node are not
//! implemented yet. The association, the put, the delete and the read-back go
//! over this service's own wire.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use super::account_association::stored_enrollment;
use super::automation_rule_lifecycle::{call_ok, member, string_member};
use super::configuration_drops_rule_modes_of_accounts_that_join_later::{associate, delete};
use super::organization_configuration_enables_automation::{
    listed_account, organizational_unit_target, put, stored_action_ids, Organization, ANY_ALLOWED,
    ENABLED_STATUS, MANAGEMENT_STATUS_REASON, NONE_ALLOWED, NOT_ENABLED_STATUS, UNDER_SIBLING,
};
use super::organization_configuration_opt_in_restriction::seed_compute_optimizer_opt_in;
use super::organization_configuration_reaches_accounts_that_join_later::{
    emulator_without_the_joiner, join_organization, whole_inventory, JOINS_LATER,
};

/// When Compute Optimizer records the watched account's opt-in, relative to the
/// put that stores the configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OptedIn {
    /// Already recorded when the put arrives.
    Before,
    /// Recorded afterwards, so the put enabled nothing for the account.
    After,
    /// Never recorded: the enabling half leaves the account out for good.
    Never,
}

/// One row: the case name, how the put names its target, the mode it stores,
/// which node the organization places the watched account under and whether it
/// places it at all, whether an association set a mode of the account's own
/// first, when its opt-in arrives, and whether the configuration COVERS it by the
/// time the delete arrives.
struct Row {
    case: &'static str,
    target_of: fn(&Organization) -> Value,
    mode: &'static str,
    parent_of: fn(&Organization) -> String,
    placed: bool,
    associated: bool,
    opts_in: OptedIn,
    covered: bool,
}

/// The table: each half of a configuration the delete can be the first call to
/// apply, at each level of the organization and in both modes, with the accounts
/// the configuration never reaches as the control.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // Only the enabling half is left: the account carries no mode of its
            // own, and it joined the configured node after the put.
            case: "an-opted-in-account-joins-the-configured-unit-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            placed: true,
            associated: false,
            opts_in: OptedIn::Before,
            covered: true,
        },
        Row {
            case: "an-opted-in-account-joins-a-unit-nested-under-the-configured-one",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.inner.clone(),
            placed: true,
            associated: false,
            opts_in: OptedIn::Before,
            covered: true,
        },
        Row {
            // Both facts the enabling half turns on arrive after the put.
            case: "an-account-joins-under-the-configured-root-and-opts-in-after-the-put",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            placed: true,
            associated: false,
            opts_in: OptedIn::After,
            covered: true,
        },
        Row {
            // Both halves are left: an associated, opted-in account joins the
            // configured node after the put.
            case: "an-associated-opted-in-account-joins-the-configured-unit",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.outer.clone(),
            placed: true,
            associated: true,
            opts_in: OptedIn::Before,
            covered: true,
        },
        Row {
            // Only the rule-mode half is left: that half covers every account the
            // target reaches, whether or not it has opted in to anything.
            case: "an-associated-account-opted-in-to-nothing-joins-the-configured-root",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            placed: true,
            associated: true,
            opts_in: OptedIn::Never,
            covered: true,
        },
        Row {
            // Control: the configuration sits on a node the account joined no
            // part of, so it covers that account at no point.
            case: "an-associated-account-joins-a-unit-no-configuration-applies-to",
            target_of: |organization| organizational_unit_target(&organization.outer),
            mode: ANY_ALLOWED,
            parent_of: |organization| organization.sibling.clone(),
            placed: true,
            associated: true,
            opts_in: OptedIn::Before,
            covered: false,
        },
        Row {
            // Control: the organization never holds the account, so neither an
            // OU nor the organization root reaches it.
            case: "an-associated-account-the-organization-never-holds",
            target_of: |organization| organizational_unit_target(&organization.root),
            mode: NONE_ALLOWED,
            parent_of: |organization| organization.root.clone(),
            placed: false,
            associated: true,
            opts_in: OptedIn::Before,
            covered: false,
        },
    ]
}

/// The enrollment status, the organization rule mode of the account's own and the
/// recommended-action inventory the store holds for the watched account, read
/// where the handlers write them.
fn stored(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
) -> (String, Option<String>, Vec<String>) {
    let enrollment = stored_enrollment(engine, JOINS_LATER);
    (
        enrollment.status,
        enrollment.organization_rule_mode,
        stored_action_ids(engine, JOINS_LATER),
    )
}

/// A delete applies what the configuration owed every account it covered at that
/// instant, and only then removes it: the account the organization placed under
/// the configured node after the put ends up enabled, with no mode of its own
/// left — while an account the configuration never covered is left exactly as it
/// was.
#[tokio::test]
async fn a_delete_applies_what_the_configuration_owed_before_removing_it() {
    for row in rows() {
        let case = row.case;
        // One fresh store per case, so each is judged on the state its own calls
        // put there.
        let (router, engine, organization) = emulator_without_the_joiner();

        if row.associated {
            associate(&router, JOINS_LATER, case).await;
        }
        if row.opts_in == OptedIn::Before {
            seed_compute_optimizer_opt_in(&engine, JOINS_LATER);
        }

        let target = (row.target_of)(&organization);
        put(&router, &target, row.mode, case).await;

        // The facts that bring the account into the configuration's reach arrive
        // AFTER the put, in the stores that own them, so no call of this service
        // has observed them yet.
        if row.placed {
            join_organization(&engine, JOINS_LATER, &(row.parent_of)(&organization));
        }
        if row.opts_in == OptedIn::After {
            seed_compute_optimizer_opt_in(&engine, JOINS_LATER);
        }

        // What the store holds with the delete still to come: whatever the
        // account carries, the put cannot have applied anything to it.
        let expected_before = (
            if row.associated {
                ENABLED_STATUS.to_string()
            } else {
                NOT_ENABLED_STATUS.to_string()
            },
            row.associated.then(|| ANY_ALLOWED.to_string()),
            if row.associated {
                whole_inventory(JOINS_LATER)
            } else {
                Vec::new()
            },
        );
        let before = stored(&engine);
        assert_eq!(
            before, expected_before,
            "case {case:?}: before the delete {JOINS_LATER} carries only what its own calls left \
             it, so the store must hold {expected_before:?}, got {before:?}"
        );

        // The delete: the FIRST call of this service since the account came into
        // the configuration's reach.
        delete(&router, &target, case).await;

        // The configuration covered the account right up to its removal, so the
        // delete leaves Automation enabled for it and restores no association;
        // an account it never covered keeps the mode its association set.
        let enabled_by_the_configuration = row.covered && row.opts_in != OptedIn::Never;
        let expected_status = if row.associated || enabled_by_the_configuration {
            ENABLED_STATUS.to_string()
        } else {
            NOT_ENABLED_STATUS.to_string()
        };
        let expected_after = (
            expected_status.clone(),
            if row.covered {
                None
            } else {
                row.associated.then(|| ANY_ALLOWED.to_string())
            },
            if row.associated || enabled_by_the_configuration {
                whole_inventory(JOINS_LATER)
            } else {
                Vec::new()
            },
        );
        let after = stored(&engine);
        assert_eq!(
            after, expected_after,
            "case {case:?}: the configuration covered {JOINS_LATER} (covered: {}, opted in: {:?}) \
             up to its removal, so the delete must leave the store holding {expected_after:?}, got \
             {after:?}",
            row.covered, row.opts_in
        );

        // The same account over the wire, through the reader that reports an
        // account's Automation enrollment.
        let listed = listed_account(&router, JOINS_LATER, case)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: {JOINS_LATER} has a stored enrollment, so it is listed")
            });
        assert_eq!(
            string_member(&listed, "status"),
            expected_status,
            "case {case:?}: after the delete {JOINS_LATER} must be reported at {expected_status}, \
             got {listed}"
        );

        // The management account is covered by no configuration, so no delete
        // moves its enrollment either: the reason its status carries is still
        // the one the fixture seeded.
        let management = listed_account(&router, &state::caller_account_id(), case)
            .await
            .expect("the calling account is opted in, so this service knows it");
        assert_eq!(
            management.get("statusReason").and_then(Value::as_str),
            Some(MANAGEMENT_STATUS_REASON),
            "case {case:?}: a configuration never covers the management account, so its stored \
             enrollment is untouched, got {management}"
        );
    }
}

/// What the configuration owed the account does not depend on which call applied
/// it: a store where a read observed the organization before the delete and a
/// store where the delete was the first call to observe it end up holding the
/// same enrollment.
#[tokio::test]
async fn the_delete_leaves_what_a_read_before_it_would_have_left() {
    let mut outcomes: Vec<(String, Option<String>, Vec<String>)> = Vec::new();
    for read_first in [false, true] {
        let case = if read_first {
            "a-read-observes-the-organization-before-the-delete"
        } else {
            "the-delete-is-the-first-call-to-observe-the-organization"
        };
        let (router, engine, organization) = emulator_without_the_joiner();
        let target = organizational_unit_target(&organization.outer);

        associate(&router, JOINS_LATER, case).await;
        seed_compute_optimizer_opt_in(&engine, JOINS_LATER);
        put(&router, &target, ANY_ALLOWED, case).await;
        join_organization(&engine, JOINS_LATER, &organization.inner);

        if read_first {
            let listed = listed_account(&router, JOINS_LATER, case)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: {JOINS_LATER} has a stored enrollment"));
            assert_eq!(
                string_member(&listed, "status"),
                ENABLED_STATUS,
                "case {case:?}: the stored configuration owes {JOINS_LATER} the enabled status \
                 from the moment it joined the configured node, got {listed}"
            );
        }

        delete(&router, &target, case).await;
        outcomes.push(stored(&engine));
    }

    assert_eq!(
        outcomes[0], outcomes[1],
        "the configuration's effect is a function of the stores alone, so which call applied it \
         changes nothing: {outcomes:?}"
    );
    assert_eq!(
        outcomes[0],
        (
            ENABLED_STATUS.to_string(),
            None,
            whole_inventory(JOINS_LATER)
        ),
        "whichever call applied it, {JOINS_LATER} ends up enabled with no mode of its own, got {:?}",
        outcomes[0]
    );
}

/// The rule is not about one operation: a `DisassociateAccounts` whose own
/// removal writes nothing is equally a call at which a stored configuration's
/// owed enablement is applied, so an account it does not name gains its
/// enrollment entry while that call is served.
#[tokio::test]
async fn a_removal_that_writes_nothing_applies_the_same_thing() {
    let case = "a-disassociation-of-an-account-no-configuration-covers";
    let (router, engine, organization) = emulator_without_the_joiner();

    put(
        &router,
        &organizational_unit_target(&organization.outer),
        ANY_ALLOWED,
        case,
    )
    .await;
    join_organization(&engine, JOINS_LATER, &organization.outer);
    seed_compute_optimizer_opt_in(&engine, JOINS_LATER);

    let before = stored(&engine);
    assert_eq!(
        before,
        (NOT_ENABLED_STATUS.to_string(), None, Vec::new()),
        "case {case:?}: the put ran before {JOINS_LATER} was affected, so the store holds no \
         enrollment of its own for it yet, got {before:?}"
    );

    // The removal itself writes nothing: the account it names sits in a unit the
    // configuration does not reach, and the enrollment store has never seen it.
    let answered = call_ok(
        &router,
        "DisassociateAccounts",
        &json!({"accountIds": [UNDER_SIBLING]}),
        case,
    )
    .await;
    assert_eq!(
        member(&answered, "accountIds"),
        &json!([UNDER_SIBLING]),
        "case {case:?}: {UNDER_SIBLING} carries no association, so the store reports it not \
         associated, got {answered}"
    );
    let named = stored_enrollment(&engine, UNDER_SIBLING);
    assert_eq!(
        (
            named.status.as_str(),
            named.organization_rule_mode.as_deref(),
            named.last_updated_timestamp.is_none(),
        ),
        (NOT_ENABLED_STATUS, None, true),
        "case {case:?}: the removal grows the store by nothing, so {UNDER_SIBLING} still has no \
         enrollment of its own, got {named:?}"
    );

    let after = stored(&engine);
    assert_eq!(
        after,
        (
            ENABLED_STATUS.to_string(),
            None,
            whole_inventory(JOINS_LATER)
        ),
        "case {case:?}: the configuration owed {JOINS_LATER} its enablement from the moment it \
         joined the configured node, so this call applied it, got {after:?}"
    );
}
