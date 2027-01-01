// SPDX-License-Identifier: CC0-1.0

//! A thing belongs to at most ONE thing group per HIERARCHY, end to end over the wire.
//!
//! The rule under test: thing groups form hierarchies through each group's own
//! `parentGroupName` (`CreateThingGroup$parentGroupName`, reported back as
//! `ThingGroupMetadata$rootToParentThingGroups`), and a thing may be a member of only one
//! group within one hierarchy. A membership write naming a group whose hierarchy already
//! holds the thing — a sibling under the same parent, an ancestor, a descendant — is refused
//! with the modelled `InvalidRequestException` (HTTP 400), stating that the two groups are in
//! the same hierarchy, and the membership is not created. Two groups of DIFFERENT hierarchies
//! are no such conflict, and the group the thing is already in is no conflict with itself:
//! adding a thing to it again records nothing new.
//!
//! The table spans what the rule generalises over rather than one recorded request: WHICH
//! relation the two groups stand in (siblings under one parent, parent and child, grandparent
//! and grandchild, cousins three levels down, two roots of different hierarchies, the same
//! group twice), and it is asserted on both writers of the membership —
//! `AddThingToThingGroup` and `UpdateThingGroupsForThing`.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the harness signs for.
const REGION: &str = "us-east-1";

/// The modelled error a refused membership write carries (`@httpError 400`).
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The sentence AWS IoT refuses the further membership with, written out here rather than
/// taken from the code under test: the fixed text around the two groups the refusal names.
fn same_hierarchy_sentence(thing_group_name: &str, held_group_name: &str) -> String {
    format!("Group {thing_group_name} and {held_group_name} are in the same hierarchy")
}

/// A SigV4 `Authorization` header naming the `iot` signing name and the region.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// `CreateThing`: `POST /things/{thingName}`.
    async fn create_thing(&self, case: &str, thing_name: &str) {
        let created = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: registering {thing_name} must succeed, got {created:?}"
        );
    }

    /// `CreateThingGroup`: `POST /thing-groups/{thingGroupName}`, under `parent` when the
    /// case names one.
    async fn create_group(&self, case: &str, group: &str, parent: Option<&str>) {
        let mut body = json!({});
        if let Some(parent) = parent {
            body["parentGroupName"] = json!(parent);
        }
        let created = self
            .call("POST", &format!("/thing-groups/{group}"), Some(&body))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: creating group {group} under {parent:?} must succeed, got \
             {created:?}"
        );
    }

    /// `AddThingToThingGroup`: `PUT /thing-groups/addThingToThingGroup`.
    async fn add_to_group(&self, group: &str, thing_name: &str) -> Reply {
        self.call(
            "PUT",
            "/thing-groups/addThingToThingGroup",
            Some(&json!({ "thingGroupName": group, "thingName": thing_name })),
        )
        .await
    }

    /// `UpdateThingGroupsForThing`: `PUT /thing-groups/updateThingGroupsForThing`, the bulk
    /// writer of the same relation.
    async fn update_groups(&self, thing_name: &str, add: &[&str], remove: &[&str]) -> Reply {
        self.call(
            "PUT",
            "/thing-groups/updateThingGroupsForThing",
            Some(&json!({
                "thingName": thing_name,
                "thingGroupsToAdd": add,
                "thingGroupsToRemove": remove,
            })),
        )
        .await
    }

    /// `ListThingGroupsForThing`: the groups one thing belongs to, in the listing's order.
    async fn groups_of(&self, thing_name: &str) -> Vec<String> {
        let listed = self
            .call("GET", &format!("/things/{thing_name}/thing-groups"), None)
            .await;
        assert_eq!(
            listed.status, 200,
            "listing the groups of {thing_name} must succeed, got {listed:?}"
        );
        let mut names: Vec<String> = listed.body["thingGroups"]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row["groupName"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

/// The hierarchy every case is built in: `root` with the children `left` and `right`, `left`
/// carrying `leaf` and `leaf` carrying `twig`, beside a SECOND root `other-root` with its own
/// child `other-child`.
///
/// One shape serves every row, so what a row changes is only which two groups it names.
async fn given_hierarchy(emulator: &Emulator, case: &str) {
    for (group, parent) in [
        ("root", None),
        ("left", Some("root")),
        ("right", Some("root")),
        ("leaf", Some("left")),
        ("twig", Some("leaf")),
        ("other-root", None),
        ("other-child", Some("other-root")),
    ] {
        emulator.create_group(case, group, parent).await;
    }
}

/// One row: the group the thing joins first, the group a further membership names, and
/// whether that further membership is accepted.
struct Case {
    label: &'static str,
    held: &'static str,
    further: &'static str,
    accepted: bool,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "two siblings under one parent",
            held: "left",
            further: "right",
            accepted: false,
        },
        Case {
            label: "a group and its own parent",
            held: "left",
            further: "root",
            accepted: false,
        },
        Case {
            label: "a group and its own child",
            held: "left",
            further: "leaf",
            accepted: false,
        },
        Case {
            label: "a group and its grandchild",
            held: "root",
            further: "leaf",
            accepted: false,
        },
        Case {
            label: "two groups three levels apart",
            held: "twig",
            further: "right",
            accepted: false,
        },
        Case {
            label: "the roots of two different hierarchies",
            held: "root",
            further: "other-root",
            accepted: true,
        },
        Case {
            label: "a leaf of one hierarchy and a child of another",
            held: "twig",
            further: "other-child",
            accepted: true,
        },
        Case {
            label: "the group the thing is already in",
            held: "left",
            further: "left",
            accepted: true,
        },
    ]
}

/// RULE: `AddThingToThingGroup` refuses a membership in a group whose hierarchy already holds
/// the thing, and creates nothing.
#[tokio::test]
async fn a_thing_joins_at_most_one_group_of_each_hierarchy() {
    for case in cases() {
        let emulator = Emulator::new();
        let label = case.label;
        given_hierarchy(&emulator, label).await;
        emulator.create_thing(label, "laser").await;

        let first = emulator.add_to_group(case.held, "laser").await;
        assert_eq!(
            first.status, 200,
            "case {label:?}: the first membership must be created, got {first:?}"
        );

        let further = emulator.add_to_group(case.further, "laser").await;
        let groups = emulator.groups_of("laser").await;
        if case.accepted {
            assert_eq!(
                further.status, 200,
                "case {label:?}: this membership must be created, got {further:?}"
            );
            let mut expected = vec![case.held.to_string()];
            if case.further != case.held {
                expected.push(case.further.to_string());
            }
            expected.sort();
            assert_eq!(
                groups, expected,
                "case {label:?}: expected the memberships {expected:?}, got {groups:?}"
            );
            continue;
        }

        assert_eq!(
            further.status, 400,
            "case {label:?}: this membership must be refused 400, got {further:?}"
        );
        assert_eq!(
            further.text("__type").as_deref(),
            Some(INVALID_REQUEST),
            "case {label:?}: expected {INVALID_REQUEST}, got {further:?}"
        );
        assert_eq!(
            further.text("message"),
            Some(same_hierarchy_sentence(case.further, case.held)),
            "case {label:?}: expected the same-hierarchy sentence, got {further:?}"
        );
        assert_eq!(
            groups,
            vec![case.held.to_string()],
            "case {label:?}: a refused membership must create nothing, got {groups:?}"
        );
    }
}

/// RULE: the bulk writer of the same relation follows it too — an update that would LEAVE the
/// thing in two groups of one hierarchy is refused and writes nothing, while one that MOVES
/// it from one group of a hierarchy to another is within the rule.
#[tokio::test]
async fn the_bulk_update_is_held_to_the_same_rule() {
    let emulator = Emulator::new();
    let case = "a bulk update over one hierarchy";
    given_hierarchy(&emulator, case).await;
    emulator.create_thing(case, "laser").await;

    let joined = emulator.update_groups("laser", &["left"], &[]).await;
    assert_eq!(
        joined.status, 200,
        "case {case:?}: the first update must be applied, got {joined:?}"
    );

    // Two groups of one hierarchy in ONE update: refused, and nothing of the update is
    // applied.
    let refused = emulator.update_groups("laser", &["right"], &[]).await;
    assert_eq!(
        (refused.status, refused.text("__type")),
        (400, Some(INVALID_REQUEST.to_string())),
        "case {case:?}: adding a sibling must be refused 400, got {refused:?}"
    );
    assert_eq!(
        emulator.groups_of("laser").await,
        vec!["left".to_string()],
        "case {case:?}: a refused update must leave the membership it found"
    );

    let both_at_once = emulator
        .update_groups("laser", &["other-root", "leaf"], &[])
        .await;
    assert_eq!(
        (both_at_once.status, both_at_once.text("__type")),
        (400, Some(INVALID_REQUEST.to_string())),
        "case {case:?}: an update naming a descendant of a held group must be refused 400, \
         got {both_at_once:?}"
    );
    assert_eq!(
        emulator.groups_of("laser").await,
        vec!["left".to_string()],
        "case {case:?}: none of a refused update may be applied"
    );

    // MOVING the thing within one hierarchy is within the rule: the membership it leaves is
    // the one the hierarchy would otherwise hold twice.
    let moved = emulator.update_groups("laser", &["right"], &["left"]).await;
    assert_eq!(
        moved.status, 200,
        "case {case:?}: moving between two groups of one hierarchy must be applied, got \
         {moved:?}"
    );
    assert_eq!(
        emulator.groups_of("laser").await,
        vec!["right".to_string()],
        "case {case:?}: the move must leave exactly the group it joined"
    );

    // A group of ANOTHER hierarchy joins beside it.
    let other = emulator.update_groups("laser", &["other-child"], &[]).await;
    assert_eq!(
        other.status, 200,
        "case {case:?}: a group of another hierarchy must join, got {other:?}"
    );
    assert_eq!(
        emulator.groups_of("laser").await,
        vec!["other-child".to_string(), "right".to_string()],
        "case {case:?}: the thing must hold one group of each hierarchy"
    );
}
