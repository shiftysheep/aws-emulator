// SPDX-License-Identifier: CC0-1.0

//! Every framework the model names narrows a page of assessments; only a value naming
//! none of them is refused.
//!
//! The rule under test: a request member that NARROWS a page by an attribute whose
//! values the model publishes is judged against every value the model names for that
//! attribute — one it names narrows the page, to an EMPTY one while the catalog holds
//! nothing carrying it, and only a value naming none of them names nothing the attribute
//! can hold and is refused with the modelled `ValidationException` (422). The sibling
//! narrowing member `ListEntities$EntityType` is judged the same way in
//! `documented_entity_types.rs`.
//!
//! `ListAssessmentsRequest$FrameworkId` is such a member ("the unique identifier of a
//! framework. When specified, only assessments performed against this framework are
//! returned"), and the frameworks are the ones the model's `FrameworkSummary` and
//! `FrameworkFilters` unions name between them — four, of which this catalog itself
//! assesses against two. Starting an assessment is the OTHER direction of the same
//! member ("the framework that defines the controls to run"), so a framework this
//! catalog defines no controls of is refused there while it is selected by here.
//!
//! Every assertion goes over HTTP: routing, deserialization, the handler, the persisted
//! state and serialization — the same path a client takes. Nothing seeds the store, and
//! nothing waits a fixed span: each wait polls the service until the condition it waits
//! for holds, under a generous deadline.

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

/// Every framework the model names an assessment can have been performed against, with
/// the entity type whose delivery options this catalog evaluates under it — `None` for a
/// framework this catalog assesses nothing against.
///
/// Spelled out here rather than imported from the crate, so a set the service invents
/// fails this test instead of following it. The ids are the ones the model's own union
/// members give (`smithy_query(query="shape", shape="FrameworkSummary,FrameworkFilters")`:
/// `AMISecuritySummary` / `AMISecurityFilters` -> `AMISecurity`,
/// `ContainerSecuritySummary` / `ContainerSecurityFilters` -> `ContainerSecurity`,
/// `ListingQualitySummary` -> `ListingQuality`, `ListingRecommendationsSummary` ->
/// `ListingRecommendations`), each member's own doc naming its framework ("the details of
/// the resource assessed under the Listing Quality framework").
const MODELLED_FRAMEWORKS: &[(&str, Option<&str>)] = &[
    ("AMISecurity", Some("AmiProduct")),
    ("ContainerSecurity", Some("ContainerProduct")),
    ("ListingQuality", None),
    ("ListingRecommendations", None),
];

/// Versions no assessment of this catalog reports, so a `FrameworkId` naming a framework
/// at one of them selects nothing: `ListAssessmentsRequest$FrameworkId`'s `@pattern`
/// (`^[\w\-@]+$`) admits the version separator but no dot, and
/// `DescribeAssessmentResponse$FrameworkId`'s doc gives the version an assessment carries
/// in a dotted form ("for example, AMISecurity@1.0").
const UNEVALUATED_VERSIONS: &[&str] = &["1", "9", "20260101"];

/// How long a poll waits for a condition the clock owes before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks. Only ever slept INSIDE a poll loop.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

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
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The fault this answer carries: `ValidationException$Message`.
    fn message(&self) -> String {
        self.body["Message"].as_str().unwrap_or_default().to_string()
    }

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The array at `pointer`, or an empty one when the member is absent.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

async fn call(router: &MultiServiceRouter, uri: &str, body: Value) -> Answer {
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "POST {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// The details of a change that submits one delivery option of a product of
/// `entity_type`, carrying everything that framework's controls read.
fn submitted_version(entity_type: &str) -> Value {
    let option = match entity_type {
        "ContainerProduct" => json!({
            "Details": {
                "EcrDeliveryOptionDetails": {
                    "ContainerImages": [
                        "123456789012.dkr.ecr.eu-west-1.amazonaws.com/product@sha256:0123456789abcdef"
                    ],
                    "UsageInstructions": "helm install product ./chart",
                }
            }
        }),
        _ => json!({
            "Details": {
                "AmiDeliveryOptionDetails": {
                    "AmiSource": {
                        "AmiId": "ami-0abcdef1234567890",
                        "AccessRoleArn": "arn:aws:iam::123456789012:role/MarketplaceScan",
                        "UserName": "ec2-user",
                    },
                    "SecurityGroups": [{
                        "IpProtocol": "tcp",
                        "IpRanges": ["10.0.0.0/16"],
                        "FromPort": 22,
                        "ToPort": 22,
                    }],
                    "UsageInstructions": "Connect over SSH and run /opt/product/start.",
                }
            }
        }),
    };
    json!({
        "Version": {"VersionTitle": "1.0", "ReleaseNotes": "first release"},
        "DeliveryOptions": [option],
    })
}

/// Start a change set that creates one product of `entity_type` by submitting one
/// delivery option; applying it is what records an assessment of that option.
async fn start_change_set(router: &MultiServiceRouter, entity_type: &str) -> String {
    let started = call(
        router,
        "/StartChangeSet",
        json!({
            "Catalog": CATALOG,
            "ChangeSet": [{
                "ChangeType": "AddDeliveryOptions",
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": submitted_version(entity_type),
            }],
        }),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {entity_type:?}: the fixture's change set must be accepted, got {} with {:?}",
        started.status, started.body
    );
    started.text("/ChangeSetId")
}

/// Wait until the change set `change_set_id` has SUCCEEDED and answer the entity it
/// created.
///
/// The wait is for the CONDITION the service reports, bounded by a deadline generous
/// enough for a loaded host.
async fn entity_of_succeeded_change_set(
    router: &MultiServiceRouter,
    case: &str,
    change_set_id: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = call(
            router,
            "/ListChangeSets",
            json!({"Catalog": CATALOG, "MaxResults": 20}),
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: listing the fixture's change sets must answer 200, got {} \
             with {:?}",
            listed.status, listed.body
        );
        let summary = listed
            .list("/ChangeSetSummaryList")
            .into_iter()
            .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the fixture's change set {change_set_id} must be listed, \
                     got {:?}",
                    listed.body
                )
            });
        let status = summary["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCEEDED" {
            let entity_id = summary["EntityIdList"]
                .as_array()
                .and_then(|ids| ids.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !entity_id.is_empty(),
                "case {case:?}: the succeeded change set must name the entity it created, \
                 got {summary:?}"
            );
            return entity_id;
        }
        assert!(
            status != "FAILED" && Instant::now() < deadline,
            "case {case:?}: the fixture's change set must succeed, got {status:?} with \
             {summary:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// One succeeded change set per framework this catalog assesses against, so the catalog
/// holds exactly one assessment of each: the entity each one created, by framework.
///
/// The change sets are started together and then waited for, so the fixture costs one
/// run rather than one per framework.
async fn seed_one_assessment_per_assessed_framework(
    router: &MultiServiceRouter,
) -> Vec<(&'static str, String)> {
    let mut started: Vec<(&'static str, &'static str, String)> = Vec::new();
    for (framework, entity_type) in MODELLED_FRAMEWORKS {
        let Some(entity_type) = entity_type else {
            continue;
        };
        started.push((
            framework,
            entity_type,
            start_change_set(router, entity_type).await,
        ));
    }
    let mut entities = Vec::new();
    for (framework, entity_type, change_set_id) in started {
        let case = format!("{framework} over a {entity_type}");
        entities.push((
            framework,
            entity_of_succeeded_change_set(router, &case, &change_set_id).await,
        ));
    }
    entities
}

/// The `FrameworkId` of every summary a `ListAssessments` answer carries.
fn reported_framework_ids(answer: &Answer) -> Vec<String> {
    answer
        .list("/AssessmentSummaryList")
        .iter()
        .map(|summary| {
            summary["FrameworkId"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// A `FrameworkId` naming ANY framework the model names narrows the page to the
/// assessments of that framework — an empty page for a framework this catalog assesses
/// nothing against, exactly as for one it assesses at another version.
///
/// The rows differ along what the rule generalises over: which modelled framework is
/// named, whether this catalog assesses against it at all, whether it is named
/// unversioned or at a version, and whether a target filter accompanies it.
#[tokio::test]
async fn a_framework_id_naming_any_modelled_framework_selects_that_framework() {
    let router = emulator();
    let seeded = seed_one_assessment_per_assessed_framework(&router).await;

    // The whole catalog, so "narrowed" is a claim about something: one assessment per
    // framework this catalog assesses against.
    let every = call(
        &router,
        "/ListAssessments",
        json!({"Catalog": CATALOG, "MaxResults": 100}),
    )
    .await;
    assert_eq!(
        every.status, 200,
        "listing the whole catalog must answer 200, got {} with {:?}",
        every.status, every.body
    );
    assert_eq!(
        reported_framework_ids(&every).len(),
        seeded.len(),
        "the seed must hold one assessment per assessed framework, got {:?}",
        every.body
    );

    for (framework, entity_type) in MODELLED_FRAMEWORKS {
        let held = usize::from(entity_type.is_some());
        let seeded_entity = seeded
            .iter()
            .find(|(seeded_framework, _)| seeded_framework == framework)
            .map(|(_, entity_id)| entity_id.clone());

        // (case, the FrameworkId to send, how many assessments it selects)
        let mut rows: Vec<(String, String, usize)> = vec![(
            // Unversioned: the form `ListAssessmentsRequest$FrameworkId` documents.
            format!("the modelled framework {framework}, unversioned"),
            framework.to_string(),
            held,
        )];
        for version in UNEVALUATED_VERSIONS {
            rows.push((
                format!("the modelled framework {framework} at version {version}"),
                format!("{framework}@{version}"),
                0,
            ));
        }

        for (case, framework_id, expected) in rows {
            // On its own, and beside a target filter that would otherwise have been
            // honoured — the entity of the framework's own seeded assessment, so the
            // page is empty for what the framework decides and nothing else.
            let mut requests =
                vec![json!({"Catalog": CATALOG, "MaxResults": 100, "FrameworkId": framework_id})];
            if let Some(entity_id) = seeded_entity.clone() {
                requests.push(json!({
                    "Catalog": CATALOG,
                    "MaxResults": 100,
                    "FrameworkId": framework_id,
                    "AssessmentTargetFilter": {"EntityIds": [entity_id]},
                }));
            }
            for request in requests {
                let answer = call(&router, "/ListAssessments", request.clone()).await;
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (200, ""),
                    "case {case:?}: a framework the model names must be served for \
                     {request}, got {} {:?} with {:?}",
                    answer.status,
                    answer.error_code(),
                    answer.body
                );
                assert!(
                    answer.body.pointer("/AssessmentSummaryList").is_some(),
                    "case {case:?}: the list must be present, empty or not, for {request}, \
                     got {:?}",
                    answer.body
                );
                let reported = reported_framework_ids(&answer);
                assert_eq!(
                    reported.len(),
                    expected,
                    "case {case:?}: expected {expected} assessment(s) for {request}, got \
                     {reported:?}"
                );
                assert!(
                    reported
                        .iter()
                        .all(|id| id.starts_with(&format!("{framework}@"))),
                    "case {case:?}: every assessment reported must be of that framework, \
                     got {reported:?}"
                );
            }
        }
    }

    // Narrowing is a read: the assessments the seed produced are all still there.
    let after = call(
        &router,
        "/ListAssessments",
        json!({"Catalog": CATALOG, "MaxResults": 100}),
    )
    .await;
    assert_eq!(
        reported_framework_ids(&after),
        reported_framework_ids(&every),
        "selecting by a framework must leave the catalog as it was, got {:?}",
        after.body
    );
}

/// A `FrameworkId` naming no framework the model names is refused with the modelled
/// `ValidationException` and its 422, quoting the value and every framework the model
/// names — never a 200 with the empty page it would have matched.
///
/// The rows differ along how the value misses the modelled set: the union member name
/// rather than the framework id, a typo, another casing, another separator, a value of
/// another member of the same framework's summary, an entity type, and the version forms
/// around a framework the model does not name.
#[tokio::test]
async fn a_framework_id_naming_no_modelled_framework_is_refused() {
    let router = emulator();
    // The store HOLDS assessments, so an empty page is something this catalog could
    // otherwise have answered.
    let seeded = seed_one_assessment_per_assessed_framework(&router).await;

    // Every value below satisfies `FrameworkId`'s own `@pattern` (`^[\w\-@]+$`) and
    // `@length(1..255)`, so each one reaches the handler and is judged by the set rather
    // than by the boundary.
    let rows: Vec<(&str, String)> = vec![
        (
            "the union member name rather than the framework id",
            "ListingQualitySummary".to_string(),
        ),
        (
            "the other union member name",
            "ListingRecommendationsSummary".to_string(),
        ),
        ("a typo of a modelled framework", "ListingQualty".to_string()),
        (
            "a modelled framework lower-cased",
            "listingquality".to_string(),
        ),
        (
            "a modelled framework upper-cased",
            "LISTINGRECOMMENDATIONS".to_string(),
        ),
        (
            "a modelled framework with a separator in it",
            "Listing-Quality".to_string(),
        ),
        (
            "a quality tier rather than a framework",
            "EXCELLENT".to_string(),
        ),
        (
            "an entity type rather than a framework",
            "SaaSProduct".to_string(),
        ),
        ("a typo at a version", "ListingQualty@1".to_string()),
        (
            "a modelled framework with no version after the separator",
            "ListingQuality@".to_string(),
        ),
        (
            "a modelled framework at an empty version run",
            "ListingRecommendations@@1".to_string(),
        ),
    ];

    for (case, framework_id) in rows {
        let answer = call(
            &router,
            "/ListAssessments",
            json!({"Catalog": CATALOG, "MaxResults": 100, "FrameworkId": framework_id}),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (422, "ValidationException"),
            "case {case:?} ({framework_id:?}): expected 422 ValidationException, got {} \
             {:?} with {:?}",
            answer.status,
            answer.error_code(),
            answer.body
        );
        let message = answer.message();
        assert!(
            message.contains(&framework_id),
            "case {case:?}: the fault must name the rejected value {framework_id:?}, got \
             {message:?}"
        );
        for (modelled, _) in MODELLED_FRAMEWORKS {
            assert!(
                message.contains(modelled),
                "case {case:?}: the fault must name the modelled framework {modelled}, got \
                 {message:?}"
            );
        }
        let served = reported_framework_ids(&answer);
        assert!(
            served.is_empty(),
            "case {case:?}: a refused call serves no page, got {served:?} in {:?}",
            answer.body
        );
    }

    // The refusals changed nothing: the seeded assessments are still there.
    let every = call(
        &router,
        "/ListAssessments",
        json!({"Catalog": CATALOG, "MaxResults": 100}),
    )
    .await;
    assert_eq!(
        reported_framework_ids(&every).len(),
        seeded.len(),
        "the refusals must leave the catalog as it was, got {:?}",
        every.body
    );
}

/// The other direction of the same member: `StartAssessment`'s `FrameworkId` is "the
/// framework that defines the controls to run", so a framework this catalog assesses
/// nothing against defines no controls to run and is refused — quoting the frameworks a
/// start can run and not the ones only a selection reads — and starts nothing.
///
/// The rows differ along which framework the model names but this catalog assesses
/// nothing against, and whether it is named unversioned or at a version.
#[tokio::test]
async fn a_start_against_a_framework_this_catalog_does_not_assess_is_refused() {
    let router = emulator();
    let seeded = seed_one_assessment_per_assessed_framework(&router).await;
    let entity_id = seeded
        .first()
        .map(|(_, entity_id)| entity_id.clone())
        .expect("the fixture seeds at least one entity");

    for (framework, entity_type) in MODELLED_FRAMEWORKS {
        if entity_type.is_some() {
            continue;
        }
        for framework_id in [framework.to_string(), format!("{framework}@1")] {
            let case = format!("a start against {framework_id:?}");
            let refused = call(
                &router,
                "/StartAssessment",
                json!({
                    "Catalog": CATALOG,
                    "EntityId": entity_id.clone(),
                    "FrameworkId": framework_id,
                }),
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code()),
                (422, "ValidationException"),
                "case {case:?}: a framework with no controls to run must be refused, got \
                 {} {:?} with {:?}",
                refused.status,
                refused.error_code(),
                refused.body
            );
            let message = refused.message();
            assert!(
                message.contains(&framework_id),
                "case {case:?}: the fault must name the rejected value {framework_id:?}, \
                 got {message:?}"
            );
            for (assessed, entity_type) in MODELLED_FRAMEWORKS {
                let runnable = entity_type.is_some();
                assert_eq!(
                    message.contains(assessed),
                    runnable || assessed == framework,
                    "case {case:?}: the fault must name the frameworks a start can run \
                     and no other, so {assessed} must{} appear, got {message:?}",
                    if runnable { "" } else { " not" }
                );
            }
            assert_eq!(
                refused.body.pointer("/AssessmentId"),
                None,
                "case {case:?}: a refused start names no assessment, got {:?}",
                refused.body
            );

            // Nothing was started: selecting by that framework still answers the empty
            // page, and the entity's own assessments are as the fixture left them.
            let selected = call(
                &router,
                "/ListAssessments",
                json!({"Catalog": CATALOG, "MaxResults": 100, "FrameworkId": framework}),
            )
            .await;
            assert_eq!(
                (selected.status, reported_framework_ids(&selected)),
                (200, Vec::new()),
                "case {case:?}: a refused start records nothing to select, got {} with {:?}",
                selected.status,
                selected.body
            );
        }
    }

    let every = call(
        &router,
        "/ListAssessments",
        json!({"Catalog": CATALOG, "MaxResults": 100}),
    )
    .await;
    assert_eq!(
        reported_framework_ids(&every).len(),
        seeded.len(),
        "the refused starts must leave the catalog as it was, got {:?}",
        every.body
    );
}
