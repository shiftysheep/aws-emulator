// SPDX-License-Identifier: CC0-1.0

//! What makes a resource resolve to nothing, and what a lookup that resolves to nothing
//! reports.
//!
//! RULE: a not-found refusal names the KIND of resource whose lookup failed, in the
//! sentence Amazon Personalize words that kind with and with the ARN the request carried as
//! its one variable part — so a filter reads the filter sentence, a reference to a solution
//! version whose solution was never created reads the SOLUTION sentence (a version's ARN is
//! its solution's with the version id appended, and the reference is resolved through that
//! solution), and only a version id an existing solution never minted reads the version's
//! own Arn-generic sentence. A delete is what makes a resource resolve to nothing: once
//! `DeleteFilter` is accepted the filter is gone from BOTH planes, so every later read of it
//! is refused as absent and no recommendation can be filtered by it any more.
//!
//! Every case drives the production `MultiServiceRouter` with the Personalize control
//! plane, the Personalize Events ingestion plane and the Personalize Runtime inference plane
//! mounted on ONE shared engine, so what is asserted is what a signing AWS client would see
//! — routing, deserialization, constraint validation, the handlers and serialization
//! included — and whether a resource still EXISTS is read from the plane that owns each
//! answer rather than from the store directly.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";

/// The account id this emulator mints every ARN under, as the emulator's own ARN helper
/// writes it ([`::emulator_server::emulator_arn`]).
const ACCOUNT: &str = "000000000000";

/// The terminal status of a create in this emulator.
const STATUS_ACTIVE: &str = "ACTIVE";

/// A recipe the service publishes, so a solution is created for a recipe that exists.
/// Source: the recipe catalog `CreateSolution` resolves `recipeArn` against
/// ([`super::pipeline::RECIPES`]).
const RECIPE: &str = "arn:aws:personalize:::recipe/aws-user-personalization";

/// The inference route a campaign deploying [`RECIPE`] is served on.
const RECOMMENDATIONS: &str = "/recommendations";

/// The Avro document an Interactions dataset's schema is written with: exactly the fields
/// that type requires ([`super::REQUIRED_SCHEMA_FIELDS`]), in the Avro JSON form
/// `CreateSchema` documents.
const INTERACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Interactions",
     "namespace":"com.amazonaws.personalize.schema",
     "fields":[{"name":"USER_ID","type":"string"},{"name":"ITEM_ID","type":"string"},
               {"name":"TIMESTAMP","type":"long"}],"version":"1.0"}"#;

/// What a lookup of a FILTER that resolves to nothing answers. Written out here rather than
/// read from [`super::resource_not_found_message`]: a test that asserted the handler's own
/// helper would pass whatever that helper said. Keep every expectation below independent.
fn filter_not_found_message(arn: &str) -> String {
    format!("The given filter does not exist: {arn}")
}

/// The same, for a lookup that resolves to no SOLUTION.
fn solution_not_found_message(arn: &str) -> String {
    format!("The given solution does not exist: {arn}")
}

/// The same, for a lookup that resolves to no VERSION of a solution this service holds,
/// which Amazon Personalize words Arn-generically — naming neither the kind of resource nor
/// the solution the version's ARN is nested in.
fn solution_version_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// One emulator: the Personalize control plane, the Personalize Events ingestion plane and
/// the Personalize Runtime inference plane, all on ONE shared engine — which is what the
/// assembled router does.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("personalize.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header("authorization", sigv4())
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, parse(&response.into_body()))
    }

    /// One call on another plane's endpoint (restJson1 `POST <route>`), told apart from the
    /// control plane by its host and path.
    async fn plane(&self, service: &str, route: &str, body: Value) -> (u16, Value) {
        let request = ::http::Request::builder()
            .method("POST")
            .uri(route)
            .header("host", format!("{service}.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", sigv4())
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, parse(&response.into_body()))
    }
}

/// The `Authorization` header every request carries: it is what names the region and the
/// signing name, exactly as a signing client's would.
fn sigv4() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
         /personalize/aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// A response body as JSON, or `Null` when it carries none.
fn parse(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The `__type` discriminator an error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Assert `operation` answered 200, and return the body it answered with.
async fn ok(emulator: &Emulator, operation: &str, body: Value, case: &str) -> Value {
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {answered:?}"
    );
    answered
}

/// The member of `body` as text.
fn text(body: &Value, member: &str, case: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {body:?}"))
        .to_string()
}

/// Assert `operation` refused `body` as a missing resource with exactly `expected`.
async fn assert_absent(emulator: &Emulator, operation: &str, body: Value, expected: &str, case: &str) {
    let (status, answered) = emulator.call(operation, body).await;
    // An awsJson1_1 service answers every client error with the protocol's one client
    // status, which the recordings of this service show is 400 for this class.
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer HTTP 400, got {status} {answered:?}"
    );
    assert!(
        error_code(&answered).contains("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException from {operation}, got {answered:?}"
    );
    let message = error_message(&answered);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?} from {operation}, got {message:?}"
    );
}

/// An ARN of this service's form, in the test's own region and account.
fn arn(resource: &str) -> String {
    format!("arn:aws:personalize:{REGION}:{ACCOUNT}:{resource}")
}

/// One row of the filter table: the expression the filter under test carries.
struct FilterRow {
    case: &'static str,
    expression: &'static str,
}

/// RULE: an accepted `DeleteFilter` removes the filter from BOTH planes — the control plane
/// refuses every later read of it as absent, in the wording Amazon Personalize uses for a
/// filter, and the inference plane stops applying it — while every filter the request did
/// not name survives and the name the deleted filter's ARN was minted from is free again.
#[tokio::test]
async fn a_deleted_filter_is_gone_from_the_control_plane_and_the_inference_plane() {
    // The rows differ along what the rule generalises over: the expression the filter
    // carries — which element it is written with, which item field it reads and how many
    // values it names. Each is an expression `CreateFilter` accepts
    // (`smithy_query(query="doc", shape="CreateFilterRequest", member="filterExpression")`).
    let rows: &[FilterRow] = &[
        FilterRow {
            case: "an EXCLUDE filter on one genre",
            expression: r#"EXCLUDE ItemID WHERE Items.GENRE IN ("Comedy")"#,
        },
        FilterRow {
            case: "an INCLUDE filter on two genres",
            expression: r#"INCLUDE ItemID WHERE Items.GENRE IN ("Drama", "Action")"#,
        },
        FilterRow {
            case: "a filter reading another item field",
            expression: r#"EXCLUDE ItemID WHERE Items.CATEGORY IN ("clearance")"#,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let stem = format!("row{index}");
        let group = create_group_with_records(&emulator, &stem, case).await;
        let campaign = deploy_campaign(&emulator, &stem, &group, case).await;

        // TWO filters in one group: the one this case deletes, and a sibling that must be
        // untouched by it.
        let deleted_name = format!("{stem}-deleted");
        let deleted = create_filter(&emulator, &deleted_name, &group, row.expression, case).await;
        let kept = create_filter(
            &emulator,
            &format!("{stem}-kept"),
            &group,
            row.expression,
            case,
        )
        .await;

        // Both filters are applied by the inference plane before the delete, so what the
        // delete changes is observable rather than assumed.
        for filter in [&deleted, &kept] {
            let (status, answered) = recommendations(&emulator, &campaign, Some(filter)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the inference plane to apply {filter}, got {status} \
                 {answered:?}"
            );
        }

        // THE DELETE: 200 with an empty body, so a caller's delete-then-wait loop breaks on
        // its first attempt.
        let (status, answered) = emulator
            .call("DeleteFilter", json!({"filterArn": deleted.clone()}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteFilter to answer 200, got {status} {answered:?}"
        );
        assert!(
            answered.is_null() || answered == json!({}),
            "case {case:?}: expected DeleteFilter to answer an empty body, got {answered:?}"
        );

        // The control plane no longer holds it: the describe and a repeated delete are both
        // refused as absent, with the ARN the request named as the sentence's one variable
        // part.
        for operation in ["DescribeFilter", "DeleteFilter"] {
            assert_absent(
                &emulator,
                operation,
                json!({"filterArn": deleted.clone()}),
                &filter_not_found_message(&deleted),
                case,
            )
            .await;
        }

        // And neither does the inference plane: a recommendation naming it is refused
        // exactly as one naming a filter that was never created, while the sibling filter
        // keeps being applied.
        let (status, answered) = recommendations(&emulator, &campaign, Some(&deleted)).await;
        assert!(
            status >= 400,
            "case {case:?}: expected the inference plane to refuse the deleted filter, got \
             {status} {answered:?}"
        );
        let (status, answered) = recommendations(&emulator, &campaign, Some(&kept)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {kept} to keep being applied, got {status} {answered:?}"
        );
        let described = ok(
            &emulator,
            "DescribeFilter",
            json!({"filterArn": kept.clone()}),
            case,
        )
        .await;
        assert_eq!(
            described["filter"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the filter the request did not name to survive, got \
             {described:?}"
        );

        // The name the deleted filter's ARN was minted from is free: a re-create under it
        // mints the same ARN and the read that follows serves the NEW filter's expression,
        // so nothing of the deleted one is left behind.
        let replacement_expression = r#"EXCLUDE ItemID WHERE Items.GENRE IN ("Horror")"#;
        let replacement = create_filter(
            &emulator,
            &deleted_name,
            &group,
            replacement_expression,
            case,
        )
        .await;
        assert_eq!(
            replacement, deleted,
            "case {case:?}: expected the re-created filter to carry the freed ARN"
        );
        let described = ok(
            &emulator,
            "DescribeFilter",
            json!({"filterArn": replacement.clone()}),
            case,
        )
        .await;
        assert_eq!(
            described["filter"]["filterExpression"].as_str(),
            Some(replacement_expression),
            "case {case:?}: expected the re-created filter's own expression, got {described:?}"
        );
    }
}

/// RULE: a `filterArn` that resolves to no filter this service holds is refused as a missing
/// filter, in the filter wording, whatever makes it resolve to nothing — and the refusal is
/// the same from the read and from the delete.
#[tokio::test]
async fn an_arn_that_resolves_to_no_filter_reads_the_filter_wording() {
    let emulator = Emulator::new();
    let case = "a filter that was created";
    let group = create_group_with_records(&emulator, "absent", case).await;
    let created = create_filter(
        &emulator,
        "absent-filter",
        &group,
        r#"EXCLUDE ItemID WHERE Items.GENRE IN ("Comedy")"#,
        case,
    )
    .await;
    ok(
        &emulator,
        "DeleteFilter",
        json!({"filterArn": created.clone()}),
        case,
    )
    .await;

    // The rows differ along WHY the ARN names no filter: one this service has just removed,
    // one nothing ever created, one in another region and account, one whose name carries
    // every permitted character class, and one naming another resource kind of this very
    // service.
    let rows = [
        ("a filter this service has already deleted", created),
        ("a filter nothing ever created", arn("filter/never-created")),
        (
            "a filter in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:filter/elsewhere".to_string(),
        ),
        (
            "a filter with dashes, digits and underscores",
            arn("filter/Absent-9_filt"),
        ),
        ("the ARN of a dataset group rather than a filter", group),
    ];
    for (case, absent) in rows {
        let expected = filter_not_found_message(&absent);
        for operation in ["DescribeFilter", "DeleteFilter"] {
            assert_absent(
                &emulator,
                operation,
                json!({"filterArn": absent.clone()}),
                &expected,
                case,
            )
            .await;
        }
    }
}

/// RULE: a `CreateCampaign` whose `solutionVersionArn` resolves to nothing names the kind of
/// resource whose lookup failed — the SOLUTION the ARN names when this service holds no such
/// solution, and the version itself (Arn-generically) only when the solution IS held and
/// never minted that version.
#[tokio::test]
async fn a_campaign_naming_no_solution_version_names_the_resource_that_is_missing() {
    let emulator = Emulator::new();
    let case = "a solution and a version that exist";
    let group = create_group_with_records(&emulator, "campaign", case).await;
    let solution = text(
        &ok(
            &emulator,
            "CreateSolution",
            json!({
                "name": "campaign-solution",
                "datasetGroupArn": group,
                "recipeArn": RECIPE,
            }),
            case,
        )
        .await,
        "solutionArn",
        case,
    );
    let version = text(
        &ok(
            &emulator,
            "CreateSolutionVersion",
            json!({"solutionArn": solution.clone()}),
            case,
        )
        .await,
        "solutionVersionArn",
        case,
    );

    // The rows differ along what the rule generalises over: whether the ARN's SOLUTION is
    // one this service holds, whether the ARN carries a version segment at all, the shape of
    // the name, and the region and account the ARN is scoped to.
    let rows: &[(&str, String, String)] = &[
        (
            "a version of a solution that was never created",
            arn("solution/absent-solution/00000001"),
            solution_not_found_message(&arn("solution/absent-solution/00000001")),
        ),
        (
            "a version of a solution in another region and account",
            "arn:aws:personalize:eu-west-1:210987654321:solution/elsewhere/00000001".to_string(),
            solution_not_found_message(
                "arn:aws:personalize:eu-west-1:210987654321:solution/elsewhere/00000001",
            ),
        ),
        (
            "a solution that was never created, carrying no version segment",
            arn("solution/absent-solution"),
            solution_not_found_message(&arn("solution/absent-solution")),
        ),
        (
            "a version id the existing solution never minted",
            format!("{solution}/0000002a"),
            solution_version_not_found_message(&format!("{solution}/0000002a")),
        ),
        (
            "the existing solution's own ARN, which names no version of it",
            solution.clone(),
            solution_version_not_found_message(&solution),
        ),
    ];

    for (index, (case, absent, expected)) in rows.iter().enumerate() {
        assert_absent(
            &emulator,
            "CreateCampaign",
            json!({"name": format!("needs-a-version-{index}"), "solutionVersionArn": absent}),
            expected,
            case,
        )
        .await;
    }

    // The version that EXISTS is deployed, so the wording above belongs to the lookup that
    // found nothing rather than to every solution-version reference.
    let case = "the version that exists";
    let campaign = text(
        &ok(
            &emulator,
            "CreateCampaign",
            json!({"name": "deploys-a-version", "solutionVersionArn": version}),
            case,
        )
        .await,
        "campaignArn",
        case,
    );
    let described = ok(
        &emulator,
        "DescribeCampaign",
        json!({"campaignArn": campaign}),
        case,
    )
    .await;
    assert_eq!(
        described["campaign"]["solutionVersionArn"].as_str(),
        Some(version.as_str()),
        "case {case:?}: expected the campaign to report the version it deploys, got {described:?}"
    );
}

/// `CreateFilter` with `expression` in `group`, returning the `filterArn` it minted.
async fn create_filter(
    emulator: &Emulator,
    name: &str,
    group: &str,
    expression: &str,
    case: &str,
) -> String {
    let created = ok(
        emulator,
        "CreateFilter",
        json!({
            "name": name,
            "datasetGroupArn": group,
            "filterExpression": expression,
        }),
        case,
    )
    .await;
    text(&created, "filterArn", case)
}

/// One `GetRecommendations` on the inference plane, optionally applying `filter`.
async fn recommendations(
    emulator: &Emulator,
    campaign: &str,
    filter: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({"campaignArn": campaign, "userId": "user-1", "numResults": 3});
    if let Some(filter) = filter {
        body["filterArn"] = json!(filter);
    }
    emulator
        .plane("personalize-runtime", RECOMMENDATIONS, body)
        .await
}

/// Train a solution on `group` and deploy it, returning the campaign's ARN — so a filter can
/// be applied by the inference plane that serves it.
async fn deploy_campaign(emulator: &Emulator, stem: &str, group: &str, case: &str) -> String {
    let solution = text(
        &ok(
            emulator,
            "CreateSolution",
            json!({
                "name": format!("{stem}-solution"),
                "datasetGroupArn": group,
                "recipeArn": RECIPE,
            }),
            case,
        )
        .await,
        "solutionArn",
        case,
    );
    let version = text(
        &ok(
            emulator,
            "CreateSolutionVersion",
            json!({"solutionArn": solution}),
            case,
        )
        .await,
        "solutionVersionArn",
        case,
    );
    text(
        &ok(
            emulator,
            "CreateCampaign",
            json!({"name": format!("{stem}-campaign"), "solutionVersionArn": version}),
            case,
        )
        .await,
        "campaignArn",
        case,
    )
}

/// Create a dataset group HOLDING RECORDS and return its ARN.
///
/// A filter selects what a recommendation drawn from the group's records may return, so a
/// group nothing has been loaded into takes no filter at all ([`super::holds_records`]): the
/// records arrive here the way a group with no object storage can take them — an Interactions
/// dataset and an event tracker, with a handful of interactions streamed in through it.
async fn create_group_with_records(emulator: &Emulator, stem: &str, case: &str) -> String {
    let group = text(
        &ok(
            emulator,
            "CreateDatasetGroup",
            json!({"name": format!("{stem}-group")}),
            case,
        )
        .await,
        "datasetGroupArn",
        case,
    );
    let schema = text(
        &ok(
            emulator,
            "CreateSchema",
            json!({"name": format!("{stem}-schema"), "schema": INTERACTIONS_SCHEMA}),
            case,
        )
        .await,
        "schemaArn",
        case,
    );
    ok(
        emulator,
        "CreateDataset",
        json!({
            "name": format!("{stem}-interactions"),
            "datasetGroupArn": group,
            "datasetType": "Interactions",
            "schemaArn": schema,
        }),
        case,
    )
    .await;
    let tracking_id = text(
        &ok(
            emulator,
            "CreateEventTracker",
            json!({"name": format!("{stem}-tracker"), "datasetGroupArn": group}),
            case,
        )
        .await,
        "trackingId",
        case,
    );
    for (user, item) in [
        ("user-1", "item-1"),
        ("user-1", "item-2"),
        ("user-2", "item-2"),
        ("user-2", "item-3"),
    ] {
        let (status, answered) = emulator
            .plane(
                "personalize-events",
                "/events",
                json!({
                    "trackingId": tracking_id,
                    "sessionId": format!("session-{user}"),
                    "userId": user,
                    "eventList": [{
                        "eventType": "click",
                        "sentAt": 1_764_000_000.0,
                        "itemId": item,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutEvents to answer 200, got {status} {answered:?}"
        );
    }
    group
}
