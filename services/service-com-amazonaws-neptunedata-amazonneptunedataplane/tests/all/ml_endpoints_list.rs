// SPDX-License-Identifier: CC0-1.0

//! The neptunedata inference-endpoint list, end to end over HTTP.
//!
//! RULE: `ListMLEndpoints` reports the ids of the inference endpoints this engine's ML
//! registry HOLDS — newest first, ties broken by endpoint id so the order is total,
//! whether an endpoint is still being provisioned or already serving — at most `maxItems`
//! of them (the member's documented default when the request names none), and it changes
//! nothing a later caller sees. A job id another ML registry holds is not an endpoint id,
//! and an engine that holds no inference endpoint lists none. Enumerating the endpoints
//! needs the IAM role that gives Neptune access to SageMaker and Amazon S3, and that role
//! is one the CLUSTER holds: a cluster with no Neptune ML role associated with it can load
//! no credentials for the read, and neither can a request naming a well-formed role ARN the
//! cluster is not associated with, so both are refused with Neptune's fixed credential-load
//! sentence; a value that is no IAM role ARN at all is refused as an invalid parameter.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes. The
//! registry is either seeded the way `CreateMLEndpoint` writes a record or filled by that
//! operation itself over HTTP, which is the only place these ids can come from.
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_neptunedata_amazonneptunedataplane::state::{
    ml_endpoint_arn, ml_endpoint_config_arn, ComAmazonawsNeptunedataAmazonneptunedataplaneState,
    MlEndpointRecord, DEFAULT_ML_INSTANCE_COUNT, DEFAULT_ML_INSTANCE_TYPE,
    DEFAULT_ML_LIST_MAX_ITEMS, ML_CREDENTIALS_UNAVAILABLE_MESSAGE, ML_ENDPOINT_PROVISIONING,
    ML_NEPTUNE_IAM_ROLE_MEMBER,
};

use crate::ml_job_list_harness::{
    emulator, provision_cluster_holding, seed, Answer, Emulator, Job, JobRegistry,
    MAX_ITEMS_BOUNDS, NEPTUNE_ROLE_ARN, REGION, SIGNED_FOR_NEPTUNE_DB,
};

/// A second role the cluster holds, written under an IAM path: what a role ARN looks like
/// does not decide whether the cluster holds it.
const ROLE_UNDER_A_PATH: &str = "arn:aws:iam::000000000001:role/service-role/NeptuneMLRole";

/// The emulator every SERVED case drives: this service over one engine, answering for a
/// cluster the control plane recorded with both Neptune ML roles associated with it.
fn emulator_for_a_cluster_holding_its_ml_role() -> Emulator {
    let emulator = emulator();
    provision_cluster_holding(&emulator.engine, &[NEPTUNE_ROLE_ARN, ROLE_UNDER_A_PATH]);
    emulator
}

/// The route this list answers on.
/// Source: smithy_query(query="operation", operation="ListMLEndpoints") — GET
/// /ml/endpoints.
const ROUTE: &str = "/ml/endpoints";

/// The job whose model every seeded endpoint serves: an endpoint points at a model a
/// completed job produced, so a seeded record carries that job's id the way a create does.
const SOURCE_JOB_ID: &str = "training-00000000-0000-4000-8000-000000000001";

/// Call the list with `params` appended to the role every served request has to name —
/// listing the endpoints reaches SageMaker, which Neptune does through that role.
async fn list_endpoints(
    router: &smithy_server_runtime::MultiServiceRouter,
    params: &str,
) -> Answer {
    let query = if params.is_empty() {
        format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}")
    } else {
        format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}&{params}")
    };
    list_endpoints_raw(router, &query).await
}

/// Call the list with exactly `query`, so a case can leave the role out or spell it itself.
async fn list_endpoints_raw(
    router: &smithy_server_runtime::MultiServiceRouter,
    query: &str,
) -> Answer {
    crate::ml_job_list_harness::list_jobs(router, ROUTE, query).await
}

/// One inference endpoint the registry holds: its id, how long before "now" it was created,
/// and whether the provisioning span it started has already passed.
#[derive(Debug, Clone, Copy)]
struct Endpoint {
    id: &'static str,
    created_secs_ago: u64,
    in_service: bool,
}

/// The seeded rows. They differ along everything the rule generalises over: WHEN each
/// endpoint was created — two of them in the SAME instant, so the order has to be total
/// rather than whatever the registry happens to iterate — and whether each is still being
/// provisioned or already serving. There are MORE rows than the member's documented
/// default, so a request that names no `maxItems` is answered a page rather than
/// everything.
const ENDPOINTS: [Endpoint; 12] = [
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000001",
        created_secs_ago: 10,
        in_service: false,
    },
    // Created in the same instant as the row above, and listed after it because the
    // endpoint id breaks the tie.
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000002",
        created_secs_ago: 10,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000003",
        created_secs_ago: 20,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000004",
        created_secs_ago: 30,
        in_service: false,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000005",
        created_secs_ago: 40,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000006",
        created_secs_ago: 50,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000007",
        created_secs_ago: 60,
        in_service: false,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000008",
        created_secs_ago: 70,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000009",
        created_secs_ago: 80,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000010",
        created_secs_ago: 90,
        in_service: true,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000011",
        created_secs_ago: 100,
        in_service: false,
    },
    Endpoint {
        id: "endpoint-00000000-0000-4000-8000-000000000012",
        created_secs_ago: 110,
        in_service: true,
    },
];

/// Put `endpoints` in the endpoint registry, the way `CreateMLEndpoint` writes a record:
/// created `created_secs_ago` before this instant, each with its own ARNs and the job whose
/// model it serves.
fn seed_endpoints(engine: &engine::InMemoryEngine, endpoints: &[Endpoint]) {
    let now = SystemTime::now();
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let mut store = state.lock();
    for endpoint in endpoints {
        let created_at = now - Duration::from_secs(endpoint.created_secs_ago);
        let in_service_at = if endpoint.in_service {
            created_at + ML_ENDPOINT_PROVISIONING
        } else {
            // Still being provisioned: the span the create started falls due well after
            // every case in this suite has read the list.
            now + ML_ENDPOINT_PROVISIONING
        };
        store.ml.endpoints.insert(
            endpoint.id.to_string(),
            MlEndpointRecord {
                id: endpoint.id.to_string(),
                arn: ml_endpoint_arn(REGION, endpoint.id),
                config_arn: ml_endpoint_config_arn(REGION, endpoint.id),
                source_job_id: SOURCE_JOB_ID.to_string(),
                created_at,
                in_service_at,
                instance_type: DEFAULT_ML_INSTANCE_TYPE.to_string(),
                instance_count: DEFAULT_ML_INSTANCE_COUNT,
                model_name: None,
            },
        );
    }
}

/// The seeded ids in the order the list must report them: newest first, ties broken by
/// endpoint id.
fn newest_first(endpoints: &[Endpoint]) -> Vec<&'static str> {
    let mut listed: Vec<&Endpoint> = endpoints.iter().collect();
    listed.sort_by_key(|endpoint| (endpoint.created_secs_ago, endpoint.id));
    listed.into_iter().map(|endpoint| endpoint.id).collect()
}

/// A completed model-training job this engine holds, which an endpoint can serve the model
/// of — and whose id this list must never report, because a job is not an endpoint.
const TRAINING_JOBS: [Job; 2] = [
    Job {
        id: SOURCE_JOB_ID,
        created_secs_ago: 200,
        status: "Completed",
    },
    Job {
        id: "training-00000000-0000-4000-8000-000000000002",
        created_secs_ago: 200,
        status: "Completed",
    },
];

/// Seed [`ENDPOINTS`] plus the jobs the endpoints serve the models of.
fn seed_registries(engine: &engine::InMemoryEngine) {
    seed(engine, JobRegistry::ModelTraining, &TRAINING_JOBS);
    seed_endpoints(engine, &ENDPOINTS);
}

/// Call one route with a JSON body, the way a client creating an endpoint does.
async fn post(
    router: &smithy_server_runtime::MultiServiceRouter,
    uri: &str,
    body: Value,
) -> Answer {
    let payload = body.to_string();
    let request = ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", "neptune-db.us-east-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_NEPTUNE_DB)
        .header("content-type", "application/json")
        .body(::bytes::Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    Answer {
        status,
        body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    }
}

#[tokio::test]
async fn an_engine_holding_no_inference_endpoint_lists_none() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    // Jobs are held, endpoints are not: a job is not an endpoint, so this list is empty.
    seed(&engine, JobRegistry::ModelTraining, &TRAINING_JOBS);

    let answer = list_endpoints(&router, "").await;
    assert_eq!(
        answer.status, 200,
        "case empty registry: expected 200, got {} with body {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.listed_ids(),
        Vec::<String>::new(),
        "case empty registry: expected no ids, got {:?}",
        answer.body
    );
}

#[tokio::test]
async fn the_list_reports_the_endpoints_the_registry_holds_newest_first() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    seed_registries(&engine);

    let ordered = newest_first(&ENDPOINTS);
    let default_page: Vec<&str> = ordered
        .iter()
        .take(usize::try_from(DEFAULT_ML_LIST_MAX_ITEMS).unwrap_or(0))
        .copied()
        .collect();

    // The rows: how the request spells itself, and the ids that must come back. A request
    // naming no `maxItems` is answered the documented default; a page as large as the
    // registry is answered the whole of it; and the role the request names decides nothing
    // about which endpoints this engine holds, so a role written under a path is answered
    // the same page as one at the account root.
    let whole_query = format!("maxItems={}", ENDPOINTS.len());
    let cases: [(&str, Vec<&str>); 2] = [
        ("", default_page.clone()),
        (whole_query.as_str(), ordered.clone()),
    ];

    for (params, expected) in cases {
        let answer = list_endpoints(&router, params).await;
        assert_eq!(
            answer.status, 200,
            "case {params:?}: expected 200, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.listed_ids(),
            expected,
            "case {params:?}: expected {expected:?}, got {:?}",
            answer.body
        );
    }

    // The same page for a role ARN written under an IAM path, which the cluster holds as
    // well: the role is the credential Neptune reaches SageMaker through, not a filter on
    // the endpoints.
    let under_a_path =
        list_endpoints_raw(&router, &format!("?neptuneIamRoleArn={ROLE_UNDER_A_PATH}")).await;
    assert_eq!(
        under_a_path.listed_ids(),
        default_page,
        "case \"a role under an IAM path\": expected {default_page:?}, got {:?}",
        under_a_path.body
    );

    // Whether an endpoint is still being provisioned or already serving, the registry
    // holds it, so the list reports it.
    let listed = list_endpoints(&router, &format!("maxItems={}", ENDPOINTS.len()))
        .await
        .listed_ids();
    for endpoint in &ENDPOINTS {
        assert!(
            listed.contains(&endpoint.id.to_string()),
            "case {:?}: an endpoint the registry holds must be listed (in service: {}), got \
             {listed:?}",
            endpoint.id,
            endpoint.in_service
        );
    }

    // A job id another ML registry holds is not an endpoint id: this list reports the
    // endpoint registry.
    for job in &TRAINING_JOBS {
        assert!(
            !listed.contains(&job.id.to_string()),
            "case {:?}: a model-training job is not an inference endpoint, got {listed:?}",
            job.id
        );
    }
}

#[tokio::test]
async fn max_items_takes_the_newest_endpoints_and_is_bounded_by_the_published_range() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    seed_registries(&engine);

    let ordered = newest_first(&ENDPOINTS);
    let (min_items, max_items) = MAX_ITEMS_BOUNDS;

    // Inside the published range the answer is the first `maxItems` ids of the same order,
    // so the newest endpoints are the ones a bounded request sees. Both published bounds
    // are among the rows, 2 and 3 straddle the two endpoints created in the same instant so
    // the tie-break decides which of them a bounded request sees, and the top bound is far
    // past the rows, so a page larger than the registry is the whole registry.
    for items in [min_items, 2, 3, DEFAULT_ML_LIST_MAX_ITEMS, max_items] {
        let answer = list_endpoints(&router, &format!("maxItems={items}")).await;
        assert_eq!(
            answer.status, 200,
            "case maxItems={items}: expected 200, got {} with body {:?}",
            answer.status, answer.body
        );
        let wanted: Vec<&str> = ordered
            .iter()
            .take(usize::try_from(items).unwrap_or(0))
            .copied()
            .collect();
        assert_eq!(
            answer.listed_ids(),
            wanted,
            "case maxItems={items}: expected {wanted:?}, got {:?}",
            answer.body
        );
    }

    // One past each published bound is outside the range the member publishes, so the
    // request is refused rather than served a guess: the request walk refuses the value the
    // modelled target shape excludes, and the handler refuses the one past the published
    // maximum, naming the member and the bound it missed so the caller can fix the request
    // from the message.
    for (items, expected_code) in [
        (min_items - 1, "ValidationException"),
        (max_items + 1, "InvalidParameterException"),
    ] {
        let answer = list_endpoints(&router, &format!("maxItems={items}")).await;
        assert_eq!(
            answer.status, 400,
            "case maxItems={items}: a value outside {min_items}..={max_items} must be \
             refused, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            expected_code,
            "case maxItems={items}: expected {expected_code}, got {:?}",
            answer.body
        );
        if expected_code == "InvalidParameterException" {
            assert!(
                answer.message().contains("maxItems")
                    && answer.message().contains(&max_items.to_string()),
                "case maxItems={items}: the refusal must name the member and the bound \
                 {max_items}, got {:?}",
                answer.message()
            );
        }
    }

    // The refusals left the registry exactly as it was.
    let after = list_endpoints(&router, &format!("maxItems={}", ENDPOINTS.len())).await;
    assert_eq!(
        after.listed_ids(),
        ordered,
        "a refused maxItems must not change the endpoints the list reports, got {:?}",
        after.body
    );
}

/// `neptuneIamRoleArn` values that name no IAM role at all. The rows differ along HOW the
/// value misses: no ARN at all, an ARN of another service, and an IAM resource that is not
/// a role.
const ROLE_ARNS_THAT_NAME_NO_ROLE: &[&str] = &[
    "not-an-arn-at-all",
    "arn:aws:sagemaker:us-east-1:000000000001:endpoint/an-endpoint",
    "arn:aws:iam::000000000001:user/NeptuneMLUser",
    // An empty value: the member is there and names no role.
    "",
];

#[tokio::test]
async fn a_role_arn_that_names_no_iam_role_is_refused() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    seed_registries(&engine);

    for role_arn in ROLE_ARNS_THAT_NAME_NO_ROLE {
        let answer = list_endpoints_raw(&router, &format!("?neptuneIamRoleArn={role_arn}")).await;
        assert_eq!(
            answer.status, 400,
            "case {role_arn:?}: a value that names no IAM role must be refused, got {} with \
             body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "InvalidParameterException",
            "case {role_arn:?}: expected InvalidParameterException, got {:?}",
            answer.body
        );
    }

    // And the role Neptune really can use is served the page, so the refusal is about the
    // value rather than about the member being there.
    let served =
        list_endpoints_raw(&router, &format!("?neptuneIamRoleArn={NEPTUNE_ROLE_ARN}")).await;
    assert_eq!(
        served.status, 200,
        "case {NEPTUNE_ROLE_ARN:?}: an IAM role ARN is served the page, got {} with body {:?}",
        served.status, served.body
    );
}

/// The requests a cluster with NO Neptune ML role associated with it cannot load
/// credentials for. The rows differ along what the request carries — nothing, a page at each
/// published bound, and a well-formed role ARN of its own — so the refusal depends on the
/// cluster rather than on the shape of the request.
const NO_CREDENTIALS_TO_LOAD: &[(&str, &str)] = &[
    ("no parameters at all", ""),
    ("a page at the published maximum", "?maxItems=1024"),
    ("a page of one", "?maxItems=1"),
    (
        "a well-formed role ARN the cluster does not hold",
        "?neptuneIamRoleArn=arn:aws:iam::000000000001:role/NobodyAssociatedThis",
    ),
    (
        "a role under an IAM path the cluster does not hold",
        "?maxItems=1024&neptuneIamRoleArn=arn:aws:iam::000000000001:role/service-role/Unassociated",
    ),
];

#[tokio::test]
async fn a_cluster_holding_no_ml_role_can_load_no_credentials_for_the_read() {
    let Emulator { router, engine } = emulator();
    // The cluster this plane answers for exists and has NO IAM role associated with it.
    provision_cluster_holding(&engine, &[]);
    seed_registries(&engine);

    for (case, query) in NO_CREDENTIALS_TO_LOAD {
        let answer = list_endpoints_raw(&router, query).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a cluster holding no ML role can load no credentials for this \
             read, got {} with body {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "MissingParameterException",
            "case {case:?}: expected MissingParameterException, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            ML_CREDENTIALS_UNAVAILABLE_MESSAGE,
            "case {case:?}: expected {ML_CREDENTIALS_UNAVAILABLE_MESSAGE:?}, got {:?}",
            answer.message()
        );
        assert!(
            !answer.message().contains(ML_NEPTUNE_IAM_ROLE_MEMBER),
            "case {case:?}: the refusal states the credential source, not a member of the \
             request, got {:?}",
            answer.message()
        );
    }

    // A page above the published ceiling is still the page refusal: the page is checked
    // before the credentials the read would need are loaded.
    let (_, max_items) = MAX_ITEMS_BOUNDS;
    let above_the_ceiling =
        list_endpoints_raw(&router, &format!("?maxItems={}", max_items + 1)).await;
    assert_eq!(
        above_the_ceiling.error_code(),
        "InvalidParameterException",
        "case \"a page above the ceiling on a cluster holding no role\": expected the page \
         refusal, got {:?}",
        above_the_ceiling.body
    );

    // Associating a role with the cluster is what makes the read serveable — the request is
    // unchanged, so the refusal was about the cluster's state and nothing else.
    provision_cluster_holding(&engine, &[NEPTUNE_ROLE_ARN]);
    let served = list_endpoints_raw(&router, "?maxItems=1024").await;
    assert_eq!(
        served.status, 200,
        "case \"the same request once the cluster holds a role\": expected 200, got {} with \
         body {:?}",
        served.status, served.body
    );
    assert_eq!(
        served.listed_ids(),
        newest_first(&ENDPOINTS),
        "case \"the same request once the cluster holds a role\": expected the endpoints the \
         registry holds, got {:?}",
        served.body
    );

    // And a request that names no role at all is served from the role the cluster holds:
    // the role "must be listed in your DB cluster parameter group", so that is where the
    // credentials come from when the caller names none.
    let no_role_named = list_endpoints_raw(&router, "").await;
    assert_eq!(
        no_role_named.status, 200,
        "case \"no role named, on a cluster that holds one\": expected 200, got {} with body \
         {:?}",
        no_role_named.status, no_role_named.body
    );
}

/// One endpoint a create mints over a job this engine holds. The rows differ along whether
/// the request names an id of its own or leaves the service to autogenerate a timestamped
/// one.
const CREATES: &[(&str, Option<&str>)] = &[
    ("an endpoint the request names", Some("endpoint-named-by-the-request")),
    ("an endpoint whose id the service autogenerates", None),
];

#[tokio::test]
async fn an_endpoint_a_create_minted_is_listed_and_read_back() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    seed(&engine, JobRegistry::ModelTraining, &TRAINING_JOBS);

    let mut minted: Vec<String> = Vec::new();
    for (case, named_id) in CREATES {
        let mut body = json!({ "mlModelTrainingJobId": SOURCE_JOB_ID });
        if let Some(id) = named_id {
            body["id"] = json!(id);
        }
        let created = post(&router, ROUTE, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} with body {:?}",
            created.status, created.body
        );
        let id = created.body["id"].as_str().unwrap_or_default().to_string();
        assert!(
            !id.is_empty(),
            "case {case:?}: a created endpoint carries its id, got {:?}",
            created.body
        );
        minted.push(id);
    }

    // The list reports exactly the endpoints the creates minted, and nothing else.
    let listed = list_endpoints(&router, "").await;
    assert_eq!(
        listed.status, 200,
        "the list must be served, got {} with body {:?}",
        listed.status, listed.body
    );
    let mut reported = listed.listed_ids();
    reported.sort();
    let mut expected = minted.clone();
    expected.sort();
    assert_eq!(
        reported, expected,
        "the list reports the endpoints the creates minted, expected {expected:?}, got {:?}",
        listed.body
    );

    // ROUND TRIP: every listed id reads back as the endpoint the create made.
    for id in &minted {
        let read =
            crate::ml_job_list_harness::list_jobs(&router, &format!("{ROUTE}/{id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {id:?}: a listed endpoint must be readable, got {} with body {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body["id"].as_str(),
            Some(id.as_str()),
            "case {id:?}: the read reports the endpoint that was asked about, got {:?}",
            read.body
        );
    }
}

#[tokio::test]
async fn listing_the_endpoints_changes_nothing_a_later_caller_sees() {
    let Emulator { router, engine } = emulator_for_a_cluster_holding_its_ml_role();
    seed_registries(&engine);

    let whole = format!("maxItems={}", ENDPOINTS.len());
    let first = list_endpoints(&router, &whole).await;
    // Narrower reads in between must not consume, reorder or retire anything.
    let _ = list_endpoints(&router, "maxItems=1").await;
    let _ = list_endpoints(&router, "").await;
    let again = list_endpoints(&router, &whole).await;

    assert_eq!(
        again.listed_ids(),
        first.listed_ids(),
        "a read must not change what a later caller sees: {:?} then {:?}",
        first.body,
        again.body
    );

    // And the registry itself still holds every seeded endpoint, pointing at the job it was
    // seeded for: a read reports the endpoints, it does not move them on.
    let state = engine.state::<ComAmazonawsNeptunedataAmazonneptunedataplaneState>();
    let store = state.lock();
    for endpoint in &ENDPOINTS {
        let held = store.ml.endpoints.get(endpoint.id).unwrap_or_else(|| {
            panic!("case {:?}: the seeded endpoint must still be held", endpoint.id)
        });
        assert_eq!(
            held.source_job_id, SOURCE_JOB_ID,
            "case {:?}: expected the endpoint to still serve {SOURCE_JOB_ID}, got {:?}",
            endpoint.id, held.source_job_id
        );
    }
}
