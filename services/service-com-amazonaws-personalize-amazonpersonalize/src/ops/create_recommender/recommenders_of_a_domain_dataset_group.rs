// SPDX-License-Identifier: CC0-1.0

//! What `CreateRecommender` takes, what it persists, and what it deploys.
//!
//! RULE: a recommender is created for a Domain dataset group from a recipe that is a use
//! case OF THAT GROUP'S DOMAIN, over records the group actually holds — so a request naming
//! a Custom dataset group, a recipe that is no Domain use case, a use case of the other
//! domain, or a group nothing has been loaded into is refused and persists nothing, while
//! one that satisfies all four is stored under an ARN minted from its name, reported by
//! `DescribeRecommender`, and registered with the inference plane that serves
//! `GetRecommendations` against it.
//!
//! The suite seeds the dataset groups, their interactions and the import that loaded them
//! DIRECTLY and drives every call through the production router, so each case asserts the
//! handlers' answer to a wire request over records nothing in the request invented.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state::pipeline::DatasetImportJobRecord;
use crate::state::recommenders::{
    custom_dataset_group_message, not_a_use_case_message, recipe_of_another_domain_message,
    recommender_arn,
};
use crate::state::{service_state, DatasetGroupRecord, DatasetRecord, STATUS_ACTIVE};
use ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::state as runtime;

/// The region every seeded resource and every request's credential scope names.
const REGION: &str = "us-east-1";

/// The instant the seeded records were created at.
fn seeded_at() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// A seeded dataset group's ARN.
fn group_arn(name: &str) -> String {
    crate::state::dataset_group_arn(REGION, name)
}

/// The item ids the seeded interactions of every group mention, most popular first: the
/// catalog a recommender fitted to one of those groups recommends from.
const SEEDED_ITEMS: &[&str] = &["item-1", "item-2", "item-3"];

/// One seeded Domain (or Custom) dataset group, with an Interactions dataset holding the
/// rows an import job loaded into it.
///
/// `imported` says whether that import ever COMPLETED: a group whose dataset holds no
/// imported rows and no completed job holds no records at all, which is the precondition
/// one of the cases below is about.
fn seed_group(
    state: &mut crate::state::ComAmazonawsPersonalizeAmazonpersonalizeState,
    name: &str,
    domain: Option<&str>,
    imported: bool,
) {
    let created_at = seeded_at();
    let arn = group_arn(name);
    state.dataset_groups.insert(
        arn.clone(),
        DatasetGroupRecord {
            name: name.to_string(),
            dataset_group_arn: arn.clone(),
            region: REGION.to_string(),
            role_arn: None,
            kms_key_arn: None,
            domain: domain.map(str::to_string),
            creation_date_time: created_at,
            last_updated_date_time: created_at,
            active_at: created_at,
            tags: Vec::new(),
        },
    );

    let dataset_arn = crate::state::dataset_arn(REGION, name, "Interactions");
    let rows: Vec<BTreeMap<String, String>> = SEEDED_ITEMS
        .iter()
        .enumerate()
        .map(|(index, item)| {
            BTreeMap::from([
                ("user_id".to_string(), format!("user-{index}")),
                ("item_id".to_string(), (*item).to_string()),
                ("timestamp".to_string(), "1700000000".to_string()),
            ])
        })
        .collect();
    state.datasets.insert(
        dataset_arn.clone(),
        DatasetRecord {
            name: format!("{name}-interactions"),
            dataset_arn: dataset_arn.clone(),
            dataset_group_arn: arn,
            dataset_type: "Interactions".to_string(),
            schema_arn: crate::state::schema_arn(REGION, &format!("{name}-schema")),
            tracking_id: None,
            creation_date_time: created_at,
            last_updated_date_time: created_at,
            active_at: created_at,
            tags: Vec::new(),
            imported: if imported { rows.clone() } else { Vec::new() },
            latest_update: None,
        },
    );

    if imported {
        let job_arn =
            crate::state::pipeline::dataset_import_job_arn(REGION, &format!("{name}-import"));
        state.dataset_import_jobs.insert(
            job_arn.clone(),
            DatasetImportJobRecord {
                job_name: format!("{name}-import"),
                dataset_import_job_arn: job_arn,
                dataset_arn,
                data_location: Some(format!("s3://a-bucket/{name}/interactions.csv")),
                role_arn: None,
                import_mode: crate::state::pipeline::DEFAULT_IMPORT_MODE.to_string(),
                publish_attribution_metrics_to_s3: false,
                imported_rows: rows.len(),
                creation_date_time: created_at,
                last_updated_date_time: created_at,
                active_at: created_at,
                failure_reason: None,
                tags: Vec::new(),
            },
        );
    }
}

/// A router over one shared engine — this control plane beside the Amazon Personalize
/// Runtime inference plane, which is what the assembled emulator mounts — with the dataset
/// groups every case below draws on already seeded.
fn seeded_router() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are verified by the emulator, never by a service; this suite is about
    // behaviour, so it signs with a fixed scope and verifies nothing.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );

    {
        let state = service_state(&*engine).expect("the shared engine holds this state");
        let mut state = state.lock();
        seed_group(&mut state, "retail", Some("ECOMMERCE"), true);
        seed_group(&mut state, "studio", Some("VIDEO_ON_DEMAND"), true);
        seed_group(&mut state, "workshop", None, true);
        seed_group(&mut state, "barren", Some("ECOMMERCE"), false);
    }

    (engine, router)
}

/// A SigV4 `Authorization` header whose credential scope names the region every seeded ARN
/// is minted in.
fn sigv4() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/personalize/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// Call one control-plane operation through the production router.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
        .header("authorization", sigv4())
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");
    dispatch(router, request).await
}

/// Call `GetRecommendations` on the inference plane, which is a restJson1 route rather than
/// an `x-amz-target` operation.
async fn recommendations(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    let host = format!("personalize-runtime.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/recommendations"))
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", sigv4())
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the body serializes"),
        ))
        .expect("a well-formed request");
    dispatch(router, request).await
}

/// The status and parsed body of one dispatched request.
async fn dispatch(
    router: &MultiServiceRouter,
    request: http::Request<bytes::Bytes>,
) -> (u16, Value) {
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code of a refusal body.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// What the whole store holds, as text, so a refused create can be shown to have persisted
/// nothing.
fn snapshot(engine: &Arc<engine::InMemoryEngine>) -> String {
    let state = service_state(&**engine).expect("the shared engine holds this state");
    let snapshot = format!("{:?}", *state.lock());
    snapshot
}

/// One accepted create: the group it is created in, the recipe (use case) it is created
/// for, the configuration it asks for, the provisioned minimum the stored recommender must
/// then report, and the request member a `GetRecommendations` against it requires.
struct Accepted {
    case: &'static str,
    name: &'static str,
    group: &'static str,
    recipe: &'static str,
    config: Option<Value>,
    expected_minimum: i64,
    inference_input: Option<(&'static str, &'static str)>,
}

/// A create whose group, recipe and records all line up is stored under the ARN its name
/// mints, reported by `DescribeRecommender`, and served by the inference plane.
///
/// The rows span both domains, use cases requiring each of the three kinds of inference
/// input, and a configuration that is absent, that names only the provisioned minimum and
/// that names other members beside it.
#[tokio::test]
async fn a_create_that_lines_up_is_stored_described_and_served() {
    let (engine, router) = seeded_router();

    let rows = vec![
        Accepted {
            case: "an ECOMMERCE use case needing no personalization input",
            name: "most-viewed",
            group: "retail",
            recipe: "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-views",
            config: None,
            expected_minimum: 1,
            inference_input: None,
        },
        Accepted {
            case: "an ECOMMERCE use case needing a user, with a provisioned minimum",
            name: "recommended_for_you",
            group: "retail",
            recipe: "arn:aws:personalize:::recipe/aws-ecomm-recommended-for-you",
            config: Some(json!({ "minRecommendationRequestsPerSecond": 25 })),
            expected_minimum: 25,
            inference_input: Some(("userId", "user-0")),
        },
        Accepted {
            case: "a VIDEO_ON_DEMAND use case needing an item",
            name: "more-like-x",
            group: "studio",
            recipe: "arn:aws:personalize:::recipe/aws-vod-more-like-x",
            config: Some(json!({ "enableMetadataWithRecommendations": false })),
            expected_minimum: 1,
            inference_input: Some(("itemId", "item-1")),
        },
        Accepted {
            case: "a VIDEO_ON_DEMAND use case needing a user",
            name: "top-picks",
            group: "studio",
            recipe: "arn:aws:personalize:::recipe/aws-vod-top-picks",
            config: Some(json!({
                "minRecommendationRequestsPerSecond": 3,
                "itemExplorationConfig": { "explorationWeight": "0.3" },
            })),
            expected_minimum: 3,
            inference_input: Some(("userId", "user-1")),
        },
    ];

    for row in rows {
        let case = row.case;
        let mut request = json!({
            "name": row.name,
            "datasetGroupArn": group_arn(row.group),
            "recipeArn": row.recipe,
        });
        if let Some(config) = row.config.clone() {
            request["recommenderConfig"] = config;
        }
        let (status, body) = call(&router, "CreateRecommender", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateRecommender to answer 200, got {status} {body:?}"
        );
        let expected_arn = recommender_arn(REGION, row.name);
        let arn = body["recommenderArn"].as_str().unwrap_or_default();
        assert_eq!(
            arn, expected_arn,
            "case {case:?}: expected the ARN minted from the name, got {arn:?}"
        );

        // READ IT BACK: every member the describe reports comes from the stored record.
        let (status, described) =
            call(&router, "DescribeRecommender", json!({ "recommenderArn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeRecommender to answer 200, got {status} \
             {described:?}"
        );
        let recommender = &described["recommender"];
        for (member, expected) in [
            ("recommenderArn", expected_arn.clone()),
            ("name", row.name.to_string()),
            ("datasetGroupArn", group_arn(row.group)),
            ("recipeArn", row.recipe.to_string()),
            ("status", STATUS_ACTIVE.to_string()),
        ] {
            let actual = recommender[member].as_str().unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} {expected:?}, got {actual:?}"
            );
        }
        let minimum = recommender["recommenderConfig"]["minRecommendationRequestsPerSecond"]
            .as_i64()
            .unwrap_or_default();
        assert_eq!(
            minimum, row.expected_minimum,
            "case {case:?}: expected the provisioned minimum {}, got {minimum}",
            row.expected_minimum
        );
        assert!(
            recommender["creationDateTime"].is_number()
                && recommender["lastUpdatedDateTime"].is_number(),
            "case {case:?}: expected the stored instants, got {recommender:?}"
        );
        // Nothing gave this recommender a failure, an update or an evaluation.
        for member in ["failureReason", "latestRecommenderUpdate", "modelMetrics"] {
            assert!(
                recommender.get(member).is_none_or(Value::is_null),
                "case {case:?}: expected no {member} on a freshly created recommender, got \
                 {recommender:?}"
            );
        }

        // DEPLOYED: the inference plane's OWN registry holds it, fitted to the records the
        // seeded group holds and to nothing else.
        let registered =
            runtime::recommender(&*engine, arn).expect("the inference plane holds the recommender");
        let mut registered_items: Vec<String> = registered
            .items
            .iter()
            .map(|item| item.item_id.clone())
            .collect();
        registered_items.sort();
        assert_eq!(
            registered_items,
            SEEDED_ITEMS
                .iter()
                .map(|item| (*item).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the catalog fitted to the group's records, got \
             {registered_items:?}"
        );

        // And it is SERVED: a `GetRecommendations` against the recommender answers from
        // that catalog.
        let mut inference = json!({ "recommenderArn": arn, "numResults": 2 });
        if let Some((member, value)) = row.inference_input {
            inference[member] = json!(value);
        }
        let (status, served) = recommendations(&router, inference).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRecommendations to answer 200, got {status} {served:?}"
        );
        let served_items: Vec<String> = served["itemList"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|item| item["itemId"].as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            !served_items.is_empty()
                && served_items
                    .iter()
                    .all(|item| SEEDED_ITEMS.contains(&item.as_str())),
            "case {case:?}: expected recommendations drawn from the fitted catalog, got \
             {served_items:?}"
        );
    }
}

/// The one status an `awsJson1_1` service puts on a client error: the per-shape
/// `@httpError` values the model records are not the numbers the service emits (see the
/// `client_error_status` suite).
const CLIENT_ERROR_STATUS: u16 = 400;

/// One refused create: the request it makes, the error code it must be refused with, and
/// the sentence that refusal carries.
struct Refused {
    case: &'static str,
    request: Value,
    code: &'static str,
    message: String,
}

/// A create whose group, recipe or records do not line up is REFUSED, in the class the
/// model declares for it, and persists nothing.
///
/// The rows span every precondition the operation rests on, and the domain mismatch is
/// asserted in BOTH directions so the rule is the groups' domains rather than one domain's
/// recipes.
#[tokio::test]
async fn a_create_that_does_not_line_up_is_refused_and_persists_nothing() {
    let (engine, router) = seeded_router();

    let vod_recipe = "arn:aws:personalize:::recipe/aws-vod-top-picks";
    let ecomm_recipe = "arn:aws:personalize:::recipe/aws-ecomm-recommended-for-you";
    let custom_recipe = "arn:aws:personalize:::recipe/aws-user-personalization";
    let absent_group = group_arn("not-a-group");
    let unpublished_recipe = "arn:aws:personalize:::recipe/aws-no-such-use-case";

    let rows = vec![
        Refused {
            case: "a dataset group this account does not hold",
            request: json!({
                "name": "absent-group",
                "datasetGroupArn": absent_group.clone(),
                "recipeArn": ecomm_recipe,
            }),
            code: "ResourceNotFoundException",
            message: crate::state::resource_not_found_message(
                crate::state::MissingResource::DatasetGroup,
                &absent_group,
            ),
        },
        Refused {
            case: "a Custom dataset group",
            request: json!({
                "name": "custom-group",
                "datasetGroupArn": group_arn("workshop"),
                "recipeArn": ecomm_recipe,
            }),
            code: "InvalidInputException",
            message: custom_dataset_group_message(&group_arn("workshop")),
        },
        Refused {
            case: "a VIDEO_ON_DEMAND use case in an ECOMMERCE group",
            request: json!({
                "name": "vod-in-ecomm",
                "datasetGroupArn": group_arn("retail"),
                "recipeArn": vod_recipe,
            }),
            code: "InvalidInputException",
            message: recipe_of_another_domain_message(vod_recipe, "VIDEO_ON_DEMAND", "ECOMMERCE"),
        },
        Refused {
            case: "an ECOMMERCE use case in a VIDEO_ON_DEMAND group",
            request: json!({
                "name": "ecomm-in-vod",
                "datasetGroupArn": group_arn("studio"),
                "recipeArn": ecomm_recipe,
            }),
            code: "InvalidInputException",
            message: recipe_of_another_domain_message(ecomm_recipe, "ECOMMERCE", "VIDEO_ON_DEMAND"),
        },
        Refused {
            case: "a recipe a custom solution trains with",
            request: json!({
                "name": "custom-recipe",
                "datasetGroupArn": group_arn("retail"),
                "recipeArn": custom_recipe,
            }),
            code: "InvalidInputException",
            message: not_a_use_case_message(custom_recipe),
        },
        Refused {
            case: "an ARN that names no published recipe",
            request: json!({
                "name": "unpublished-recipe",
                "datasetGroupArn": group_arn("retail"),
                "recipeArn": unpublished_recipe,
            }),
            code: "InvalidInputException",
            message: crate::state::pipeline::unsupported_recipe_message(unpublished_recipe),
        },
        Refused {
            case: "a Domain dataset group nothing has been loaded into",
            request: json!({
                "name": "barren-group",
                "datasetGroupArn": group_arn("barren"),
                "recipeArn": ecomm_recipe,
            }),
            code: "InvalidInputException",
            message: crate::state::GROUP_RECORDS_REQUIRED_MESSAGE.to_string(),
        },
        Refused {
            // The group's own state is settled BEFORE the recipe the deployment asks
            // for: this request gets both wrong, and is refused for the records.
            case: "a group nothing has been loaded into, named with a use case of the other \
                   domain",
            request: json!({
                "name": "barren-group-other-domain",
                "datasetGroupArn": group_arn("barren"),
                "recipeArn": vod_recipe,
            }),
            code: "InvalidInputException",
            message: crate::state::GROUP_RECORDS_REQUIRED_MESSAGE.to_string(),
        },
    ];

    let before = snapshot(&engine);
    for row in rows {
        let case = row.case;
        let (status, body) = call(&router, "CreateRecommender", row.request.clone()).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body:?}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, row.code,
            "case {case:?}: expected {}, got {body:?}",
            row.code
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message, row.message,
            "case {case:?}: expected the service's wording {:?}, got {message:?}",
            row.message
        );
        assert_eq!(
            snapshot(&engine),
            before,
            "case {case:?}: a refused create must leave the store exactly as it found it"
        );
    }
}

/// A second create under a name the account already holds a recommender for is refused as
/// the resource that exists, and leaves the first recommender exactly as it was.
#[tokio::test]
async fn a_name_the_account_already_holds_is_refused() {
    let (engine, router) = seeded_router();
    let request = json!({
        "name": "taken",
        "datasetGroupArn": group_arn("retail"),
        "recipeArn": "arn:aws:personalize:::recipe/aws-ecomm-popular-items-by-views",
    });

    let (status, body) = call(&router, "CreateRecommender", request.clone()).await;
    assert_eq!(
        status, 200,
        "expected the first create to answer 200, got {status} {body:?}"
    );
    let first = snapshot(&engine);

    // The same name again, and the same name for ANOTHER use case of the same group: the
    // ARN is minted from the name, so the name's uniqueness is the ARN's.
    for (case, recipe) in [
        ("the same use case", "aws-ecomm-popular-items-by-views"),
        ("another use case", "aws-ecomm-recommended-for-you"),
    ] {
        let mut repeat = request.clone();
        repeat["recipeArn"] = json!(format!("arn:aws:personalize:::recipe/{recipe}"));
        let (status, body) = call(&router, "CreateRecommender", repeat).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body:?}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ResourceAlreadyExistsException",
            "case {case:?}: expected ResourceAlreadyExistsException, got {body:?}"
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message,
            crate::state::pipeline::already_exists_message("recommender", "taken"),
            "case {case:?}: expected the service's already-exists wording, got {message:?}"
        );
        assert_eq!(
            snapshot(&engine),
            first,
            "case {case:?}: a refused create must leave the stored recommender untouched"
        );
    }
}

/// A describe of an ARN this account holds no recommender for is refused as a missing
/// resource, in the wording every ARN-addressed read of this service words that class
/// with.
#[tokio::test]
async fn a_describe_of_an_absent_recommender_is_refused() {
    let (_engine, router) = seeded_router();

    // The rows differ in HOW the ARN resolves to nothing: a recommender name nothing
    // created, a recommender of another region, and an ARN of another resource kind
    // entirely.
    let rows = [
        ("a name nothing created", recommender_arn(REGION, "absent")),
        (
            "a recommender of another region",
            recommender_arn("eu-west-1", "absent"),
        ),
        ("an ARN of another kind", group_arn("retail")),
    ];

    for (case, arn) in rows {
        let (status, body) =
            call(&router, "DescribeRecommender", json!({ "recommenderArn": arn })).await;
        assert_eq!(
            status, CLIENT_ERROR_STATUS,
            "case {case:?}: expected HTTP {CLIENT_ERROR_STATUS}, got {status} {body:?}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        let message = body["message"].as_str().unwrap_or_default();
        assert_eq!(
            message,
            crate::state::arn_generic_not_found_message(&arn),
            "case {case:?}: expected the service's not-found wording, got {message:?}"
        );
    }
}
