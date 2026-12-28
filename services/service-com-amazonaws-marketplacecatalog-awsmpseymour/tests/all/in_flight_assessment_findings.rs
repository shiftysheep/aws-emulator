// SPDX-License-Identifier: CC0-1.0

//! What a report of an assessment whose run is STILL IN FLIGHT may carry, end to end over
//! HTTP and over the record projection both reads share.
//!
//! The rule under test: a projection of an assessment reports a value the run GRADED —
//! its overall result, its control results, and the `FrameworkSummary` member carrying the
//! quality tier the listing reached — only once that run has finished; a value that merely
//! names WHAT was assessed (the entity, the change set, the delivery option a security
//! framework evaluated) is reported throughout. `StartAssessment` "returns the ID of the
//! assessment immediately" and the assessment "runs asynchronously", so a caller polling
//! `DescribeAssessment` must never read a verdict out of a run the same answer says has
//! published no result and no control result.
//!
//! Which members are a graded verdict and which name the resource assessed comes from the
//! model: `ListingQualitySummary$Tier` / `ListingRecommendationsSummary$Tier` are "the
//! quality tier of the listing" with `EntityRevision` "the revision of the entity that the
//! tier was evaluated against", while `AMISecuritySummary$DeliveryOptionId` /
//! `ContainerSecuritySummary$DeliveryOptionId` are "the unique ID of the delivery option
//! that was evaluated" (`smithy_query(query="shape",
//! shape="FrameworkSummary,ListingQualitySummary,AMISecuritySummary")`).
//!
//! The rows differ along what the rule generalises over: which framework was started (each
//! of the four the model declares a summary member for), which product type and how much
//! of its listing is declared — and so which tier the run grades — and whether the report
//! is read through `DescribeAssessment` or through the `AssessmentSummary` of
//! `ListAssessments`. Nothing seeds the store over HTTP: the entities assessed are the ones
//! the change set below created, and no wait is a fixed span — each one polls for the
//! CONDITION it needs under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::ops::types::{
    ControlAssessment, FrameworkSummary,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    assessment_arn, AssessmentRecord, ASSESSMENT_FRAMEWORKS, ASSESSMENT_RUN, LISTING_FRAMEWORKS,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// How long a poll waits for a condition the clock owes before giving up: far longer than
/// any span this service schedules, so a loaded host waits rather than failing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll sleeps between looks. Only ever slept INSIDE a poll loop.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The listing fields a product's details declare, in the order the model's
/// `ProductContentRecommendations` declares its members, each with a value that meets every
/// criterion of its field — the fixture declares a prefix of these, so a row's listing
/// reaches a known tier.
fn satisfying_fields() -> Vec<(&'static str, Value)> {
    vec![
        ("ProductTitle", json!("A thoroughly described product")),
        (
            "ShortDescription",
            json!("A short description that says what the product does."),
        ),
        (
            "LongDescription",
            json!("A long description of the product, what it runs on, and what a buyer gets."),
        ),
        (
            "SupportDescription",
            json!("Support answers by email on every business day."),
        ),
        (
            "Highlights",
            json!(["Runs anywhere", "Scales out", "Costs little"]),
        ),
        (
            "SearchKeywords",
            json!(["catalog", "listing", "assessment"]),
        ),
        (
            "Categories",
            json!(["Operating Systems", "Security", "Monitoring"]),
        ),
        (
            "AdditionalResources",
            json!([{"Type": "Documentation", "Text": "The user guide", "Url": "https://example.com/guide"}]),
        ),
    ]
}

/// A listing declaring the first `met` fields so that every criterion of each one holds.
fn listing(met: usize) -> Value {
    let mut details = Map::new();
    for (member, value) in satisfying_fields().into_iter().take(met) {
        details.insert(member.to_string(), value);
    }
    Value::Object(details)
}

/// The details of a change that submits one AMI delivery option as a product version, so a
/// security framework has a delivery option to evaluate.
fn ami_version() -> Value {
    json!({
        "Version": {"VersionTitle": "1.0"},
        "DeliveryOptions": [{
            "Details": {"AmiDeliveryOptionDetails": {
                "AmiSource": {
                    "AmiId": "ami-0abcdef1234567890",
                    "AccessRoleArn": "arn:aws:iam::123456789012:role/MarketplaceScan",
                    "UserName": "ec2-user",
                },
                "SecurityGroups": [{"IpProtocol": "tcp", "IpRanges": ["10.0.0.0/16"]}],
                "UsageInstructions": "Connect over SSH.",
            }},
        }],
    })
}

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

/// Create one entity per `(entity_type, change_type, details)` through ONE change set, wait
/// for that change set to succeed, and answer the entity ids in the order asked for.
async fn created_entities(
    router: &MultiServiceRouter,
    specs: &[(&str, &str, Value)],
) -> Vec<String> {
    let changes: Vec<Value> = specs
        .iter()
        .map(|(entity_type, change_type, details)| {
            json!({
                "ChangeType": change_type,
                "Entity": {"Type": format!("{entity_type}@1.0")},
                "DetailsDocument": details,
            })
        })
        .collect();
    let started = call(
        router,
        "/StartChangeSet",
        json!({"Catalog": CATALOG, "ChangeSet": changes}),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "the fixture's change set must be accepted, got {} with {:?}",
        started.status, started.body
    );
    let change_set_id = started.text("/ChangeSetId");

    // The change set is asynchronous, so the fixture waits for the CONDITION it needs —
    // the change set having succeeded, which is what makes its entities exist.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let listed = call(
            router,
            "/ListChangeSets",
            json!({"Catalog": CATALOG, "MaxResults": 20}),
        )
        .await;
        let summary = listed
            .list("/ChangeSetSummaryList")
            .into_iter()
            .find(|item| item["ChangeSetId"].as_str() == Some(change_set_id.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "the fixture's change set {change_set_id} must be listed, got {:?}",
                    listed.body
                )
            });
        let status = summary["Status"].as_str().unwrap_or_default().to_string();
        if status == "SUCCEEDED" {
            let ids: Vec<String> = summary["EntityIdList"]
                .as_array()
                .map(|ids| {
                    ids.iter()
                        .map(|id| id.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                ids.len(),
                specs.len(),
                "the fixture must create one entity per change, got {summary:?}"
            );
            return ids;
        }
        assert!(
            status != "FAILED" && Instant::now() < deadline,
            "the fixture's change set must succeed, got {status:?} with {summary:?}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Start an assessment of `entity_id` against `framework_id` and answer its id. The run is
/// still in flight when this answers.
async fn start_assessment(
    router: &MultiServiceRouter,
    case: &str,
    entity_id: &str,
    framework_id: &str,
) -> String {
    let started = call(
        router,
        "/StartAssessment",
        json!({
            "Catalog": CATALOG,
            "EntityId": entity_id,
            "FrameworkId": framework_id,
        }),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: starting an assessment against {framework_id} must be served, got {} \
         with {:?}",
        started.status, started.body
    );
    let id = started.text("/AssessmentId");
    assert!(
        id.starts_with("assessment-"),
        "case {case:?}: the start must answer the id of the assessment it started, got {:?}",
        started.body
    );
    id
}

/// What `DescribeAssessment` reports for `assessment_id`.
async fn describe_assessment(router: &MultiServiceRouter, case: &str, id: &str) -> Answer {
    let answer = call(
        router,
        "/DescribeAssessment",
        json!({"Catalog": CATALOG, "AssessmentIdentifier": id}),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: describing {id} must answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// The `AssessmentSummary` `ListAssessments` reports for `assessment_id`, read through the
/// singular `EntityId` filter, which applies no per-entity dedup.
async fn listed_summary(
    router: &MultiServiceRouter,
    case: &str,
    entity_id: &str,
    assessment_id: &str,
) -> Value {
    let listed = call(
        router,
        "/ListAssessments",
        json!({
            "Catalog": CATALOG,
            "MaxResults": 100,
            "AssessmentTargetFilter": {"EntityId": entity_id},
        }),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: listing the assessments of {entity_id} must answer 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed
        .list("/AssessmentSummaryList")
        .into_iter()
        .find(|summary| summary["AssessmentId"].as_str() == Some(assessment_id))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the assessment {assessment_id} must be listed for {entity_id}, \
                 got {:?}",
                listed.body
            )
        })
}

/// The report of `assessment_id` once its run has finished: the one that carries an
/// `AssessmentResult`, which is what the findings come with.
async fn finished_assessment(router: &MultiServiceRouter, case: &str, id: &str) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answer = describe_assessment(router, case, id).await;
        if !answer.text("/AssessmentResult").is_empty() {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the assessment {id} must finish and report a result, got {:?}",
            answer.body
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// One row of the end-to-end table below: an entity the fixture creates, the framework
/// started over it, and what the report must carry while the run is in flight and once it
/// has finished.
struct Row {
    /// What this row is, named in every assertion it drives.
    case: &'static str,
    /// The product type the entity is of.
    entity_type: &'static str,
    /// The change that creates it.
    change_type: &'static str,
    /// The details that change submits, which is what the run reads.
    details: Value,
    /// The framework `StartAssessment` names.
    framework: &'static str,
    /// The `FrameworkSummary` member that framework reports.
    member: &'static str,
    /// The tier the run grades once it has finished, for a framework whose summary member
    /// reports one; `None` for a framework whose member names the delivery option
    /// evaluated instead.
    tier: Option<&'static str>,
}

/// A run still in flight publishes no finding: neither its overall result, nor a control
/// result, nor the tier its controls were graded from — while the delivery option a security
/// framework evaluated, which names what the run is OVER, is reported throughout. Once the
/// run has finished the same two reads carry the verdict it graded.
#[tokio::test]
async fn a_running_assessment_publishes_no_graded_verdict() {
    let router = emulator();

    let rows: Vec<Row> = vec![
        Row {
            case: "every field of a SaaS listing under the quality framework",
            entity_type: "SaaSProduct",
            change_type: "CreateProduct",
            details: listing(8),
            framework: "ListingQuality",
            member: "ListingQualitySummary",
            tier: Some("EXCELLENT"),
        },
        Row {
            case: "half of a data listing under the quality framework",
            entity_type: "DataProduct",
            change_type: "CreateProduct",
            details: listing(4),
            framework: "ListingQuality",
            member: "ListingQualitySummary",
            tier: Some("BASIC"),
        },
        Row {
            case: "three quarters of a container listing under the recommendations framework",
            entity_type: "ContainerProduct",
            change_type: "CreateProduct",
            details: listing(6),
            framework: "ListingRecommendations",
            member: "ListingRecommendationsSummary",
            tier: Some("STRONG"),
        },
        Row {
            case: "one field of a machine learning listing under the recommendations framework",
            entity_type: "MachineLearningProduct",
            change_type: "CreateProduct",
            details: listing(1),
            framework: "ListingRecommendations",
            member: "ListingRecommendationsSummary",
            tier: Some("NEEDS_IMPROVEMENT"),
        },
        // A security framework grades no tier: its summary member names the delivery
        // option that was evaluated, which is what the run is over rather than a finding
        // of it.
        Row {
            case: "an AMI delivery option under the AMI security framework",
            entity_type: "AmiProduct",
            change_type: "AddDeliveryOptions",
            details: ami_version(),
            framework: "AMISecurity",
            member: "AMISecuritySummary",
            tier: None,
        },
    ];

    // One change set creates every entity, so the fixture costs one run rather than one per
    // row.
    let specs: Vec<(&str, &str, Value)> = rows
        .iter()
        .map(|row| (row.entity_type, row.change_type, row.details.clone()))
        .collect();
    let entities = created_entities(&router, &specs).await;

    // Every assessment is started before any is observed, so each one is read while its run
    // is as fresh as possible.
    let mut started: Vec<String> = Vec::with_capacity(rows.len());
    for (row, entity_id) in rows.iter().zip(entities.iter()) {
        started.push(start_assessment(&router, row.case, entity_id, row.framework).await);
    }

    for ((row, entity_id), assessment_id) in
        rows.iter().zip(entities.iter()).zip(started.iter())
    {
        let (case, member, tier) = (row.case, row.member, row.tier);
        let running = describe_assessment(&router, case, assessment_id).await;
        assert_eq!(
            (
                running.text("/AssessmentResult"),
                running.list("/ControlAssessments").len()
            ),
            (String::new(), 0),
            "case {case:?}: the run must still be in flight, publishing neither a result nor \
             a control result, got {:?}",
            running.body
        );

        // The verdict-bearing member is the tier: a framework that grades one reports no
        // summary at all while the run is in flight (`Tier` is `@required` in it), and one
        // that names the delivery option evaluated reports it throughout.
        let in_flight_summary = running.body.pointer("/FrameworkSummary").cloned();
        match tier {
            Some(_) => assert_eq!(
                in_flight_summary, None,
                "case {case:?}: a run that has published no result and no control result \
                 publishes no tier either, got {:?}",
                running.body
            ),
            None => assert!(
                !running
                    .text(&format!("/FrameworkSummary/{member}/DeliveryOptionId"))
                    .is_empty(),
                "case {case:?}: the delivery option the run is over names what was assessed, \
                 so it is reported while the run is in flight, got {:?}",
                running.body
            ),
        }

        // The same answer through the list projection, which reads the same record.
        let summary = listed_summary(&router, case, entity_id, assessment_id).await;
        assert_eq!(
            summary["AssessmentResult"].as_str(),
            None,
            "case {case:?}: the summary of a run in flight reports no result, got {summary:?}"
        );
        assert_eq!(
            summary.pointer("/FrameworkSummary").cloned(),
            in_flight_summary,
            "case {case:?}: both projections of one record report the same framework summary, \
             got {summary:?}"
        );
    }

    for ((row, entity_id), assessment_id) in
        rows.iter().zip(entities.iter()).zip(started.iter())
    {
        let (case, member, tier) = (row.case, row.member, row.tier);
        let finished = finished_assessment(&router, case, assessment_id).await;
        assert!(
            !finished.list("/ControlAssessments").is_empty(),
            "case {case:?}: a finished run reports the controls it ran, got {:?}",
            finished.body
        );
        match tier {
            Some(expected) => {
                let reported = (
                    finished.text(&format!("/FrameworkSummary/{member}/Tier")),
                    finished.text(&format!("/FrameworkSummary/{member}/EntityRevision")),
                );
                assert_eq!(
                    reported,
                    (expected.to_string(), "1".to_string()),
                    "case {case:?}: the finished run publishes the tier it graded at the \
                     revision it read the listing at, got {reported:?} in {:?}",
                    finished.body
                );
            }
            None => assert!(
                !finished
                    .text(&format!("/FrameworkSummary/{member}/DeliveryOptionId"))
                    .is_empty(),
                "case {case:?}: the finished run still names the delivery option it \
                 evaluated, got {:?}",
                finished.body
            ),
        }

        // And through the list projection, which must now carry the verdict too.
        let summary = listed_summary(&router, case, entity_id, assessment_id).await;
        assert_eq!(
            summary["AssessmentResult"].as_str(),
            finished.body["AssessmentResult"].as_str(),
            "case {case:?}: both projections report the same published result, got {summary:?}"
        );
        assert_eq!(
            summary.pointer("/FrameworkSummary").cloned(),
            finished.body.pointer("/FrameworkSummary").cloned(),
            "case {case:?}: both projections report the same published framework summary, \
             got {summary:?}"
        );
    }
}

/// The instant the record-level rows below are projected at: a constant rather than the
/// host's clock, so nothing here depends on how fast the host runs.
fn projected_at() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

/// One assessment record of `framework`, running as of [`projected_at`] when `running`.
fn record(framework: &str, running: bool) -> AssessmentRecord {
    let listing = LISTING_FRAMEWORKS.contains(&framework);
    AssessmentRecord {
        id: "assessment-1".to_string(),
        arn: assessment_arn("eu-west-1", "assessment-1"),
        framework_id: format!("{framework}@1.0"),
        framework: framework.to_string(),
        delivery_option_id: (!listing).then(|| "do-1".to_string()),
        tier: listing.then(|| "STRONG".to_string()),
        entity_revision: listing.then(|| "3".to_string()),
        entity_id: Some("ent-1".to_string()),
        change_set_id: None,
        result: "PASS".to_string(),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        expires_at: "2026-02-01T00:00:00Z".to_string(),
        controls: vec![ControlAssessment {
            control_id: Some("control-1".to_string()),
            control_assessment_result: Some("PASS".to_string()),
            verification_source: Some("AWS_VERIFIED".to_string()),
            errors: None,
            control_summary: None,
        }],
        runs_until: running.then(|| projected_at() + ASSESSMENT_RUN),
        tags: Vec::new(),
    }
}

/// What a record's `FrameworkSummary` reports, flattened: the member set, the tier it
/// grades and the delivery option it names.
fn reported(
    summary: Option<&FrameworkSummary>,
) -> (&'static str, Option<String>, Option<String>, Option<String>) {
    match summary {
        Some(FrameworkSummary::AMISecuritySummary(member)) => (
            "AMISecuritySummary",
            None,
            None,
            member.delivery_option_id.clone(),
        ),
        Some(FrameworkSummary::ContainerSecuritySummary(member)) => (
            "ContainerSecuritySummary",
            None,
            None,
            member.delivery_option_id.clone(),
        ),
        Some(FrameworkSummary::ListingQualitySummary(member)) => (
            "ListingQualitySummary",
            Some(member.tier.clone()),
            member.entity_revision.clone(),
            None,
        ),
        Some(FrameworkSummary::ListingRecommendationsSummary(member)) => (
            "ListingRecommendationsSummary",
            Some(member.tier.clone()),
            member.entity_revision.clone(),
            None,
        ),
        None => ("none", None, None, None),
    }
}

/// The projection both reads share obeys the rule for EVERY framework the model declares a
/// summary member for: a graded tier is reported only once the run has finished, beside the
/// result and the control results, while the delivery option evaluated is reported
/// throughout.
#[test]
fn a_record_reports_a_graded_tier_only_once_its_run_has_finished() {
    let now = projected_at();
    for framework in ASSESSMENT_FRAMEWORKS {
        for running in [true, false] {
            let held = record(framework, running);
            let summary = held.to_summary(now);
            let case = format!("{framework} while running={running}");

            assert_eq!(
                (
                    summary.assessment_result.as_deref(),
                    held.reported_controls(now).len()
                ),
                if running {
                    (None, 0)
                } else {
                    (Some("PASS"), 1)
                },
                "case {case:?}: a running record publishes neither result nor control \
                 result, and a finished one publishes both, got {summary:?}"
            );

            let expected = match (LISTING_FRAMEWORKS.contains(framework), running) {
                // A graded tier is a finding of the run: withheld while it is in flight.
                (true, true) => ("none", None, None, None),
                (true, false) => (
                    if *framework == "ListingQuality" {
                        "ListingQualitySummary"
                    } else {
                        "ListingRecommendationsSummary"
                    },
                    Some("STRONG".to_string()),
                    Some("3".to_string()),
                    None,
                ),
                // The delivery option names what was assessed, not a finding.
                (false, _) => (
                    if *framework == "AMISecurity" {
                        "AMISecuritySummary"
                    } else {
                        "ContainerSecuritySummary"
                    },
                    None,
                    None,
                    Some("do-1".to_string()),
                ),
            };
            let actual = reported(summary.framework_summary.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: the summary must carry only what the run has published, got \
                 {actual:?}"
            );

            // The target is reported whatever the run has reached: it names what is being
            // assessed rather than what was found.
            assert_eq!(
                summary
                    .assessment_target_summary
                    .as_ref()
                    .and_then(|target| target.entity_id.as_deref()),
                Some("ent-1"),
                "case {case:?}: the target is reported throughout the run, got {summary:?}"
            );
        }
    }
}
