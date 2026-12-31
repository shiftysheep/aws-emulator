// SPDX-License-Identifier: CC0-1.0

//! What `DeleteThing` leaves behind: the MEMBERSHIPS the deleted thing held.
//!
//! The rule under test: a membership is a relation between two records the account holds,
//! so the record that is gone holds none — a deleted thing leaves every thing group and its
//! billing group, the other members of those groups stay listed, and a thing REGISTERED
//! again under the same name starts in no group at all rather than inheriting the
//! memberships of the record it replaced.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see: `ListThingsInThingGroup`, `ListThingsInBillingGroup`,
//! `ListThingGroupsForThing` and `DescribeThing` after the delete, never an internal
//! function's return value.
//!
//! The rows differ along what the rule generalises over: how the membership was written
//! (the single membership write, the bulk update, and the billing group named at the create
//! itself), how many thing groups the thing belonged to, and a thing that belonged to
//! nothing at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// One emulator: a router with this service mounted on its own engine.
struct Emulator {
    router: MultiServiceRouter,
}

/// One answered request, as the status and the body a client reads.
struct Reply {
    status: u16,
    body: Bytes,
}

impl Reply {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            body: response.into_body(),
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn dispatch(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the membership request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }

    /// One request that has to succeed, answering its parsed body.
    async fn ok(
        &self,
        case: &str,
        what: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Value {
        let reply = self.dispatch(method, path, body).await;
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected {what} to answer 200, got {} with {}",
            reply.status,
            reply.text()
        );
        reply.json()
    }

    /// `CreateThing`, with the billing group it names where it names one.
    async fn create_thing(&self, case: &str, thing_name: &str, billing_group: Option<&str>) {
        let body = match billing_group {
            Some(billing_group_name) => json!({"billingGroupName": billing_group_name}),
            None => json!({}),
        };
        self.ok(
            case,
            "CreateThing",
            "POST",
            &format!("/things/{thing_name}"),
            Some(&body),
        )
        .await;
    }

    /// `CreateThingGroup`.
    async fn create_thing_group(&self, case: &str, group_name: &str) {
        self.ok(
            case,
            "CreateThingGroup",
            "POST",
            &format!("/thing-groups/{group_name}"),
            Some(&json!({})),
        )
        .await;
    }

    /// `CreateBillingGroup`.
    async fn create_billing_group(&self, case: &str, group_name: &str) {
        self.ok(
            case,
            "CreateBillingGroup",
            "POST",
            &format!("/billing-groups/{group_name}"),
            Some(&json!({})),
        )
        .await;
    }

    /// `AddThingToThingGroup` — the single membership write.
    async fn add_to_thing_group(&self, case: &str, group_name: &str, thing_name: &str) {
        self.ok(
            case,
            "AddThingToThingGroup",
            "PUT",
            "/thing-groups/addThingToThingGroup",
            Some(&json!({"thingGroupName": group_name, "thingName": thing_name})),
        )
        .await;
    }

    /// `UpdateThingGroupsForThing` — the bulk membership update.
    async fn join_thing_groups(&self, case: &str, thing_name: &str, groups: &[&str]) {
        self.ok(
            case,
            "UpdateThingGroupsForThing",
            "PUT",
            "/thing-groups/updateThingGroupsForThing",
            Some(&json!({"thingName": thing_name, "thingGroupsToAdd": groups})),
        )
        .await;
    }

    /// `AddThingToBillingGroup`.
    async fn add_to_billing_group(&self, case: &str, group_name: &str, thing_name: &str) {
        self.ok(
            case,
            "AddThingToBillingGroup",
            "PUT",
            "/billing-groups/addThingToBillingGroup",
            Some(&json!({"billingGroupName": group_name, "thingName": thing_name})),
        )
        .await;
    }

    /// `DeleteThing`.
    async fn delete_thing(&self, case: &str, thing_name: &str) {
        self.ok(
            case,
            "DeleteThing",
            "DELETE",
            &format!("/things/{thing_name}"),
            None,
        )
        .await;
    }

    /// `ListThingsInThingGroup`, as the sorted names it reports.
    async fn things_in_thing_group(&self, case: &str, group_name: &str) -> Vec<String> {
        let listed = self
            .ok(
                case,
                "ListThingsInThingGroup",
                "GET",
                &format!("/thing-groups/{group_name}/things"),
                None,
            )
            .await;
        sorted_names(&listed["things"])
    }

    /// `ListThingsInBillingGroup`, as the sorted names it reports.
    async fn things_in_billing_group(&self, case: &str, group_name: &str) -> Vec<String> {
        let listed = self
            .ok(
                case,
                "ListThingsInBillingGroup",
                "GET",
                &format!("/billing-groups/{group_name}/things"),
                None,
            )
            .await;
        sorted_names(&listed["things"])
    }

    /// `ListThingGroupsForThing`, as the sorted group names it reports.
    async fn thing_groups_for_thing(&self, case: &str, thing_name: &str) -> Vec<String> {
        let listed = self
            .ok(
                case,
                "ListThingGroupsForThing",
                "GET",
                &format!("/things/{thing_name}/thing-groups"),
                None,
            )
            .await;
        let mut names: Vec<String> = listed["thingGroups"]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .filter_map(|group| group["groupName"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// `DescribeThing`.
    async fn describe_thing(&self, case: &str, thing_name: &str) -> Value {
        self.ok(
            case,
            "DescribeThing",
            "GET",
            &format!("/things/{thing_name}"),
            None,
        )
        .await
    }
}

/// The names one listing reports, in a stable order so a case compares sets rather than
/// whatever order a store walks in.
fn sorted_names(listed: &Value) -> Vec<String> {
    let mut names: Vec<String> = listed
        .as_array()
        .map(|things| {
            things
                .iter()
                .filter_map(|thing| thing.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// One thing whose memberships the delete has to release.
struct Row {
    case: &'static str,
    /// The thing that is deleted, and the one that is left alone beside it.
    deleted: &'static str,
    kept: &'static str,
    /// The thing groups both things are put in.
    thing_groups: &'static [&'static str],
    /// Whether the memberships are written one at a time or by the bulk update.
    bulk_update: bool,
    /// The billing group both things are put in, where the row uses one, and whether the
    /// deleted thing was put in it by its own CREATE rather than by the membership write.
    billing_group: Option<&'static str>,
    named_at_create: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one thing group and a billing group, joined by the membership writes",
            deleted: "doomed-one",
            kept: "kept-one",
            thing_groups: &["group-one"],
            bulk_update: false,
            billing_group: Some("billing-one"),
            named_at_create: false,
        },
        Row {
            case: "three thing groups, joined by the bulk update",
            deleted: "doomed-many",
            kept: "kept-many",
            thing_groups: &["group-many-a", "group-many-b", "group-many-c"],
            bulk_update: true,
            billing_group: None,
            named_at_create: false,
        },
        Row {
            case: "a billing group named at the create itself",
            deleted: "doomed-billed",
            kept: "kept-billed",
            thing_groups: &["group-billed"],
            bulk_update: false,
            billing_group: Some("billing-named"),
            named_at_create: true,
        },
        Row {
            case: "a thing that belongs to nothing at all",
            deleted: "doomed-lonely",
            kept: "kept-lonely",
            thing_groups: &[],
            bulk_update: false,
            billing_group: None,
            named_at_create: false,
        },
    ]
}

/// A deleted thing leaves every group it was in, the other members stay, and the name
/// registered again joins nothing.
#[tokio::test]
async fn a_deleted_thing_releases_every_membership_it_held() {
    let emulator = Emulator::new();

    for row in rows() {
        let case = row.case;
        for group in row.thing_groups {
            emulator.create_thing_group(case, group).await;
        }
        if let Some(billing_group) = row.billing_group {
            emulator.create_billing_group(case, billing_group).await;
        }
        emulator
            .create_thing(
                case,
                row.deleted,
                row.named_at_create.then_some(row.billing_group).flatten(),
            )
            .await;
        emulator.create_thing(case, row.kept, None).await;

        if row.bulk_update {
            emulator
                .join_thing_groups(case, row.deleted, row.thing_groups)
                .await;
            emulator
                .join_thing_groups(case, row.kept, row.thing_groups)
                .await;
        } else {
            for group in row.thing_groups {
                emulator.add_to_thing_group(case, group, row.deleted).await;
                emulator.add_to_thing_group(case, group, row.kept).await;
            }
        }
        if let Some(billing_group) = row.billing_group {
            if !row.named_at_create {
                emulator
                    .add_to_billing_group(case, billing_group, row.deleted)
                    .await;
            }
            emulator
                .add_to_billing_group(case, billing_group, row.kept)
                .await;
        }

        // Both things are members before the delete, so what the delete changes is visible.
        for group in row.thing_groups {
            let members = emulator.things_in_thing_group(case, group).await;
            assert_eq!(
                members,
                vec![row.deleted.to_string(), row.kept.to_string()],
                "case {case:?}: expected both things in {group} before the delete, got \
                 {members:?}"
            );
        }

        emulator.delete_thing(case, row.deleted).await;

        // Every thing-group listing drops it and keeps the other member.
        for group in row.thing_groups {
            let members = emulator.things_in_thing_group(case, group).await;
            assert_eq!(
                members,
                vec![row.kept.to_string()],
                "case {case:?}: expected only {} in {group} after the delete, got {members:?}",
                row.kept
            );
        }
        // ... and so does the billing group's.
        if let Some(billing_group) = row.billing_group {
            let members = emulator.things_in_billing_group(case, billing_group).await;
            assert_eq!(
                members,
                vec![row.kept.to_string()],
                "case {case:?}: expected only {} in {billing_group} after the delete, got \
                 {members:?}",
                row.kept
            );
        }

        // The name registered again starts in no group and in no billing group.
        emulator.create_thing(case, row.deleted, None).await;
        let groups = emulator.thing_groups_for_thing(case, row.deleted).await;
        assert!(
            groups.is_empty(),
            "case {case:?}: expected the re-created {} to be in no thing group, got {groups:?}",
            row.deleted
        );
        let described = emulator.describe_thing(case, row.deleted).await;
        assert_eq!(
            described["billingGroupName"],
            Value::Null,
            "case {case:?}: expected the re-created {} to be in no billing group, got \
             {described}",
            row.deleted
        );
        for group in row.thing_groups {
            let members = emulator.things_in_thing_group(case, group).await;
            assert_eq!(
                members,
                vec![row.kept.to_string()],
                "case {case:?}: expected the re-created {} to join no membership of {group}, \
                 got {members:?}",
                row.deleted
            );
        }

        // The untouched thing kept everything it had.
        let kept_groups = emulator.thing_groups_for_thing(case, row.kept).await;
        let mut expected: Vec<String> = row.thing_groups.iter().map(|g| (*g).to_string()).collect();
        expected.sort();
        assert_eq!(
            kept_groups, expected,
            "case {case:?}: expected {} still in {expected:?}, got {kept_groups:?}",
            row.kept
        );
        if let Some(billing_group) = row.billing_group {
            let described = emulator.describe_thing(case, row.kept).await;
            assert_eq!(
                described["billingGroupName"],
                json!(billing_group),
                "case {case:?}: expected {} still billed to {billing_group}, got {described}",
                row.kept
            );
        }
    }
}
