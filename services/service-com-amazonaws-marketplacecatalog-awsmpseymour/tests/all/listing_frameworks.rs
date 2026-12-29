// SPDX-License-Identifier: CC0-1.0

//! The LISTING frameworks of this catalog, end to end over HTTP.
//!
//! The rule under test: every framework the model's `FrameworkSummary` union declares a
//! member for is one this catalog assesses against — a `StartAssessment` naming it runs
//! that framework's controls over the state the entity named holds and records an
//! assessment whose report carries that framework's OWN summary member, computed from
//! that state. For the two listing frameworks that member is
//! `ListingQualitySummary` / `ListingRecommendationsSummary`, carrying the `@required`
//! `Tier` the listing reached and the `EntityRevision` it was read at
//! (`smithy_query(query="shape", shape="FrameworkSummary,ListingQualitySummary")`), and a
//! control of the recommendations framework also carries what it PRODUCED, the
//! `ControlSummary$ListingRecommendations` the model declares for it.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. Nothing seeds the store: the entities assessed are the ones the change
//! set started below created. Nothing waits a fixed span: each wait polls for the
//! CONDITION it needs under a generous deadline.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The framework version an assessment of this catalog reports
/// (`DescribeAssessmentResponse$FrameworkId`: "frameworkId@version (for example,
/// AMISecurity@1.0)").
const EVALUATED_VERSION: &str = "1.0";

/// The fields a listing is made of, in the order the model's own
/// `ProductContentRecommendations` declares its members ("one member for each listing
/// field": `ProductTitle`, `ShortDescription`, `LongDescription`, `SupportDescription`,
/// `Highlights`, `SearchKeywords`, `Categories`, `AdditionalResources`), each with the
/// `ContentAlternatives` member that proposes values for it — `Text` for "a text field,
/// such as `ProductTitle` or `LongDescription`", `TextList` for "`Highlights`,
/// `SearchKeywords`, or `Categories`", `AdditionalResources` for the resources
/// (`smithy_query(query="shape", shape="ProductContentRecommendations,ContentAlternatives")`).
///
/// Spelled out here rather than imported from the crate, so a field the service invents or
/// renames fails this test instead of following it.
const LISTING_FIELDS: &[(&str, &str)] = &[
    ("ProductTitle", "Text"),
    ("ShortDescription", "Text"),
    ("LongDescription", "Text"),
    ("SupportDescription", "Text"),
    ("Highlights", "TextList"),
    ("SearchKeywords", "TextList"),
    ("Categories", "TextList"),
    ("AdditionalResources", "AdditionalResources"),
];

/// The controls of the Listing Quality framework, in the order an assessment reports
/// them: one per field above.
const LISTING_QUALITY_CONTROLS: &[&str] = &[
    "ListingProductTitleContent",
    "ListingShortDescriptionContent",
    "ListingLongDescriptionContent",
    "ListingSupportDescriptionContent",
    "ListingHighlightsContent",
    "ListingSearchKeywordsContent",
    "ListingCategoriesContent",
    "ListingAdditionalResourcesContent",
];

/// The controls of the Listing Recommendations framework, in the same way: one per kind
/// of recommendation the model's `ListingRecommendations` union declares for a product
/// listing.
const LISTING_RECOMMENDATIONS_CONTROLS: &[&str] = &[
    "ListingContentRecommendations",
    "ListingFeatureRecommendations",
];

/// The features the recommendations framework reports on, in the ranked order it reports
/// them, with the listing member that declares each one.
///
/// The ids are the values `RecommendedFeatureId` publishes ("valid values are
/// `REQUEST_PRIVATE_OFFER`, `REQUEST_A_DEMO`, `PROMOTIONAL_MEDIA`, `FREE_TRIAL`, and
/// `QUICK_LAUNCH`", `smithy_query(query="shape", shape="FeatureRecommendation")`).
const LISTING_FEATURES: &[(&str, &str)] = &[
    ("REQUEST_PRIVATE_OFFER", "PrivateOffers"),
    ("REQUEST_A_DEMO", "Demos"),
    ("PROMOTIONAL_MEDIA", "PromotionalMedia"),
    ("FREE_TRIAL", "FreeTrial"),
    ("QUICK_LAUNCH", "QuickLaunch"),
];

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

    /// The string at `pointer`, or the empty string.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The fault message, however the envelope spells the member.
    fn message(&self) -> String {
        let message = self.text("/Message");
        if message.is_empty() {
            return self.text("/message");
        }
        message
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

/// A value for the listing field `member` that meets every criterion of its field: a text
/// field says enough, a list field names enough entries, and every resource links to
/// where it is.
fn satisfying_value(member: &str) -> Value {
    match member {
        "ProductTitle" => json!("A thoroughly described product"),
        "ShortDescription" => json!("A short description that says what the product does."),
        "LongDescription" => json!(
            "A long description of the product, what it runs on, and what a buyer gets \
             from it."
        ),
        "SupportDescription" => json!("Support answers by email on every business day."),
        "Highlights" => json!(["Runs anywhere", "Scales out", "Costs little"]),
        "SearchKeywords" => json!(["catalog", "listing", "assessment"]),
        "Categories" => json!(["Operating Systems", "Security", "Monitoring"]),
        "AdditionalResources" => json!([
            {"Type": "Documentation", "Text": "The user guide", "Url": "https://example.com/guide"}
        ]),
        other => panic!("the fixture has no value for the listing field {other:?}"),
    }
}

/// A listing declaring the first `met` fields so that every criterion of each one holds,
/// and the features `features` names.
fn listing(met: usize, features: &[&str]) -> Value {
    let mut details = Map::new();
    for (member, _) in LISTING_FIELDS.iter().take(met) {
        details.insert((*member).to_string(), satisfying_value(member));
    }
    for feature in features {
        details.insert((*feature).to_string(), json!(true));
    }
    Value::Object(details)
}

/// Create one entity per `(entity_type, change_type, details)` through ONE change set,
/// wait for that change set to succeed, and answer the entity ids in the order asked for.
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

/// Start an assessment of `entity_id` against `framework_id`, without judging the answer.
async fn try_start(router: &MultiServiceRouter, entity_id: &str, framework_id: &str) -> Answer {
    call(
        router,
        "/StartAssessment",
        json!({
            "Catalog": CATALOG,
            "EntityId": entity_id,
            "FrameworkId": framework_id,
        }),
    )
    .await
}

/// The same, asserting the start was served, and answer the assessment id.
async fn start_assessment(
    router: &MultiServiceRouter,
    case: &str,
    entity_id: &str,
    framework_id: &str,
) -> String {
    let answer = try_start(router, entity_id, framework_id).await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (200, ""),
        "case {case:?}: starting an assessment against {framework_id} must be served, \
         got {} {:?} with {:?}",
        answer.status,
        answer.error_code(),
        answer.body
    );
    let id = answer.text("/AssessmentId");
    assert!(
        id.starts_with("assessment-"),
        "case {case:?}: the start must answer the id of the assessment it started, got {:?}",
        answer.body
    );
    id
}

/// The report of `assessment_id` once its run has finished: the one that carries an
/// `AssessmentResult`, which is what the control results come with.
async fn finished_assessment(
    router: &MultiServiceRouter,
    case: &str,
    assessment_id: &str,
) -> Answer {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answer = call(
            router,
            "/DescribeAssessment",
            json!({"Catalog": CATALOG, "AssessmentIdentifier": assessment_id}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: describing {assessment_id} must answer 200, got {} with {:?}",
            answer.status, answer.body
        );
        if !answer.text("/AssessmentResult").is_empty() {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the assessment {assessment_id} must finish and report a \
             result, got {:?}",
            answer.body
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The `(ControlId, ControlAssessmentResult)` pairs a report carried, in order.
fn control_results(answer: &Answer) -> Vec<(String, String)> {
    answer
        .list("/ControlAssessments")
        .iter()
        .map(|control| {
            (
                control["ControlId"].as_str().unwrap_or_default().to_string(),
                control["ControlAssessmentResult"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// A start against a listing framework runs that framework over the LISTING the entity
/// holds and reports that framework's own `FrameworkSummary` member: the tier the listing
/// reached and the revision it was read at.
///
/// The rows differ along what the rule generalises over: which listing framework is
/// started, which product type the listing is of (including the three no security
/// framework covers), how much of the listing is declared — and so which tier it reaches
/// and which controls pass — and whether a declared field falls short of a criterion
/// rather than being absent.
#[tokio::test]
async fn a_started_listing_assessment_reports_the_tier_the_listing_reached() {
    let router = emulator();

    // (case, entity type, framework, the listing created, how many fields meet every
    // criterion, the tier that follows)
    let rows: Vec<(&str, &str, &str, Value, usize, &str)> = vec![
        (
            "every field of a SaaS listing",
            "SaaSProduct",
            "ListingQuality",
            listing(8, &[]),
            8,
            "EXCELLENT",
        ),
        (
            "three quarters of an AMI listing",
            "AmiProduct",
            "ListingQuality",
            listing(6, &[]),
            6,
            "STRONG",
        ),
        (
            "half of a data listing",
            "DataProduct",
            "ListingQuality",
            listing(4, &[]),
            4,
            "BASIC",
        ),
        (
            "one field of a machine learning listing",
            "MachineLearningProduct",
            "ListingQuality",
            listing(1, &[]),
            1,
            "NEEDS_IMPROVEMENT",
        ),
        (
            // Declared, so the blocking criterion holds, but shorter than the catalog
            // expects: the field meets one criterion of the two and does not count.
            "a container listing whose title says too little",
            "ContainerProduct",
            "ListingQuality",
            {
                let mut details = listing(8, &[]);
                details["ProductTitle"] = json!("Tiny");
                details
            },
            7,
            "STRONG",
        ),
        (
            "every field of a listing, under the recommendations framework",
            "SaaSProduct",
            "ListingRecommendations",
            listing(8, &[]),
            8,
            "EXCELLENT",
        ),
        (
            "three fields of a listing, under the recommendations framework",
            "SaaSProduct",
            "ListingRecommendations",
            listing(3, &[]),
            3,
            "NEEDS_IMPROVEMENT",
        ),
    ];

    // One change set creates every listing, so the fixture costs one run rather than one
    // per row.
    let specs: Vec<(&str, &str, Value)> = rows
        .iter()
        .map(|(_, entity_type, _, details, _, _)| (*entity_type, "CreateProduct", details.clone()))
        .collect();
    let entities = created_entities(&router, &specs).await;

    // Every assessment is started before any is waited for, for the same reason.
    let mut started: Vec<String> = Vec::new();
    for ((case, _, framework, _, _, _), entity_id) in rows.iter().zip(entities.iter()) {
        started.push(start_assessment(&router, case, entity_id, framework).await);
    }

    for (((case, _, framework, details, met, tier), entity_id), assessment_id) in
        rows.iter().zip(entities.iter()).zip(started.iter())
    {
        // Which fields of this listing meet every criterion: the ones the fixture
        // declared with a value that satisfies them.
        let satisfied: Vec<bool> = LISTING_FIELDS
            .iter()
            .map(|(member, _)| details.get(member) == Some(&satisfying_value(member)))
            .collect();
        assert_eq!(
            satisfied.iter().filter(|met| **met).count(),
            *met,
            "case {case:?}: the fixture must declare {met} satisfying fields, got \
             {details:?}"
        );
        let report = finished_assessment(&router, case, assessment_id).await;
        assert_eq!(
            report.text("/FrameworkId"),
            format!("{framework}@{EVALUATED_VERSION}"),
            "case {case:?}: the assessment must report the framework version it ran, got {:?}",
            report.body
        );
        assert_eq!(
            report.text("/AssessmentTargetSummary/EntityId"),
            *entity_id,
            "case {case:?}: the assessment must name the entity it assessed, got {:?}",
            report.body
        );

        // The framework's OWN summary member, and no other: the tier the listing reached
        // and the revision it was read at, and no delivery option, which this summary has
        // no member for.
        let member = format!("{framework}Summary");
        let summary = report
            .body
            .pointer("/FrameworkSummary")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summary.keys().collect::<Vec<_>>(),
            vec![&member],
            "case {case:?}: exactly the {member} member must be set, got {summary:?}"
        );
        let reported = (
            report.text(&format!("/FrameworkSummary/{member}/Tier")),
            report.text(&format!("/FrameworkSummary/{member}/EntityRevision")),
        );
        assert_eq!(
            reported,
            (tier.to_string(), "1".to_string()),
            "case {case:?}: {met} of {} fields meet every criterion, so the summary must \
             report that tier at the revision the listing was read at, got {reported:?} \
             in {:?}",
            LISTING_FIELDS.len(),
            report.body
        );

        // What the controls found, which is what the tier was computed from: the quality
        // framework reports one control per listing field, passing exactly for the fields
        // that meet every criterion.
        let results = control_results(&report);
        if *framework == "ListingQuality" {
            let expected: Vec<(String, String)> = LISTING_QUALITY_CONTROLS
                .iter()
                .zip(satisfied.iter())
                .map(|(control, passed)| {
                    (
                        (*control).to_string(),
                        if *passed { "PASS" } else { "FAIL" }.to_string(),
                    )
                })
                .collect();
            assert_eq!(
                results, expected,
                "case {case:?}: the quality framework must report one control per listing \
                 field, passing for the fields that meet every criterion, got {results:?}"
            );
        } else {
            let ids: Vec<&str> = results.iter().map(|(id, _)| id.as_str()).collect();
            assert_eq!(
                ids, LISTING_RECOMMENDATIONS_CONTROLS,
                "case {case:?}: the recommendations framework must report its own \
                 controls, got {results:?}"
            );
        }
        assert_eq!(
            report.text("/AssessmentResult"),
            if results.iter().any(|(_, result)| result == "FAIL") {
                "FAIL"
            } else {
                "PASS"
            },
            "case {case:?}: the overall result must be FAIL exactly when a control \
             failed, got {results:?} in {:?}",
            report.body
        );
    }
}

/// A control of the recommendations framework reports what it PRODUCED: the
/// `ControlSummary$ListingRecommendations` the model declares for it — the content
/// recommended for the listing field by field, and the features recommended for the
/// listing.
///
/// The rows differ along how much the listing declares: one that meets every criterion,
/// for which nothing is recommended and no feature is missing, and one that misses most
/// of them.
#[tokio::test]
async fn a_recommendations_control_reports_what_it_produced() {
    let router = emulator();

    let every_feature: Vec<&str> = LISTING_FEATURES
        .iter()
        .map(|(_, member)| *member)
        .collect();
    // (case, the listing created, the fields that meet every criterion, the features
    // declared)
    let rows: Vec<(&str, Value, usize, Vec<&str>)> = vec![
        (
            "a listing that meets every criterion and offers every feature",
            listing(8, &every_feature),
            8,
            every_feature.clone(),
        ),
        (
            // Two fields declared in full, a third declared but too short, and the rest
            // absent: the recommendation for a short field and the recommendation for an
            // absent one are both reported, and each carries its own checklist.
            "a sparse listing offering one feature",
            {
                let mut details = listing(2, &["FreeTrial"]);
                details["LongDescription"] = json!("Too short");
                details
            },
            2,
            vec!["FreeTrial"],
        ),
    ];

    let specs: Vec<(&str, &str, Value)> = rows
        .iter()
        .map(|(_, details, _, _)| ("SaaSProduct", "CreateProduct", details.clone()))
        .collect();
    let entities = created_entities(&router, &specs).await;
    let mut started: Vec<String> = Vec::new();
    for ((case, _, _, _), entity_id) in rows.iter().zip(entities.iter()) {
        started.push(start_assessment(&router, case, entity_id, "ListingRecommendations").await);
    }

    for (((case, details, met, features), _), assessment_id) in
        rows.iter().zip(entities.iter()).zip(started.iter())
    {
        let report = finished_assessment(&router, case, assessment_id).await;
        assert_eq!(
            LISTING_FIELDS
                .iter()
                .filter(|(member, _)| details.get(member) == Some(&satisfying_value(member)))
                .count(),
            *met,
            "case {case:?}: the fixture must declare {met} satisfying fields, got {details:?}"
        );
        let controls = report.list("/ControlAssessments");
        assert_eq!(
            controls.len(),
            LISTING_RECOMMENDATIONS_CONTROLS.len(),
            "case {case:?}: every control of the framework must be reported, got {:?}",
            report.body
        );

        // The content control: one member per field that needs a recommendation, and none
        // for a field that needs none ("a member is absent if nothing is recommended for
        // that field").
        let content = controls[0]
            .pointer("/ControlSummary/ListingRecommendations/ProductContentRecommendations")
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the content control must report the content it \
                     recommended, got {:?}",
                    controls[0]
                )
            });
        assert_eq!(
            content.pointer("/Citations"),
            Some(&json!([])),
            "case {case:?}: the recommendations are read off the listing, so they cite \
             no source, got {content:?}"
        );
        for (member, alternatives) in LISTING_FIELDS.iter() {
            let declared = details.get(member).is_some();
            let meets_every_criterion = details.get(member) == Some(&satisfying_value(member));
            let recommendation = content.get(member);
            assert_eq!(
                recommendation.is_some(),
                !meets_every_criterion,
                "case {case:?}: {member} must carry a recommendation exactly when it \
                 misses a criterion, got {recommendation:?}"
            );
            let Some(recommendation) = recommendation else {
                continue;
            };
            assert_eq!(
                recommendation["Status"].as_str(),
                Some("INSUFFICIENT_CONTEXT"),
                "case {case:?}: the catalog proposes no value of its own for {member}, \
                 got {recommendation:?}"
            );
            assert_eq!(
                recommendation.pointer("/Alternatives"),
                Some(&json!({*alternatives: []})),
                "case {case:?}: the alternatives of {member} are the empty list of its \
                 own kind, got {recommendation:?}"
            );
            assert!(
                !recommendation
                    .pointer("/FollowUpQuestions")
                    .and_then(Value::as_array)
                    .unwrap_or(&Vec::new())
                    .is_empty(),
                "case {case:?}: a recommendation with no proposed value asks what is \
                 missing, got {recommendation:?}"
            );
            // The checklist: the criterion the listing has to meet to be read at all,
            // then the one that makes the field say more.
            let findings: Vec<(String, String)> = recommendation
                .pointer("/Findings")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|finding| {
                    (
                        finding["Severity"].as_str().unwrap_or_default().to_string(),
                        finding["Status"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                findings,
                vec![
                    (
                        "BLOCKING".to_string(),
                        if declared { "PASS" } else { "FAIL" }.to_string()
                    ),
                    ("ADVISORY".to_string(), "FAIL".to_string()),
                ],
                "case {case:?}: the checklist of {member} must say which criteria it \
                 passes, got {recommendation:?}"
            );
        }

        // The feature control: one recommendation per feature the model publishes, each
        // saying whether the listing already has it.
        let features_reported: Vec<(String, String, String)> = controls[1]
            .pointer("/ControlSummary/ListingRecommendations/FeatureRecommendations/Recommendations")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|feature| {
                (
                    feature["FeatureId"].as_str().unwrap_or_default().to_string(),
                    feature["Status"].as_str().unwrap_or_default().to_string(),
                    feature["Severity"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        let expected: Vec<(String, String, String)> = LISTING_FEATURES
            .iter()
            .map(|(id, member)| {
                (
                    (*id).to_string(),
                    if features.contains(member) { "PASS" } else { "FAIL" }.to_string(),
                    // A feature is an addition to a listing rather than something it has
                    // to offer, so no feature recommendation blocks one.
                    "ADVISORY".to_string(),
                )
            })
            .collect();
        assert_eq!(
            features_reported, expected,
            "case {case:?}: every feature must be reported with whether the listing has \
             it, got {features_reported:?}"
        );
    }
}

/// A start is served only for a framework that assesses the entity named, and only at the
/// version this catalog evaluates: anything else defines no controls to run over that
/// entity and is refused with the modelled `ValidationException` and its 422, recording
/// nothing.
///
/// The rows differ along how the pairing misses: a security framework against a product
/// whose delivery form it does not describe, a listing framework against an entity that
/// is no listing, and a listing framework at a version this catalog does not evaluate.
#[tokio::test]
async fn a_start_against_an_entity_the_framework_does_not_assess_is_refused() {
    let router = emulator();
    let entities = created_entities(
        &router,
        &[
            ("SaaSProduct", "CreateProduct", listing(8, &[])),
            (
                "Offer",
                "CreateOffer",
                json!({"Name": "an offer of the product"}),
            ),
        ],
    )
    .await;
    let product = entities[0].clone();
    let offer = entities[1].clone();

    // (case, the entity to assess, the FrameworkId to send)
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "a security framework against a product it does not deliver",
            &product,
            "AMISecurity",
        ),
        (
            "the other security framework against the same product",
            &product,
            "ContainerSecurity",
        ),
        (
            "a listing framework against an entity that is no listing",
            &offer,
            "ListingQuality",
        ),
        (
            "the other listing framework against the same entity",
            &offer,
            "ListingRecommendations",
        ),
        (
            "a listing framework at a version this catalog does not evaluate",
            &product,
            "ListingQuality@2",
        ),
    ];

    for (case, entity_id, framework_id) in rows {
        let refused = try_start(&router, entity_id, framework_id).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (422, "ValidationException"),
            "case {case:?}: the start must be refused, got {} {:?} with {:?}",
            refused.status,
            refused.error_code(),
            refused.body
        );
        let message = refused.message();
        assert!(
            !message.is_empty(),
            "case {case:?}: the refusal must say why, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.body.pointer("/AssessmentId"),
            None,
            "case {case:?}: a refused start names no assessment, got {:?}",
            refused.body
        );
        let held = call(
            &router,
            "/ListAssessments",
            json!({
                "Catalog": CATALOG,
                "MaxResults": 100,
                "AssessmentTargetFilter": {"EntityId": entity_id},
            }),
        )
        .await;
        assert_eq!(
            (held.status, held.list("/AssessmentSummaryList").len()),
            (200, 0),
            "case {case:?}: a refused start records nothing, got {:?}",
            held.body
        );
    }

    // The listing framework the rows above misused is served against the product it does
    // assess, so the refusals are about the pairing and not about the framework.
    let served = try_start(&router, &product, "ListingQuality").await;
    assert_eq!(
        (served.status, served.error_code()),
        (200, ""),
        "the same framework must be served against the listing it assesses, got {} {:?} \
         with {:?}",
        served.status,
        served.error_code(),
        served.body
    );
}

/// The fewest of the eight listing fields that have to meet every criterion for a listing
/// to reach each tier, highest tier first.
///
/// The tier values are the ones `ListingQualityTier` publishes ("valid values are
/// `NEEDS_IMPROVEMENT`, `BASIC`, `STRONG`, and `EXCELLENT`",
/// `smithy_query(query="doc", shape="ListingQualitySummary", member="Tier")`); how many
/// fields reach each one is not published, so the cuts here are the shares the catalog
/// reports — every field, three quarters, half, and below that.
const TIER_CUTS: &[(usize, &str)] = &[
    (8, "EXCELLENT"),
    (6, "STRONG"),
    (4, "BASIC"),
    (0, "NEEDS_IMPROVEMENT"),
];

/// The tier a listing `met` of whose eight fields meet every criterion reaches.
fn tier_for(met: usize) -> &'static str {
    TIER_CUTS
        .iter()
        .find(|(fewest, _)| met >= *fewest)
        .map(|(_, tier)| *tier)
        .expect("every count reaches a tier")
}

/// The first `count` listing fields, by the member each one is carried in.
fn first_fields(count: usize) -> Vec<&'static str> {
    LISTING_FIELDS
        .iter()
        .take(count)
        .map(|(member, _)| *member)
        .collect()
}

/// Start an assessment of `entity_id` against `framework_id`, supplying input for each
/// control `attested` names, and answer the id of the assessment it started.
async fn start_with_input(
    router: &MultiServiceRouter,
    case: &str,
    entity_id: &str,
    framework_id: &str,
    attested: &[(&str, Value)],
) -> String {
    let mut body = json!({
        "Catalog": CATALOG,
        "EntityId": entity_id,
        "FrameworkId": framework_id,
    });
    if !attested.is_empty() {
        body["Controls"] = Value::Array(
            attested
                .iter()
                .map(|(control, input)| json!({"ControlId": control, "Input": input}))
                .collect(),
        );
    }
    let answer = call(router, "/StartAssessment", body).await;
    assert_eq!(
        (answer.status, answer.error_code()),
        (200, ""),
        "case {case:?}: the start must be served, got {} {:?} with {:?}",
        answer.status,
        answer.error_code(),
        answer.body
    );
    answer.text("/AssessmentId")
}

/// The `(ControlId, ControlAssessmentResult, VerificationSource)` triples a report
/// carried, in order.
fn control_sources(answer: &Answer) -> Vec<(String, String, String)> {
    answer
        .list("/ControlAssessments")
        .iter()
        .map(|control| {
            (
                control["ControlId"].as_str().unwrap_or_default().to_string(),
                control["ControlAssessmentResult"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                control["VerificationSource"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// One row of the tier table: the case, the listing framework started, the listing the
/// catalog holds, the controls the request supplies input for with that input, the fields
/// of the listing the run assessed that meet every criterion, and the tier that follows.
type TierRow = (
    &'static str,
    &'static str,
    Value,
    Vec<(&'static str, Value)>,
    Vec<&'static str>,
    &'static str,
);

/// The tier a listing framework reports is read off the SAME listing its controls were run
/// over: a field whose control the request supplied input for counts by that input, and
/// every other field counts by the member the entity holds — so the tier and the control
/// results of one assessment can never disagree.
///
/// The rows differ along which listing framework is started, which control is given input
/// and how many of them are, whether that input raises, lowers or leaves the field's
/// verdict, whether it carries nothing for the field at all, and how much of the listing
/// the catalog itself holds.
#[tokio::test]
async fn the_tier_is_read_off_the_listing_the_controls_were_run_over() {
    let router = emulator();

    let rows: Vec<TierRow> = vec![
        (
            // The reported shape of the defect: a field the stored listing leaves absent,
            // attested with a value that meets its criteria.
            "a keyword list attested for a field the stored listing leaves absent",
            "ListingQuality",
            listing(5, &[]),
            vec![(
                "ListingSearchKeywordsContent",
                json!({"SearchKeywords": ["alpha", "beta", "gamma"]}),
            )],
            {
                let mut fields = first_fields(5);
                fields.push("SearchKeywords");
                fields
            },
            "STRONG",
        ),
        (
            // The same rule the other way round: the attested value says less than the
            // stored one, so the field stops counting.
            "a title attested with a value that says too little",
            "ListingQuality",
            listing(8, &[]),
            vec![("ListingProductTitleContent", json!({"ProductTitle": "Tiny"}))],
            first_fields(8)
                .into_iter()
                .filter(|member| *member != "ProductTitle")
                .collect(),
            "STRONG",
        ),
        (
            // "a control that you don't specify gets no input" — a control that IS
            // specified is assessed over what its input carries, which here is nothing for
            // the field, so the field is undeclared however the stored listing reads.
            "an input that carries nothing for the field it is given for",
            "ListingQuality",
            listing(8, &[]),
            vec![("ListingCategoriesContent", json!({}))],
            first_fields(8)
                .into_iter()
                .filter(|member| *member != "Categories")
                .collect(),
            "STRONG",
        ),
        (
            "two fields attested at once",
            "ListingQuality",
            listing(4, &[]),
            vec![
                (
                    "ListingHighlightsContent",
                    json!({"Highlights": satisfying_value("Highlights")}),
                ),
                (
                    "ListingSearchKeywordsContent",
                    json!({"SearchKeywords": satisfying_value("SearchKeywords")}),
                ),
            ],
            {
                let mut fields = first_fields(4);
                fields.push("Highlights");
                fields.push("SearchKeywords");
                fields
            },
            "STRONG",
        ),
        (
            "the one field the stored listing is missing, attested",
            "ListingQuality",
            listing(7, &[]),
            vec![(
                "ListingAdditionalResourcesContent",
                json!({"AdditionalResources": satisfying_value("AdditionalResources")}),
            )],
            first_fields(8),
            "EXCELLENT",
        ),
        (
            // No control is given input, so every field counts by the stored listing —
            // the catalog's own finding, unchanged by this rule.
            "no control given input at all",
            "ListingQuality",
            listing(6, &[]),
            Vec::new(),
            first_fields(6),
            "STRONG",
        ),
        (
            // The recommendations framework reads every field inside its content control,
            // so input for that one control is the whole listing it was run over.
            "a whole listing attested to the content control",
            "ListingRecommendations",
            listing(2, &[]),
            vec![("ListingContentRecommendations", listing(8, &[]))],
            first_fields(8),
            "EXCELLENT",
        ),
        (
            "a content control attested with less than the stored listing declares",
            "ListingRecommendations",
            listing(8, &[]),
            vec![("ListingContentRecommendations", listing(4, &[]))],
            first_fields(4),
            "BASIC",
        ),
    ];

    // One change set creates every listing, and every assessment is started before any is
    // waited for, so the fixture costs one run rather than one per row.
    let specs: Vec<(&str, &str, Value)> = rows
        .iter()
        .map(|(_, _, held, _, _, _)| ("SaaSProduct", "CreateProduct", held.clone()))
        .collect();
    let entities = created_entities(&router, &specs).await;
    let mut started: Vec<String> = Vec::new();
    for ((case, framework, _, attested, _, _), entity_id) in rows.iter().zip(entities.iter()) {
        started.push(start_with_input(&router, case, entity_id, framework, attested).await);
    }

    for (((case, framework, _, attested, satisfied, tier), _), assessment_id) in
        rows.iter().zip(entities.iter()).zip(started.iter())
    {
        let met = satisfied.len();
        assert_eq!(
            tier_for(met),
            *tier,
            "case {case:?}: {met} satisfied fields reach {:?}, so the row expects the \
             wrong tier {tier:?}",
            tier_for(met)
        );
        let report = finished_assessment(&router, case, assessment_id).await;

        let member = format!("{framework}Summary");
        let reported = report.text(&format!("/FrameworkSummary/{member}/Tier"));
        assert_eq!(
            reported, *tier,
            "case {case:?}: {met} of {} fields of the listing this run assessed meet \
             every criterion, so the summary must report {tier:?}, got {reported:?} in \
             {:?}",
            LISTING_FIELDS.len(),
            report.body
        );
        assert_eq!(
            report.text(&format!("/FrameworkSummary/{member}/EntityRevision")),
            "1",
            "case {case:?}: the summary must name the revision the entity was read at, \
             got {:?}",
            report.body
        );

        // The control results the tier has to agree with, each with where its result came
        // from: a control the request supplied input for reports the caller's own
        // attestation, every other one the catalog's finding.
        let results = control_sources(&report);
        let attested_ids: Vec<&str> = attested.iter().map(|(control, _)| *control).collect();
        if *framework == "ListingQuality" {
            let expected: Vec<(String, String, String)> = LISTING_QUALITY_CONTROLS
                .iter()
                .zip(LISTING_FIELDS.iter())
                .map(|(control, (field, _))| {
                    (
                        (*control).to_string(),
                        if satisfied.contains(field) { "PASS" } else { "FAIL" }.to_string(),
                        if attested_ids.contains(control) {
                            "SELF_ATTESTED"
                        } else {
                            "AWS_VERIFIED"
                        }
                        .to_string(),
                    )
                })
                .collect();
            assert_eq!(
                results, expected,
                "case {case:?}: every control must report its field of the listing this \
                 run assessed, and where that result came from, got {results:?}"
            );
        } else {
            // The content control reads every field, so what it produced is the same
            // listing the tier was read off: a recommendation for each field that misses
            // a criterion and none for a field that meets them all.
            let content = &results[0];
            assert_eq!(
                (content.0.as_str(), content.1.as_str(), content.2.as_str()),
                (
                    "ListingContentRecommendations",
                    if met == LISTING_FIELDS.len() { "PASS" } else { "FAIL" },
                    if attested_ids.contains(&"ListingContentRecommendations") {
                        "SELF_ATTESTED"
                    } else {
                        "AWS_VERIFIED"
                    },
                ),
                "case {case:?}: the content control must report the listing this run \
                 assessed, got {results:?}"
            );
            let produced = report
                .list("/ControlAssessments")
                .first()
                .and_then(|control| {
                    control
                        .pointer("/ControlSummary/ListingRecommendations/ProductContentRecommendations")
                        .cloned()
                })
                .unwrap_or_default();
            let recommended: Vec<&str> = LISTING_FIELDS
                .iter()
                .map(|(field, _)| *field)
                .filter(|field| produced.get(field).is_some())
                .collect();
            let expected: Vec<&str> = LISTING_FIELDS
                .iter()
                .map(|(field, _)| *field)
                .filter(|field| !satisfied.contains(field))
                .collect();
            assert_eq!(
                recommended, expected,
                "case {case:?}: the content control must recommend a value for exactly \
                 the fields of the assessed listing that miss a criterion, got \
                 {produced:?}"
            );
        }
        assert_eq!(
            report.text("/AssessmentResult"),
            if results.iter().any(|(_, result, _)| result == "FAIL") {
                "FAIL"
            } else {
                "PASS"
            },
            "case {case:?}: the overall result must be FAIL exactly when a control \
             failed, got {results:?} in {:?}",
            report.body
        );
    }
}
