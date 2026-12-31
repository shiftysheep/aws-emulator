// SPDX-License-Identifier: CC0-1.0

//! End-to-end coverage of the child health checks a `CALCULATED` configuration names being
//! RESOLVED against the account's health checks before anything is written.
//!
//! The rules under test:
//!
//! * a configuration whose `HealthCheckConfig$ChildHealthChecks` names an id that resolves to
//!   no health check this account can add up — one that was never created, one that was
//!   created and later deleted, or one naming a health check that is itself `CALCULATED` — is
//!   refused `InvalidInput` (HTTP 400), with the one sentence the service states for that
//!   fault: fixed text naming the fault, and the ids the REQUEST named that resolve to
//!   nothing, in the order it named them. A CALCULATED check is "healthy" as a function of its
//!   children (`HealthCheckConfig$ChildHealthChecks`,
//!   `smithy_query(query="shape",shape="HealthCheckConfig")`), so a child it names has to be a
//!   health check the account holds and one whose health Route 53 OBSERVES rather than one
//!   whose health is itself derived from other health checks — the same rule on the create
//!   that persists the list and on the update that replaces it. That a CALCULATED health check
//!   the account HOLDS is not a child another one can add up is the service's recorded answer
//!   rather than anything the model states: the create naming such an id is answered that same
//!   sentence.
//! * a create the service REFUSES creates nothing, so the `CallerReference` it carried is not
//!   consumed: the next create under that same reference is served 201 with the health check
//!   and its `Location` header. `HealthCheckAlreadyExists` (HTTP 409) is documented for
//!   exactly two requests — one reusing an existing health check's caller reference with
//!   differing values, and one reusing the reference of a health check that was created and
//!   later deleted — and a request that never created a health check is neither.
//!
//! The rows span what each rule generalises over: for the refusal, how many of the named
//! children are unresolvable (one, several, all), where they sit among resolvable ones, and
//! why each one does not resolve (an id that was never minted, one whose health check was
//! deleted, one naming a calculated health check); for the caller reference, the CLASS of
//! refusal the first attempt got (a dangling child, a repeated child, a member foreign to the
//! type, a value outside a published bound), each retried under the very same reference.

use smithy_server_runtime::MultiServiceRouter;

use crate::health_check_deletion::delete_health_check;
use crate::health_check_updates::{reported_version, update_health_check};
use crate::health_checks::{
    create_health_check, get_health_check, health_check_count, health_check_id,
};
use crate::hosted_zone_records::{router, Reply};
use crate::refusal_message_rules::message_of;

/// The one input error this service's model declares (`InvalidInput`, HTTP 400).
const INVALID_INPUT: &str = "InvalidInput";

/// The fixed half of the sentence a configuration naming unresolvable children is refused
/// with, pinned HERE rather than read off the service's own constant: the text is the thing
/// under test, so an edit to that constant has to fail these tests.
const UNRESOLVED_CHILDREN_PREFIX: &str =
    "Invalid parameter : Child health check IDs do not exist or are deleted: ";

/// An id no health check of the account was ever minted under.
const NEVER_MINTED: &str = "4d6d1dc7-3f23-4f5a-9d1d-5f3a9b9d0c11";

/// A second one, so a row can name more than one unresolvable child.
const ALSO_NEVER_MINTED: &str = "9c0a6b2e-77b1-4a0e-8d44-2f0c6b7e1a22";

/// A `CALCULATED` configuration naming `children`, with a threshold of one.
fn calculated(children: &[String]) -> String {
    format!(
        "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>{}",
        child_list(children)
    )
}

/// The `ChildHealthChecks` element naming `children`, as a request writes it.
fn child_list(children: &[String]) -> String {
    let entries: String = children
        .iter()
        .map(|child| format!("<ChildHealthCheck>{child}</ChildHealthCheck>"))
        .collect();
    format!("<ChildHealthChecks>{entries}</ChildHealthChecks>")
}

/// Create `count` TCP health checks, each a health check of the account, and answer their
/// ids. They exist only to be named as children of a `CALCULATED` one.
async fn children(router: &MultiServiceRouter, tag: &str, count: usize) -> Vec<String> {
    let mut ids = Vec::new();
    for index in 0..count {
        let created = create_health_check(
            router,
            &format!("{tag}-child-{index}"),
            &format!(
                "<Type>TCP</Type><IPAddress>8.8.8.{}</IPAddress><Port>443</Port>",
                index + 1
            ),
        )
        .await;
        ids.push(health_check_id(&created, "a child"));
    }
    ids
}

/// The health checks the tables below name as children: two TCP checks the account holds,
/// whose health Route 53 observes, and — as the third — a `CALCULATED` one, which the account
/// also holds but which no calculated check can add up.
async fn held_health_checks(router: &MultiServiceRouter, tag: &str) -> Vec<String> {
    let mut held = children(router, tag, 2).await;
    let calculated_child = create_health_check(
        router,
        &format!("{tag}-calculated-child"),
        &calculated(&held[0..1]),
    )
    .await;
    assert_eq!(
        calculated_child.status, 201,
        "the calculated health check the rows name must be created, got {} with body {}",
        calculated_child.status, calculated_child.body
    );
    held.push(health_check_id(&calculated_child, "a calculated child"));
    held
}

/// One child list that names at least one id the account holds no health check for: how it
/// is built out of the ids the test holds, and which of those entries the refusal must name.
struct UnresolvedRow {
    case: &'static str,
    /// The list the request names. `{held-N}` is replaced with the id of the Nth health check
    /// the account holds, so a row says WHERE the unresolvable entries sit.
    named: &'static [&'static str],
    /// The entries of `named` the sentence must list, in order — the unresolvable ones.
    unresolved: &'static [&'static str],
}

/// The lists that name unresolvable children. The rows differ along how many entries do not
/// resolve, where they sit among entries that do, and how many resolvable children sit
/// beside them.
const UNRESOLVED_ROWS: &[UnresolvedRow] = &[
    UnresolvedRow {
        case: "one id that was never minted, and nothing else",
        named: &[NEVER_MINTED],
        unresolved: &[NEVER_MINTED],
    },
    UnresolvedRow {
        case: "two ids that were never minted",
        named: &[NEVER_MINTED, ALSO_NEVER_MINTED],
        unresolved: &[NEVER_MINTED, ALSO_NEVER_MINTED],
    },
    UnresolvedRow {
        case: "an unresolvable id after a child the account holds",
        named: &["{held-0}", NEVER_MINTED],
        unresolved: &[NEVER_MINTED],
    },
    UnresolvedRow {
        case: "an unresolvable id before a child the account holds",
        named: &[NEVER_MINTED, "{held-0}"],
        unresolved: &[NEVER_MINTED],
    },
    UnresolvedRow {
        case: "an unresolvable id between two children the account holds",
        named: &["{held-0}", NEVER_MINTED, "{held-1}"],
        unresolved: &[NEVER_MINTED],
    },
    UnresolvedRow {
        case: "two unresolvable ids around a child the account holds",
        named: &[ALSO_NEVER_MINTED, "{held-1}", NEVER_MINTED],
        unresolved: &[ALSO_NEVER_MINTED, NEVER_MINTED],
    },
    UnresolvedRow {
        case: "an id naming a health check that is itself calculated",
        named: &["{held-2}"],
        unresolved: &["{held-2}"],
    },
    UnresolvedRow {
        case: "a calculated health check beside one the account can add up",
        named: &["{held-0}", "{held-2}"],
        unresolved: &["{held-2}"],
    },
    UnresolvedRow {
        case: "a calculated health check beside an id that was never minted",
        named: &["{held-2}", NEVER_MINTED],
        unresolved: &["{held-2}", NEVER_MINTED],
    },
];

/// `named` with each `{held-N}` placeholder replaced by the id of the Nth health check the
/// account holds.
fn filled(named: &[&str], held: &[String]) -> Vec<String> {
    named
        .iter()
        .map(|entry| match entry.strip_prefix("{held-") {
            Some(rest) => {
                let at: usize = rest
                    .trim_end_matches('}')
                    .parse()
                    .expect("a held-child placeholder names an index");
                held[at].clone()
            }
            None => (*entry).to_string(),
        })
        .collect()
}

/// Assert that `reply` is the unresolvable-children refusal: HTTP 400, `InvalidInput`, the
/// fixed sentence, and the unresolvable ids the request named — and nothing else it named.
fn assert_unresolved_children_refused(
    reply: &Reply,
    case: &str,
    unresolved: &[String],
    resolvable: &[String],
) {
    assert_eq!(
        reply.status, 400,
        "case {case:?}: expected HTTP 400, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        INVALID_INPUT,
        "case {case:?}: expected {INVALID_INPUT}, got {:?}; body {}",
        reply.error_code(),
        reply.body
    );
    let got = message_of(reply, case);
    let expected = format!("{UNRESOLVED_CHILDREN_PREFIX}{}", unresolved.join(", "));
    assert_eq!(
        got, expected,
        "case {case:?}: expected message {expected:?}, got {got:?}"
    );
    // The variable half is the unresolvable ids ALONE: a child the account does hold is not
    // one the caller got wrong, so it is not named.
    for id in resolvable {
        assert!(
            !got.contains(id.as_str()),
            "case {case:?}: the sentence must name only the ids that resolve to nothing, \
             got {got:?} naming {id}"
        );
    }
}

#[tokio::test]
async fn a_create_naming_a_child_the_account_does_not_hold_is_refused_and_persists_nothing() {
    let router = router();
    // The children the rows are built out of, each a health check the account holds.
    let held = held_health_checks(&router, "unresolved-create").await;

    for (index, row) in UNRESOLVED_ROWS.iter().enumerate() {
        let named = filled(row.named, &held);
        let unresolved = filled(row.unresolved, &held);
        let resolvable: Vec<String> = named
            .iter()
            .filter(|id| !unresolved.contains(id))
            .cloned()
            .collect();
        let before = health_check_count(&router, row.case).await;
        let refused = create_health_check(
            &router,
            &format!("unresolved-create-parent-{index}"),
            &calculated(&named),
        )
        .await;
        assert_unresolved_children_refused(&refused, row.case, &unresolved, &resolvable);
        let count = health_check_count(&router, row.case).await;
        assert_eq!(
            count, before,
            "case {:?}: a refused create must persist nothing, got HealthCheckCount {count} \
             against {before}",
            row.case
        );
    }

    // The control: the same rows with the unresolvable entries taken out are created, so what
    // the refusals above are about is the unresolvable id and nothing else about the list.
    for (index, row) in UNRESOLVED_ROWS.iter().enumerate() {
        let named = filled(row.named, &held);
        let unresolved = filled(row.unresolved, &held);
        let list: Vec<String> = named
            .into_iter()
            .filter(|id| !unresolved.contains(id))
            .collect();
        let created = create_health_check(
            &router,
            &format!("resolvable-create-parent-{index}"),
            &calculated(&list),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {:?} with the unresolvable ids removed: expected 201, got {} with body {}",
            row.case, created.status, created.body
        );
        let id = health_check_id(&created, row.case);
        let read = get_health_check(&router, &id).await;
        let stored = read.all("HealthCheckConfig/ChildHealthChecks/ChildHealthCheck");
        assert_eq!(
            stored.len(),
            list.len(),
            "case {:?} with the unresolvable ids removed: expected the {} entries the request \
             named, got {stored:?}",
            row.case,
            list.len()
        );
    }
}

#[tokio::test]
async fn an_update_naming_a_child_the_account_does_not_hold_is_refused_and_changes_nothing() {
    let router = router();
    let held = held_health_checks(&router, "unresolved-update").await;

    // The health check the updates are asked of: a CALCULATED one holding a single child, so
    // every refusal below has a stored list to leave alone.
    let created = create_health_check(
        &router,
        "unresolved-update-parent",
        &calculated(&held[0..1]),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "the parent must be created, got {} with body {}",
        created.status, created.body
    );
    let parent = health_check_id(&created, "the parent");
    let version_before = reported_version(&created, "the parent");

    for row in UNRESOLVED_ROWS {
        let named = filled(row.named, &held);
        let unresolved = filled(row.unresolved, &held);
        let resolvable: Vec<String> = named
            .iter()
            .filter(|id| !unresolved.contains(id))
            .cloned()
            .collect();
        let refused = update_health_check(&router, &parent, &child_list(&named)).await;
        assert_unresolved_children_refused(&refused, row.case, &unresolved, &resolvable);

        // The stored configuration is untouched, and so is the counter an update that WAS
        // applied would have moved.
        let read = get_health_check(&router, &parent).await;
        let stored = read.all("HealthCheckConfig/ChildHealthChecks/ChildHealthCheck");
        assert_eq!(
            stored,
            vec![held[0].as_str()],
            "case {:?}: a refused update must leave the stored child list alone, got {stored:?}",
            row.case
        );
        let version = reported_version(&read, row.case);
        assert_eq!(
            version, version_before,
            "case {:?}: a refused update must not move HealthCheckVersion, got {version} \
             against {version_before}",
            row.case
        );
    }

    // A calculated health check cannot add ITSELF up either: its own id names a CALCULATED
    // health check, so it resolves to nothing exactly as another one does.
    let itself = std::slice::from_ref(&parent);
    let refused = update_health_check(&router, &parent, &child_list(itself)).await;
    assert_unresolved_children_refused(
        &refused,
        "a calculated health check naming itself as a child",
        itself,
        &[],
    );
}

#[tokio::test]
async fn a_child_whose_health_check_was_deleted_resolves_to_nothing() {
    let router = router();
    let held = children(&router, "deleted-child", 2).await;
    let deleted = held[1].clone();
    let removed = delete_health_check(&router, &deleted).await;
    assert_eq!(
        removed.status, 200,
        "the child must be deleted, got {} with body {}",
        removed.status, removed.body
    );

    // The create: the deleted child resolves to nothing, exactly as an id that never named a
    // health check does, and the one that is still held is not named by the sentence.
    let named = vec![held[0].clone(), deleted.clone()];
    let refused = create_health_check(&router, "deleted-child-parent", &calculated(&named)).await;
    assert_unresolved_children_refused(
        &refused,
        "a child that was created and later deleted",
        std::slice::from_ref(&deleted),
        std::slice::from_ref(&held[0]),
    );

    // And the update, over a health check that already holds the child that is still there.
    let created = create_health_check(
        &router,
        "deleted-child-update-parent",
        &calculated(&held[0..1]),
    )
    .await;
    let parent = health_check_id(&created, "the parent");
    let refused = update_health_check(&router, &parent, &child_list(&named)).await;
    assert_unresolved_children_refused(
        &refused,
        "an update naming a child that was deleted",
        std::slice::from_ref(&deleted),
        std::slice::from_ref(&held[0]),
    );
}

/// One refused create and the configuration the caller corrects it to: both carry the SAME
/// `CallerReference`, so the row proves the refusal consumed nothing.
struct RetryRow {
    case: &'static str,
    /// The `HealthCheckConfig` the first, refused attempt carries. `{held}` is replaced with
    /// the id of a health check the account holds.
    refused: &'static str,
    /// The configuration the retry carries, built the same way.
    corrected: &'static str,
}

/// The refusal classes a create is retried after. The rows differ along WHY the first
/// attempt was refused — a child that resolves to nothing, a child named twice, a member
/// foreign to the health check's type, and a value outside a published bound — so the rule
/// is about a refused create rather than about any one refusal.
const RETRY_ROWS: &[RetryRow] = &[
    RetryRow {
        case: "a child health check id that resolves to nothing",
        refused: "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
                  <ChildHealthChecks><ChildHealthCheck>{never-minted}</ChildHealthCheck>\
                  </ChildHealthChecks>",
        corrected: "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
                    <ChildHealthChecks><ChildHealthCheck>{held}</ChildHealthCheck>\
                    </ChildHealthChecks>",
    },
    RetryRow {
        case: "one child health check named twice",
        refused: "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
                  <ChildHealthChecks><ChildHealthCheck>{held}</ChildHealthCheck>\
                  <ChildHealthCheck>{held}</ChildHealthCheck></ChildHealthChecks>",
        corrected: "<Type>CALCULATED</Type><HealthThreshold>1</HealthThreshold>\
                    <ChildHealthChecks><ChildHealthCheck>{held}</ChildHealthCheck>\
                    </ChildHealthChecks>",
    },
    RetryRow {
        case: "a member foreign to the health check's type",
        refused: "<Type>TCP</Type><IPAddress>8.8.4.4</IPAddress><Port>443</Port>\
                  <ResourcePath>/health</ResourcePath>",
        corrected: "<Type>TCP</Type><IPAddress>8.8.4.4</IPAddress><Port>443</Port>",
    },
    RetryRow {
        case: "a value outside a published bound",
        refused: "<Type>HTTP</Type><IPAddress>8.8.4.5</IPAddress><Port>80</Port>\
                  <FailureThreshold>11</FailureThreshold>",
        corrected: "<Type>HTTP</Type><IPAddress>8.8.4.5</IPAddress><Port>80</Port>\
                    <FailureThreshold>10</FailureThreshold>",
    },
];

#[tokio::test]
async fn a_refused_create_leaves_its_caller_reference_free_for_the_next_attempt() {
    let router = router();
    let held = children(&router, "retry", 1).await;

    for (index, row) in RETRY_ROWS.iter().enumerate() {
        let reference = format!("retry-reference-{index}");
        let fill = |text: &str| {
            text.replace("{held}", &held[0])
                .replace("{never-minted}", NEVER_MINTED)
        };
        let refused = create_health_check(&router, &reference, &fill(row.refused)).await;
        assert_eq!(
            refused.status, 400,
            "case {:?}: expected the first attempt to be refused 400, got {} with body {}",
            row.case, refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            INVALID_INPUT,
            "case {:?}: expected {INVALID_INPUT} from the first attempt, got {:?}; body {}",
            row.case,
            refused.error_code(),
            refused.body
        );

        // The same caller reference, corrected: the refusal above created nothing, so the
        // reference was never consumed and this request is SERVED rather than answered the
        // caller-reference conflict.
        let created = create_health_check(&router, &reference, &fill(row.corrected)).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected 201 from the corrected retry under the same caller \
             reference, got {} with body {}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.first("HealthCheck/CallerReference"),
            Some(reference.as_str()),
            "case {:?}: the created health check must carry the caller reference the request \
             named; body {}",
            row.case,
            created.body
        );
        let id = health_check_id(&created, row.case);
        let path = format!("/2013-04-01/healthcheck/{id}");
        assert!(
            created
                .location
                .as_deref()
                .is_some_and(|announced| announced.ends_with(&path)),
            "case {:?}: the create must announce the new health check at {path:?}, got {:?}",
            row.case,
            created.location
        );
        assert_eq!(
            reported_version(&created, row.case),
            1,
            "case {:?}: a newly created health check is at its first version",
            row.case
        );
        // And it reads back, so what the create reported is state the account holds.
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the created health check must read back, got {} with body {}",
            row.case, read.status, read.body
        );
        assert_eq!(
            read.first("HealthCheck/CallerReference"),
            Some(reference.as_str()),
            "case {:?}: the read must report the same caller reference; body {}",
            row.case,
            read.body
        );
    }
}
