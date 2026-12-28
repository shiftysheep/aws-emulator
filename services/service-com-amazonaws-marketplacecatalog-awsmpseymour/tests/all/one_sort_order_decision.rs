// SPDX-License-Identifier: CC0-1.0

//! Every list of this service reads the direction of its page from ONE decision, whichever
//! operation serves the page and whichever sort member carried the order.
//!
//! THE RULE: `Sort$SortOrder` is documented as "The sorting order. Can be `ASCENDING` or
//! `DESCENDING`. The default value is `DESCENDING`"
//! (`smithy_query(query="shape", shape="Sort")`), so exactly the descending member reads a
//! page from the greatest sort key down, every other value reads it from the least key up,
//! and a request naming no order reads its page the way the documented default reads it.
//! That is one decision about one request member, so every ordering site this service has
//! — `ListChangeSets`' `Sort`, `ListEntities`' generic `Sort` and `ListEntities`'
//! per-type `EntityTypeSort` — defaults and turns a `SortOrder` into a direction the same
//! way.
//!
//! The rows below differ along what the rule generalises over: the operation that serves
//! the page, the member the order arrives in, and the attribute the page is ordered on.
//! Each row is driven through every value the `SortOrder` enum accepts plus the absent
//! member.
//!
//! THE FIXTURE gives each record its own value of every attribute under test, so a page
//! read in the wrong direction cannot pass: the sorted order and its reverse differ in
//! every row.
//!
//! Nothing here waits a fixed span: the one wait polls the SERVICE until the change sets
//! it created have run, under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The values the `SortOrder` enum accepts, from the model
/// (`smithy_query(query="shape", shape="SortOrder")` reports
/// `["ASCENDING", "DESCENDING"]`). Spelled out here so the test judges the service against
/// the model rather than against the service's own constant.
const SORT_ORDER_VALUES: &[&str] = &["ASCENDING", "DESCENDING"];

/// The value among [`SORT_ORDER_VALUES`] that reads a page from the greatest sort key down,
/// which `Sort$SortOrder` also documents as the order a request naming none is served in.
const DESCENDING: &str = "DESCENDING";

/// How a case names the request that carries no `SortOrder` at all.
const ABSENT: &str = "<absent>";

/// The entity type the entity rows list, and whose own sort the `EntityTypeSort` row
/// carries.
const ENTITY_TYPE: &str = "AmiProduct";

/// The `EntityTypeSort` union member carrying that type's sort, as the model names it
/// (`EntityTypeSort$AmiProductSort`).
const TYPE_SORT_MEMBER: &str = "AmiProductSort";

/// The `EntitySummary` member carrying that type's own projection, which is where its own
/// sort attributes are reported.
const TYPE_SUMMARY: &str = "AmiProductSummary";

/// The product titles the fixture creates — distinct, and deliberately not in creation
/// order, so a page that merely reports insertion order fails.
const TITLES: &[&str] = &["charlie", "alpha", "delta"];

/// How long a poll may keep looking before the test gives up. Generous on purpose: it
/// bounds a broken emulator, never the host's speed.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks. Only ever slept INSIDE a poll loop, so no
/// case's outcome depends on this span.
const POLL_PAUSE: Duration = Duration::from_millis(25);

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The string at `pointer`, or the empty string when the member is absent.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Wait until change set `change_set_id` has reached `SUCCEEDED`, polling the service for
/// the status rather than sleeping out the spans it publishes.
async fn wait_for_success(router: &MultiServiceRouter, change_set_id: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let described = call(
            router,
            "GET",
            &format!("/DescribeChangeSet?catalog={CATALOG}&changeSetId={change_set_id}"),
            None,
        )
        .await;
        let status = described.text("/Status");
        if status == "SUCCEEDED" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "change set {change_set_id} must reach SUCCEEDED, still {status:?} with {:?}",
            described.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// One entity per title, each through its own applied change set — so the catalog holds
/// several change sets to order as well as several entities.
async fn fixture(router: &MultiServiceRouter) {
    let mut change_sets: Vec<String> = Vec::new();
    for title in TITLES {
        let started = call(
            router,
            "POST",
            "/StartChangeSet",
            Some(json!({
                "Catalog": CATALOG,
                "ChangeSetName": format!("sort-order-fixture-{title}"),
                "ChangeSet": [{
                    "ChangeType": "CreateProduct",
                    "Entity": {"Type": format!("{ENTITY_TYPE}@1.0")},
                    "DetailsDocument": {"ProductTitle": title},
                }],
            })),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "case {title:?}: StartChangeSet must answer 200, got {} with {:?}",
            started.status, started.body
        );
        change_sets.push(started.text("/ChangeSetId"));
    }
    for change_set_id in &change_sets {
        wait_for_success(router, change_set_id).await;
    }
}

/// An ordering site: the operation that serves the page and the member its order arrives
/// in.
#[derive(Clone, Copy, Debug)]
enum Site {
    /// `ListChangeSets`, ordering change sets by its `Sort`.
    ChangeSets,
    /// `ListEntities`, ordering entities by its generic `Sort`.
    Entities,
    /// `ListEntities`, ordering entities by the listed type's own `EntityTypeSort`.
    EntityTypeSort,
}

/// One row of the table: a site and an attribute that site orders a page by.
struct Case {
    site: Site,
    /// An attribute the site's sort member publishes: `Sort$SortBy` publishes `StartTime`
    /// and `EndTime` for `ListChangeSets` and `LastModifiedDate` and `EntityId` for
    /// `ListEntities`, and `AmiProductSortBy` publishes `ProductTitle` and `EntityId`
    /// (`smithy_query(query="shape", shape="Sort,AmiProductSortBy")`).
    attribute: &'static str,
}

impl Case {
    fn label(&self, order: &str) -> String {
        format!("{:?} by {} {order}", self.site, self.attribute)
    }

    /// The request this row sends for `order`, which carries no `SortOrder` at all when
    /// `order` is `None`.
    fn request(&self, order: Option<&str>) -> (&'static str, Value) {
        let mut sort = json!({"SortBy": self.attribute});
        if let Some(order) = order {
            sort["SortOrder"] = json!(order);
        }
        match self.site {
            Site::ChangeSets => (
                "/ListChangeSets",
                json!({"Catalog": CATALOG, "Sort": sort}),
            ),
            Site::Entities => (
                "/ListEntities",
                json!({"Catalog": CATALOG, "EntityType": ENTITY_TYPE, "Sort": sort}),
            ),
            Site::EntityTypeSort => (
                "/ListEntities",
                json!({
                    "Catalog": CATALOG,
                    "EntityType": ENTITY_TYPE,
                    "EntityTypeSort": {TYPE_SORT_MEMBER: sort},
                }),
            ),
        }
    }

    /// The sort keys the served page reads in: this row's attribute paired with the id of
    /// the record carrying it, which is the tie-break behind every ordering.
    fn keys(&self, answer: &Answer, case: &str) -> Vec<(String, String)> {
        let (pointer, id_member) = match self.site {
            Site::ChangeSets => ("/ChangeSetSummaryList", "ChangeSetId"),
            Site::Entities | Site::EntityTypeSort => ("/EntitySummaryList", "EntityId"),
        };
        answer
            .list(pointer)
            .iter()
            .map(|item| {
                let value = item
                    .get(self.attribute)
                    .and_then(Value::as_str)
                    .or_else(|| {
                        item.pointer(&format!("/{TYPE_SUMMARY}/{}", self.attribute))
                            .and_then(Value::as_str)
                    })
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    !value.is_empty(),
                    "case {case:?}: every record must report {}, got {item:?}",
                    self.attribute
                );
                let id = item[id_member]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                (value, id)
            })
            .collect()
    }
}

/// Every ordering site, over the attributes each one orders by.
fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for attribute in ["StartTime", "EndTime"] {
        cases.push(Case {
            site: Site::ChangeSets,
            attribute,
        });
    }
    for attribute in ["LastModifiedDate", "EntityId"] {
        cases.push(Case {
            site: Site::Entities,
            attribute,
        });
    }
    for attribute in ["ProductTitle", "EntityId"] {
        cases.push(Case {
            site: Site::EntityTypeSort,
            attribute,
        });
    }
    cases
}

/// RULE: exactly the descending member of `SortOrder` reads a page from the greatest sort
/// key down, every other value reads it from the least key up, and an absent member reads
/// it as the documented default — one decision, served the same way by every list of this
/// service and by each of the sort members one call carries.
#[tokio::test]
async fn one_sort_order_decision_serves_every_ordering_site() {
    let router = emulator();
    fixture(&router).await;

    for case in cases() {
        // (the spelling, the page it served)
        let mut pages: Vec<(String, Vec<(String, String)>)> = Vec::new();

        for order in SORT_ORDER_VALUES
            .iter()
            .map(|value| Some(*value))
            .chain([None])
        {
            let spelling = order.unwrap_or(ABSENT);
            let label = case.label(spelling);
            let (uri, request) = case.request(order);
            let answer = call(&router, "POST", uri, Some(request)).await;
            assert_eq!(
                answer.status, 200,
                "case {label:?}: the list must answer a page, got {} with {:?}",
                answer.status, answer.body
            );
            let served = case.keys(&answer, &label);
            assert_eq!(
                served.len(),
                TITLES.len(),
                "case {label:?}: every record the fixture made must be reported, \
                 got {served:?}"
            );

            // The direction the rule asks for: up, unless the request named the descending
            // member or named no order at all.
            let mut expected = served.clone();
            expected.sort();
            if order.unwrap_or(DESCENDING) == DESCENDING {
                expected.reverse();
            }
            assert_eq!(
                served, expected,
                "case {label:?}: the page must read ({}, id) in the {spelling} direction, \
                 got {served:?} against {expected:?}",
                case.attribute
            );
            pages.push((label, served));
        }

        // ONE DECISION: the page a request naming no order is served is exactly the page
        // the descending member is served, and the two directions are genuinely different
        // pages — so no row can pass by serving one order for both.
        let page_for = |spelling: &str| -> Vec<(String, String)> {
            pages
                .iter()
                .find(|(label, _)| label.ends_with(spelling))
                .map(|(_, served)| served.clone())
                .unwrap_or_else(|| panic!("the table drives the {spelling} spelling"))
        };
        let descending = page_for(DESCENDING);
        let defaulted = page_for(ABSENT);
        assert_eq!(
            defaulted,
            descending,
            "case {:?}: a request naming no SortOrder must serve the page {DESCENDING} \
             serves, {descending:?}, got {defaulted:?}",
            case.label(ABSENT)
        );
        for other in SORT_ORDER_VALUES.iter().filter(|value| **value != DESCENDING) {
            let ascending = page_for(other);
            let mut reversed = ascending.clone();
            reversed.reverse();
            assert_eq!(
                reversed,
                descending,
                "case {:?}: the {other} page must be the {DESCENDING} page read backwards, \
                 got {ascending:?} against {descending:?}",
                case.label(other)
            );
        }
    }
}
