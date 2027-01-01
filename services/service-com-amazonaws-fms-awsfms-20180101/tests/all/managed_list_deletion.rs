// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a customer DELETE of a Firewall Manager list may
//! remove: `DeleteAppsList` and `DeleteProtocolsList` against both namespaces of
//! their own kind of list.
//!
//! The rule asserted here, in one sentence: Firewall Manager keeps AWS-MANAGED
//! (default) lists and customer-created lists in separate namespaces, and an
//! operation whose request carries no namespace selector resolves a `ListId`
//! only among the CUSTOMER lists — so a delete removes a customer list and
//! answers the modelled `ResourceNotFoundException`, changing nothing, for an id
//! that names a managed list.
//!
//! The model is what splits the namespaces: `GetAppsListRequest` declares
//! `DefaultList` and `ListAppsListsRequest` declares `DefaultLists` (likewise
//! `GetProtocolsListRequest` / `ListProtocolsListsRequest`), while
//! `DeleteAppsListRequest` and `DeleteProtocolsListRequest` declare `ListId`
//! alone — so a delete addresses one namespace only, the customer's.
//!
//! The table in [`cases`] is the class the rule ranges over: the rows are the
//! product of the list KIND (applications, protocols) and the list's shape — its
//! member count (none, one, several), its `ListName` at both published bounds of
//! `com.amazonaws.fms#ResourceName` (1..128, from
//! `smithy_query(shape="AppsListData")`), and the tag set it carries (none, one,
//! several). Every assertion is made on every row, against a managed and a
//! customer list seeded alike.
//!
//! Managed lists are seeded through the store because no API creates one (they
//! are AWS's own), and the customer applications list is seeded the same way so
//! the two are arranged alike. A seeded list is
//! then observed only through the WIRE: its tags through `ListTagsForResource`,
//! and the list itself through `GetAppsList` / `GetProtocolsList` in each
//! namespace.
//!
//! [`both_list_collections_answer_the_namespace_store_rule_alike`] asserts the
//! same rule as ONE rule: it walks each collection through the same sequence of
//! operations and compares the two walks against each other as well as against
//! the walk the rule prescribes, so a change that reached only one collection
//! fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_fms_awsfms_20180101::ops::types::App;
use service_com_amazonaws_fms_awsfms_20180101::state;
use smithy_server_runtime::MultiServiceRouter;

// The wire harness and the store/seeding helpers live in one place for this test
// target, so no two suites can drift in how a request is signed, how an error
// envelope is read or how a resource is seeded.
use crate::administrator_gated_operations::{
    associate_admin, seed_apps_list, seed_protocols_list, with_store,
};
use crate::policy_lifecycle::{call, emulator_with_engine, error_code, REGION};
use crate::tagging_and_managing_admins::{list_tags, tag_list, tag_pairs};

/// The two kinds of Firewall Manager list that are split into a managed and a
/// customer namespace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    AppsList,
    ProtocolsList,
}

const KINDS: [Kind; 2] = [Kind::AppsList, Kind::ProtocolsList];

impl Kind {
    /// The delete operation a customer calls for this kind of list.
    fn delete_operation(self) -> &'static str {
        match self {
            Kind::AppsList => "DeleteAppsList",
            Kind::ProtocolsList => "DeleteProtocolsList",
        }
    }

    /// The reader a customer calls for this kind of list.
    fn get_operation(self) -> &'static str {
        match self {
            Kind::AppsList => "GetAppsList",
            Kind::ProtocolsList => "GetProtocolsList",
        }
    }

    /// The output member the list itself is reported under
    /// (`GetAppsListResponse$AppsList` /
    /// `GetProtocolsListResponse$ProtocolsList`) — which is also the member the
    /// list's own entries live under inside it.
    fn list_member(self) -> &'static str {
        match self {
            Kind::AppsList => "AppsList",
            Kind::ProtocolsList => "ProtocolsList",
        }
    }

    /// This kind's ARN for `list_id`, built by the service's own ARN helper so
    /// the test writes no ARN literal.
    fn arn_of(self, list_id: &str) -> String {
        match self {
            Kind::AppsList => state::apps_list_arn(REGION, list_id),
            Kind::ProtocolsList => state::protocols_list_arn(REGION, list_id),
        }
    }

    /// Seed one list of this kind in the namespace `default_list` selects, with
    /// `members` entries in it.
    fn seed(
        self,
        store: &mut state::ComAmazonawsFmsAwsfms20180101State,
        list_id: &str,
        list_name: &str,
        members: &[String],
        default_list: bool,
    ) {
        match self {
            Kind::AppsList => {
                seed_apps_list(
                    store,
                    REGION,
                    list_id,
                    list_name,
                    &apps(members),
                    default_list,
                );
            }
            Kind::ProtocolsList => {
                let protocols: Vec<&str> = members.iter().map(String::as_str).collect();
                seed_protocols_list(store, list_id, list_name, &protocols, default_list);
            }
        }
    }

    /// The wire value a reader must report for the list's own entry array: `App`
    /// structures for an applications list, protocol tokens for a protocols
    /// list.
    fn reported_members(self, members: &[String]) -> Value {
        match self {
            Kind::AppsList => Value::Array(
                apps(members)
                    .into_iter()
                    .map(|app| {
                        json!({
                            "AppName": app.app_name,
                            "Protocol": app.protocol,
                            "Port": app.port,
                        })
                    })
                    .collect(),
            ),
            Kind::ProtocolsList => json!(members),
        }
    }

    /// Whether this kind's store still holds a list under `list_id`, and the
    /// `ListName` it holds for it.
    fn stored_name(
        self,
        store: &state::ComAmazonawsFmsAwsfms20180101State,
        list_id: &str,
    ) -> Option<String> {
        match self {
            Kind::AppsList => store
                .apps_lists
                .get(list_id)
                .map(|record| record.list.list_name.clone()),
            Kind::ProtocolsList => store
                .protocols_lists
                .get(list_id)
                .map(|record| record.list.list_name.clone()),
        }
    }
}

/// `members` as the `App` structures an applications list holds: one
/// application per name, each on a port inside the published `IPPortNumber`
/// range 0..65535 (`smithy_query(shape="App")`).
fn apps(members: &[String]) -> Vec<App> {
    members
        .iter()
        .enumerate()
        .map(|(index, name)| App {
            app_name: name.clone(),
            protocol: "tcp".to_string(),
            port: 80 + index as i64,
        })
        .collect()
}

/// One row of the table: a list shape, seeded once in each namespace.
struct Case {
    /// Names the row in every assertion message.
    name: String,
    list_name: String,
    /// The list's own members: application names for an applications list,
    /// protocol tokens for a protocols list.
    members: Vec<String>,
    /// The `TagList` the row's lists carry, written through `TagResource`.
    tags: Value,
}

fn members(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

/// The list class the rule is asserted over.
///
/// `ListName` is `com.amazonaws.fms#ResourceName` (1..128 characters), and the
/// rows include both published bounds and one in between; the member arrays span
/// none, one and several entries. The protocol tokens are
/// `com.amazonaws.fms#Protocol` values (IP protocol keywords and the protocol
/// NUMBERS naming the same protocols).
fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "one member, no tags".to_string(),
            // The published ResourceName minimum: one character.
            list_name: "a".to_string(),
            members: members(&["TCP"]),
            tags: tag_list(&[]),
        },
        Case {
            name: "several members, one tag".to_string(),
            list_name: "list.with-many_members".to_string(),
            members: members(&["TCP", "UDP", "ICMP", "ESP"]),
            tags: tag_list(&[("team", "network")]),
        },
        Case {
            name: "numeric members, several tags".to_string(),
            // The published ResourceName maximum: 128 characters.
            list_name: "n".repeat(128),
            // 6 is TCP, 17 is UDP, 1 is ICMP.
            members: members(&["6", "17", "1"]),
            tags: tag_list(&[("env", "test"), ("owner", "")]),
        },
        Case {
            name: "no members at all, no tags".to_string(),
            list_name: "empty-list".to_string(),
            members: Vec::new(),
            tags: tag_list(&[]),
        },
    ]
}

/// A well-formed `ListId` — the model's `com.amazonaws.fms#ListId`: exactly 36
/// characters matching `^[a-z0-9A-Z-]{36}$` — derived from `seed`, so each row
/// names its own lists and the suite carries no id literal.
fn list_id(seed: &str) -> String {
    let mut id: String = seed
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    id.truncate(36);
    while id.chars().count() < 36 {
        id.push('-');
    }
    id
}

/// Write `tags` onto the resource `arn` names through the wire, the way a
/// customer tags any Firewall Manager resource.
async fn tag_resource(router: &MultiServiceRouter, arn: &str, tags: &Value, case: &str) {
    if tags.as_array().is_some_and(Vec::is_empty) {
        return;
    }
    let (status, body) = call(
        router,
        "TagResource",
        &json!({ "ResourceArn": arn, "TagList": tags }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected TagResource to answer 200, got {status} with {body}"
    );
}

/// The managed/customer pair of ids a row uses for one kind of list.
fn ids(kind: Kind, index: usize) -> (String, String) {
    let tag = match kind {
        Kind::AppsList => "apps",
        Kind::ProtocolsList => "protocols",
    };
    (
        list_id(&format!("managed-{tag}-{index}")),
        list_id(&format!("customer-{tag}-{index}")),
    )
}

/// The rule: a delete resolves its `ListId` in the CUSTOMER namespace only, so a
/// managed (default) list is refused with `ResourceNotFoundException` and
/// survives the call — tags and all — while the customer list of the same shape
/// is removed.
#[tokio::test]
async fn a_customer_delete_refuses_a_managed_list_and_leaves_it_stored() {
    for kind in KINDS {
        for (index, case) in cases().into_iter().enumerate() {
            let (router, engine) = emulator_with_engine();
            associate_admin(&router).await;

            let (managed_id, customer_id) = ids(kind, index);
            let managed_arn = kind.arn_of(&managed_id);
            let customer_arn = kind.arn_of(&customer_id);
            let case_name = format!("{kind:?} / {}", case.name);

            with_store(&engine, |store| {
                kind.seed(store, &managed_id, &case.list_name, &case.members, true);
                kind.seed(store, &customer_id, &case.list_name, &case.members, false);
            });
            tag_resource(&router, &managed_arn, &case.tags, &case_name).await;
            tag_resource(&router, &customer_arn, &case.tags, &case_name).await;
            // The pairs the row wrote, as the sorted set the tag assertions
            // compare against.
            let expected_tags = tag_pairs(&case.tags);

            // Deleting the managed list is refused, and twice over: a refusal
            // that had written something would answer differently the second
            // time.
            for attempt in 1..=2 {
                let (status, body) = call(
                    &router,
                    kind.delete_operation(),
                    &json!({ "ListId": managed_id }),
                )
                .await;
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "ResourceNotFoundException"),
                    "case {case_name:?} attempt {attempt}: {} must refuse a Firewall Manager \
                     managed list, got {status} with {body}",
                    kind.delete_operation()
                );
            }

            // And it is still there, with the name it was stored under.
            let stored = with_store(&engine, |store| kind.stored_name(store, &managed_id));
            assert_eq!(
                stored.as_deref(),
                Some(case.list_name.as_str()),
                "case {case_name:?}: a refused delete must leave the managed list stored, got \
                 {stored:?}"
            );
            // Its ARN still resolves on the wire, carrying the tags it held: the
            // refused delete dropped neither the list nor its tag-index entry.
            let (status, code, tags) = list_tags(&router, &managed_arn).await;
            assert_eq!(
                (status, code.as_str(), tags),
                (200, "", expected_tags.clone()),
                "case {case_name:?}: the managed list must still carry its tags"
            );

            // The CUSTOMER list of the same shape is in the namespace the delete
            // addresses, so it goes — and a second delete then finds nothing.
            let (status, body) = call(
                &router,
                kind.delete_operation(),
                &json!({ "ListId": customer_id }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected {} to delete the customer list, got {status} with \
                 {body}",
                kind.delete_operation()
            );
            let stored = with_store(&engine, |store| kind.stored_name(store, &customer_id));
            assert_eq!(
                stored, None,
                "case {case_name:?}: a deleted customer list must be gone from state, got \
                 {stored:?}"
            );
            let (status, code, _) = list_tags(&router, &customer_arn).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "ResourceNotFoundException"),
                "case {case_name:?}: a deleted list's ARN must resolve to nothing"
            );
            let (status, body) = call(
                &router,
                kind.delete_operation(),
                &json!({ "ListId": customer_id }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case_name:?}: a deleted list must not be deletable twice, got {status} \
                 with {body}"
            );

            // Deleting the customer list left the managed one of the SAME shape
            // alone.
            let stored = with_store(&engine, |store| kind.stored_name(store, &managed_id));
            assert_eq!(
                stored.as_deref(),
                Some(case.list_name.as_str()),
                "case {case_name:?}: deleting a customer list must not touch the managed list, \
                 got {stored:?}"
            );
        }
    }
}

/// The namespace split is what a reader reports too: a managed list is read back
/// only with `DefaultList: true`, and it still reads back — byte for byte —
/// after a delete attempt, which is the end-to-end round trip for a list that
/// survived.
#[tokio::test]
async fn a_managed_list_still_reads_back_after_a_refused_delete() {
    for kind in KINDS {
        let (router, engine) = emulator_with_engine();
        associate_admin(&router).await;

        for (index, case) in cases().into_iter().enumerate() {
            let (managed_id, customer_id) = ids(kind, index);
            let case_name = format!("{kind:?} / {}", case.name);
            with_store(&engine, |store| {
                kind.seed(store, &managed_id, &case.list_name, &case.members, true);
                kind.seed(store, &customer_id, &case.list_name, &case.members, false);
            });

            // The managed list is in the managed namespace and in no other.
            let (status, before) = call(
                &router,
                kind.get_operation(),
                &json!({ "ListId": managed_id, "DefaultList": true }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected the managed list to be readable, got {status} with \
                 {before}"
            );
            assert_eq!(
                before[kind.list_member()]["ListName"].as_str(),
                Some(case.list_name.as_str()),
                "case {case_name:?}: the managed list must report its stored name, got {before}"
            );
            let (status, body) = call(
                &router,
                kind.get_operation(),
                &json!({ "ListId": managed_id, "DefaultList": false }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case_name:?}: a managed list is not a customer list, got {status} with \
                 {body}"
            );

            let (status, body) = call(
                &router,
                kind.delete_operation(),
                &json!({ "ListId": managed_id }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case_name:?}: {} must refuse a managed list, got {status} with {body}",
                kind.delete_operation()
            );

            // The refused delete changed nothing a reader can see.
            let (status, after) = call(
                &router,
                kind.get_operation(),
                &json!({ "ListId": managed_id, "DefaultList": true }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: the managed list must still be readable, got {status} with \
                 {after}"
            );
            assert_eq!(
                after, before,
                "case {case_name:?}: a refused delete must not change what the reader reports, \
                 got {after}"
            );
            assert_eq!(
                after[kind.list_member()][kind.list_member()],
                kind.reported_members(&case.members),
                "case {case_name:?}: the managed list must keep its own entries, got {after}"
            );

            // While the customer list of the same shape deletes and is then gone
            // from its own namespace.
            let (status, body) = call(
                &router,
                kind.delete_operation(),
                &json!({ "ListId": customer_id }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case_name:?}: expected the customer list to delete, got {status} with \
                 {body}"
            );
            let (status, body) = call(
                &router,
                kind.get_operation(),
                &json!({ "ListId": customer_id, "DefaultList": false }),
            )
            .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ResourceNotFoundException"),
                "case {case_name:?}: a deleted customer list must be gone, got {status} with \
                 {body}"
            );
        }
    }
}

/// What one step of [`walk`] observed: the step, named so it carries nothing of
/// the collection it was taken against, and what the emulator answered.
type Walk = Vec<(&'static str, String)>;

/// A wire answer as an observation: the status alone when it is served, the
/// status and the modelled error code when it is refused. Neither carries an id,
/// an ARN or a member of either collection, so two walks are comparable.
fn outcome(status: u16, body: &Value) -> String {
    if status == 200 {
        "200".to_string()
    } else {
        format!("{status} {}", error_code(body))
    }
}

/// Read the list `list_id` names in the namespace `default_list` selects, as the
/// `(observation, reported ListName)` the reader answered. The name is empty
/// when nothing was served.
async fn read_in_namespace(
    router: &MultiServiceRouter,
    kind: Kind,
    list_id: &str,
    default_list: bool,
) -> (String, String) {
    let (status, body) = call(
        router,
        kind.get_operation(),
        &json!({ "ListId": list_id, "DefaultList": default_list }),
    )
    .await;
    let name = body[kind.list_member()]["ListName"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    (outcome(status, &body), name)
}

/// Delete the list `list_id` names the way a customer does — the request models
/// no namespace selector — as the observation it answered.
async fn delete(router: &MultiServiceRouter, kind: Kind, list_id: &str) -> String {
    let (status, body) = call(
        router,
        kind.delete_operation(),
        &json!({ "ListId": list_id }),
    )
    .await;
    outcome(status, &body)
}

/// The tag set `arn` carries, read through `ListTagsForResource`: the tags when
/// the ARN resolves, the refusal when it resolves to nothing — which is how the
/// tags held on a list's record are observed from the wire.
async fn tags_of(router: &MultiServiceRouter, arn: &str) -> String {
    let (status, code, pairs) = list_tags(router, arn).await;
    if status == 200 {
        format!("200 {pairs:?}")
    } else {
        format!("{status} {code}")
    }
}

/// Whether this kind's store still holds the row's list, as an observation
/// carrying only the `ListName` the row gave both collections alike.
fn stored(engine: &Arc<engine::InMemoryEngine>, kind: Kind, list_id: &str) -> String {
    match with_store(engine, |store| kind.stored_name(store, list_id)) {
        Some(name) => format!("stored as {name:?}"),
        None => "absent".to_string(),
    }
}

/// Walk ONE list collection through the whole namespaced-list store rule: read
/// the row's managed and customer list in each namespace, then delete each of
/// them, then delete the customer one again — observing, at every step, the wire
/// answer, what the store still holds and what tags the list's ARN still
/// carries.
///
/// The observations name no id, ARN or projection of the collection they were
/// taken against, so the walk over the applications lists and the walk over the
/// protocols lists are directly comparable.
async fn walk(kind: Kind, case: &Case, index: usize) -> Walk {
    let (router, engine) = emulator_with_engine();
    associate_admin(&router).await;

    let (managed_id, customer_id) = ids(kind, index);
    let managed_arn = kind.arn_of(&managed_id);
    let customer_arn = kind.arn_of(&customer_id);
    let case_name = format!("{kind:?} / {}", case.name);
    with_store(&engine, |store| {
        kind.seed(store, &managed_id, &case.list_name, &case.members, true);
        kind.seed(store, &customer_id, &case.list_name, &case.members, false);
    });
    tag_resource(&router, &managed_arn, &case.tags, &case_name).await;
    tag_resource(&router, &customer_arn, &case.tags, &case_name).await;

    let mut walk: Walk = Vec::new();
    // The lookup half of the rule, over both namespaces of this collection.
    let (served, name) = read_in_namespace(&router, kind, &managed_id, true).await;
    walk.push(("read the managed list in the managed namespace", served));
    walk.push(("the name the managed list reads back under", name));
    let (served, _) = read_in_namespace(&router, kind, &managed_id, false).await;
    walk.push(("read the managed list as a customer list", served));
    let (served, name) = read_in_namespace(&router, kind, &customer_id, false).await;
    walk.push(("read the customer list in the customer namespace", served));
    walk.push(("the name the customer list reads back under", name));
    let (served, _) = read_in_namespace(&router, kind, &customer_id, true).await;
    walk.push(("read the customer list as a managed list", served));

    // The delete half, which addresses the customer namespace alone.
    walk.push((
        "delete the managed list",
        delete(&router, kind, &managed_id).await,
    ));
    walk.push((
        "the managed list after its delete was refused",
        stored(&engine, kind, &managed_id),
    ));
    walk.push((
        "the managed list's tags after its delete was refused",
        tags_of(&router, &managed_arn).await,
    ));
    walk.push((
        "delete the customer list",
        delete(&router, kind, &customer_id).await,
    ));
    walk.push((
        "the customer list after its delete",
        stored(&engine, kind, &customer_id),
    ));
    walk.push((
        "the customer list's tags after its delete",
        tags_of(&router, &customer_arn).await,
    ));
    walk.push((
        "delete the customer list again",
        delete(&router, kind, &customer_id).await,
    ));
    walk.push((
        "the managed list after the customer delete",
        stored(&engine, kind, &managed_id),
    ));
    walk
}

/// The walk the rule prescribes for ANY list collection of this service: an id
/// resolves only in the namespace the request addresses, a customer delete
/// removes the customer list and takes its tag-index entry with it, and a managed
/// list is refused and left untouched — tags and all.
fn prescribed_walk(case: &Case) -> Walk {
    let not_found = "400 ResourceNotFoundException".to_string();
    let still_there = format!("stored as {:?}", case.list_name);
    let tags = format!("200 {:?}", tag_pairs(&case.tags));
    vec![
        (
            "read the managed list in the managed namespace",
            "200".to_string(),
        ),
        (
            "the name the managed list reads back under",
            case.list_name.clone(),
        ),
        ("read the managed list as a customer list", not_found.clone()),
        (
            "read the customer list in the customer namespace",
            "200".to_string(),
        ),
        (
            "the name the customer list reads back under",
            case.list_name.clone(),
        ),
        ("read the customer list as a managed list", not_found.clone()),
        ("delete the managed list", not_found.clone()),
        (
            "the managed list after its delete was refused",
            still_there.clone(),
        ),
        ("the managed list's tags after its delete was refused", tags),
        ("delete the customer list", "200".to_string()),
        ("the customer list after its delete", "absent".to_string()),
        (
            "the customer list's tags after its delete",
            not_found.clone(),
        ),
        ("delete the customer list again", not_found),
        ("the managed list after the customer delete", still_there),
    ]
}

/// The store rule the two list collections share is ONE rule: walking the
/// applications lists and walking the protocols lists through the same sequence
/// of operations — `GetAppsList` / `GetProtocolsList` in each namespace, then
/// `DeleteAppsList` / `DeleteProtocolsList` — observes the same answers, the same
/// records left in the store and the same tag-index entries, on every row of the
/// table; and those answers are the ones the rule prescribes, so the two agreeing
/// is not the two being wrong alike.
#[tokio::test]
async fn both_list_collections_answer_the_namespace_store_rule_alike() {
    for (index, case) in cases().into_iter().enumerate() {
        let apps = walk(Kind::AppsList, &case, index).await;
        let protocols = walk(Kind::ProtocolsList, &case, index).await;
        let prescribed = prescribed_walk(&case);
        assert_eq!(
            apps, prescribed,
            "case {:?}: the applications lists must answer the namespace store rule, got {apps:?}",
            case.name
        );
        assert_eq!(
            protocols, prescribed,
            "case {:?}: the protocols lists must answer the namespace store rule, got \
             {protocols:?}",
            case.name
        );
        assert_eq!(
            apps, protocols,
            "case {:?}: the two collections must not disagree about their shared store rule, got \
             {apps:?} against {protocols:?}",
            case.name
        );
    }
}
