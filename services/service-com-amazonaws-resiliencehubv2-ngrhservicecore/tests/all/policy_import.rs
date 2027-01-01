// SPDX-License-Identifier: CC0-1.0

//! `ImportPolicy`, end to end over HTTP: a V1 resilience policy -> the V2 policy an import
//! writes -> `GetPolicy`.
//!
//! The rule under test: an imported policy is DERIVED — from the V1 policy `v1PolicyArn`
//! names, whose `AZ` and `Region` scenarios carry the RTO/RPO objectives V2 holds as its
//! `multiAz` and `multiRegion` targets (seconds mapped to the minutes that cover them) and
//! whose name the V2 policy is created under, and from the members the request states beside
//! it (`availabilitySlo`, the two disaster recovery approaches, `kmsKeyId`, `tags`) — and it
//! is STORED, under an ARN that names it (`policy/<source name>:<minted id>`) and with the
//! service's record of where it came from as its description, so a later `GetPolicy` of that
//! ARN answers the same projection. Because the imported policy's name comes from the V1
//! policy rather than from the request, importing the same V1 policy twice asks for a policy
//! the account already holds and is refused `ConflictException` on that name, whatever
//! `clientToken` it carries, while a token offered for a DIFFERENT import is refused as two
//! requests wearing one token; a `v1PolicyArn` naming no V1 resiliency policy at all, and an
//! availability SLO the service does not offer, are refused `ValidationException` and write
//! nothing.
//!
//! The V1 half is read from the V1 Resilience Hub service's OWN store, so both services are
//! mounted on ONE shared engine here (as `core/router/src/lib.rs` mounts them) and every V1
//! policy is created through the V1 service's own `CreateResiliencyPolicy` route. They live
//! in this crate's test target rather than the router's, whose one binary links every service
//! crate and has to stay inside the link budget.
//!
//! The suites are TABLES: each row is one input of the class the rule covers (which scenarios
//! the V1 policy states, objectives at a second, at zero and at the longest V1 holds, which
//! approaches the request states, whether this emulator holds a V1 record for the ARN at
//! all), not one recorded request.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehubv2_ngrhservicecore::state::{
    unsupported_availability_slo_target_message, ARN_VALIDATION_MESSAGE, POLICY_RESOURCE,
    POLICY_RESOURCE_TYPE, V1_POLICY_RESOURCE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The modelled routes these suites drive: V2's import and its two policy readers, and the
/// V1 service's own policy create.
const IMPORT_POLICY: &str = "/v2/import-policy";
const GET_POLICY: &str = "/v2/get-policy";
const LIST_POLICIES: &str = "/v2/list-policies";
const CREATE_RESILIENCY_POLICY: &str = "/create-resiliency-policy";

/// The Region these suites sign for.
const REGION: &str = "us-east-1";

/// The account every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// Seconds in a minute, for the rows that state a V1 objective in minutes' worth of seconds.
const SECONDS_PER_MINUTE: i32 = 60;

/// The longest objective the V1 service will hold: thirty days, in seconds. A row at this
/// bound is the largest value an import can ever be handed through the V1 store.
///
/// SOURCE: the V1 service's own `disruption_policy_violation`, which refuses an objective
/// past thirty days.
const MAX_V1_OBJECTIVE_SECONDS: i32 = 30 * 24 * 60 * 60;

/// The V1 disruption types these rows never state themselves, and which the V1 service
/// requires an objective for beside the `AZ` one.
///
/// SOURCE: `smithy_query(query="shape", shape="DisruptionType")` on the V1 model lists
/// `Software | Hardware | AZ | Region`, and the V1 service requires the first three of them.
/// Neither has a V2 target to map into, so no row is about them.
const V1_REQUIRED_SCENARIOS: [&str; 2] = ["Software", "Hardware"];

/// Both Resilience Hub services, mounted on one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_resiliencehub_awsresiliencehub::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_resiliencehubv2_ngrhservicecore::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names the signing name both
/// services share (`resiliencehub`) and [`REGION`]. Signature verification is off for these
/// tests, so the value only has to parse.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTONLY00000000/20260101/{REGION}\
         /resiliencehub/aws4_request, SignedHeaders=host;x-amz-date, \
         Signature=0123456789abcdef"
    )
}

async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("a JSON body serializes"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "emulator.local")
        .header("authorization", authorization())
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    };
    (status, parsed)
}

async fn import_policy(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", IMPORT_POLICY, Some(body)).await
}

async fn get_policy(router: &MultiServiceRouter, policy_arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("{GET_POLICY}?policyArn={policy_arn}"),
        None,
    )
    .await
}

/// How many policies the V2 store holds.
async fn stored_policy_count(router: &MultiServiceRouter) -> usize {
    let (status, body) = call(router, "GET", LIST_POLICIES, None).await;
    assert_eq!(status, 200, "listing policies got {status} {body:?}");
    body["policySummaries"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_else(|| panic!("no policySummaries array in {body:?}"))
}

/// Create a V1 resiliency policy through the V1 service's own route and answer its ARN.
///
/// `scenarios` states the `AZ` and `Region` objectives the row is about; the two failure
/// types the V1 service requires beside them are added here, so a row states only what it is
/// testing.
async fn create_v1_policy(router: &MultiServiceRouter, name: &str, scenarios: Value) -> String {
    let mut policy = scenarios;
    for required in V1_REQUIRED_SCENARIOS {
        policy[required] = json!({"rtoInSecs": 60, "rpoInSecs": 60});
    }
    let (status, answered) = call(
        router,
        "POST",
        CREATE_RESILIENCY_POLICY,
        Some(json!({
            "policyName": name,
            "tier": "Critical",
            "policy": policy,
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "creating V1 policy {name:?}: expected HTTP 200, got {status} {answered:?}"
    );
    answered["policy"]["policyArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no policy.policyArn in {answered:?}"))
        .to_string()
}

/// The ARN a V1 policy would be held under, for a row this emulator holds no V1 record for.
fn unheld_v1_policy_arn(identifier: &str) -> String {
    format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:{V1_POLICY_RESOURCE}/{identifier}")
}

/// The modelled error code of a refusal, from the restJson1 `__type` discriminator.
fn error_code(body: &Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit(['#', ':'])
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The `policy` member of a successful import or read.
fn policy_of(case: &str, status: u16, body: &Value) -> Value {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} {body:?}"
    );
    let policy = &body["policy"];
    assert!(
        policy.is_object(),
        "case {case:?}: the @required policy member is absent from {body:?}"
    );
    policy.clone()
}

/// Whether `policy_arn` is `arn:aws:resiliencehub:<region>:<account>:policy/<name>:<id>` for
/// `name`, with a six-character lower-case alphanumeric minted id.
fn names_the_imported_policy(policy_arn: &str, name: &str) -> bool {
    let prefix = format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:{POLICY_RESOURCE}/{name}:");
    policy_arn.strip_prefix(&prefix).is_some_and(|minted| {
        minted.len() == 6
            && minted
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit())
    })
}

/// One row of the import table.
struct Row {
    case: &'static str,
    /// The name the V1 policy carries, which is also the identifier of the ARN for a row
    /// this emulator holds no V1 record for — so the name the import derives is this value
    /// either way.
    name: &'static str,
    /// The `AZ` / `Region` objectives the V1 policy states, or `None` for a row whose ARN
    /// names a V1 policy this emulator holds no record of.
    scenarios: Option<Value>,
    /// The members the import request states beside `v1PolicyArn`.
    request: Value,
    /// The `multiAz` block the imported policy must carry, as JSON (`Value::Null` for none).
    multi_az: Value,
    /// The `multiRegion` block the imported policy must carry.
    multi_region: Value,
}

/// The import table.
///
/// Rows differ along which V1 scenarios state an objective (both, `AZ` alone, none at all),
/// the objective values (a single second, zero, an hour, the longest V1 holds), which
/// disaster recovery approaches the request states, which other members it carries, whether
/// this emulator holds a V1 record for the ARN at all, and what form that ARN's identifier
/// takes (a name, and the UUID a minted V1 policy ARN carries).
fn import_rows() -> Vec<Row> {
    vec![
        Row {
            case: "both scenarios, every request member",
            name: "Tier0-Payments",
            scenarios: Some(json!({
                "AZ": {"rtoInSecs": 900, "rpoInSecs": 300},
                "Region": {"rtoInSecs": 7_200, "rpoInSecs": 3_600},
            })),
            request: json!({
                "availabilitySlo": {"target": 99.95},
                "multiAzDisasterRecoveryApproach": "HOT_STANDBY",
                "multiRegionDisasterRecoveryApproach": "WARM_STANDBY",
                "kmsKeyId": "alias/resilience",
                "tags": {"team": "payments", "env": "prod"},
            }),
            multi_az: json!({
                "rtoInMinutes": 15,
                "rpoInMinutes": 5,
                "disasterRecoveryApproach": "HOT_STANDBY",
            }),
            multi_region: json!({
                "rtoInMinutes": 120,
                "rpoInMinutes": 60,
                "disasterRecoveryApproach": "WARM_STANDBY",
            }),
        },
        Row {
            case: "sub-minute objectives map to the minute that covers them",
            name: "Near_Zero",
            scenarios: Some(json!({
                "AZ": {"rtoInSecs": 59, "rpoInSecs": 1},
                "Region": {"rtoInSecs": 61, "rpoInSecs": 60},
            })),
            request: json!({}),
            multi_az: json!({"rtoInMinutes": 1, "rpoInMinutes": 1}),
            multi_region: json!({"rtoInMinutes": 2, "rpoInMinutes": 1}),
        },
        Row {
            case: "objectives of zero stay zero",
            name: "Zero-Targets",
            scenarios: Some(json!({
                "AZ": {"rtoInSecs": 0, "rpoInSecs": 0},
                "Region": {"rtoInSecs": 0, "rpoInSecs": 0},
            })),
            request: json!({"availabilitySlo": {"target": 99.9}}),
            multi_az: json!({"rtoInMinutes": 0, "rpoInMinutes": 0}),
            multi_region: json!({"rtoInMinutes": 0, "rpoInMinutes": 0}),
        },
        Row {
            case: "the longest objective the V1 service holds",
            name: "Thirty-Days",
            scenarios: Some(json!({
                "AZ": {"rtoInSecs": MAX_V1_OBJECTIVE_SECONDS, "rpoInSecs": MAX_V1_OBJECTIVE_SECONDS},
                "Region": {"rtoInSecs": MAX_V1_OBJECTIVE_SECONDS, "rpoInSecs": 86_400},
            })),
            request: json!({}),
            multi_az: json!({
                "rtoInMinutes": MAX_V1_OBJECTIVE_SECONDS / SECONDS_PER_MINUTE,
                "rpoInMinutes": MAX_V1_OBJECTIVE_SECONDS / SECONDS_PER_MINUTE,
            }),
            multi_region: json!({
                "rtoInMinutes": MAX_V1_OBJECTIVE_SECONDS / SECONDS_PER_MINUTE,
                "rpoInMinutes": 1_440,
            }),
        },
        Row {
            case: "an AZ scenario alone, with no approach stated for either",
            name: "Zonal-Only",
            scenarios: Some(json!({"AZ": {"rtoInSecs": 1_800, "rpoInSecs": 600}})),
            request: json!({}),
            multi_az: json!({"rtoInMinutes": 30, "rpoInMinutes": 10}),
            multi_region: Value::Null,
        },
        Row {
            case: "an AZ scenario alone, with a multi-Region approach the request states",
            name: "Zonal-Plus-Approach",
            scenarios: Some(json!({"AZ": {"rtoInSecs": 120, "rpoInSecs": 120}})),
            request: json!({"multiRegionDisasterRecoveryApproach": "ACTIVE_ACTIVE"}),
            multi_az: json!({"rtoInMinutes": 2, "rpoInMinutes": 2}),
            multi_region: json!({"disasterRecoveryApproach": "ACTIVE_ACTIVE"}),
        },
        Row {
            case: "a V1 policy this emulator holds no record of, with both approaches",
            name: "Out-Of-Band",
            scenarios: None,
            request: json!({
                "multiAzDisasterRecoveryApproach": "PILOT_LIGHT",
                "multiRegionDisasterRecoveryApproach": "BACKUP_AND_RESTORE",
                "availabilitySlo": {"target": 99.99},
            }),
            multi_az: json!({"disasterRecoveryApproach": "PILOT_LIGHT"}),
            multi_region: json!({"disasterRecoveryApproach": "BACKUP_AND_RESTORE"}),
        },
        Row {
            case: "a V1 policy this emulator holds no record of, and nothing stated for it",
            name: "Out_Of_Band_Bare",
            scenarios: None,
            request: json!({"tags": {"migrated": "true"}}),
            multi_az: Value::Null,
            multi_region: Value::Null,
        },
        Row {
            // The identifier a V1 policy the V1 service minted carries is a UUID, which is
            // itself a name this service can hold: the imported policy is named after it, the
            // same reading as every other row, so the ARN form the recorded response carries
            // holds for an identifier of that shape too.
            case: "an unheld ARN carrying the UUID identifier a minted V1 policy ARN would",
            name: "3f2504e0-4f89-11d3-9a0c-0305e82c3301",
            scenarios: None,
            request: json!({"multiAzDisasterRecoveryApproach": "WARM_STANDBY"}),
            multi_az: json!({"disasterRecoveryApproach": "WARM_STANDBY"}),
            multi_region: Value::Null,
        },
    ]
}

/// RULE: an imported policy carries the V1 policy's name, the service's record of where it
/// came from as its description, the minutes that cover each V1 objective as its multi-AZ and
/// multi-Region targets with the approaches the request states, and the members the request
/// states beside them — stored under an ARN that names it, and read back unchanged.
#[tokio::test]
async fn an_import_derives_the_policy_from_the_v1_scenarios_and_the_request() {
    let router = emulator();

    for row in import_rows() {
        let case = row.case;
        let v1_policy_arn = match row.scenarios {
            Some(scenarios) => create_v1_policy(&router, row.name, scenarios).await,
            None => unheld_v1_policy_arn(row.name),
        };
        let mut body = row.request.clone();
        body["v1PolicyArn"] = json!(v1_policy_arn);
        let (status, answered) = import_policy(&router, body).await;
        let policy = policy_of(case, status, &answered);

        assert_eq!(
            policy["name"].as_str(),
            Some(row.name),
            "case {case:?}: expected the V1 policy's name {:?}, got {:?}",
            row.name,
            policy["name"]
        );
        let expected_description = format!("Migrated from {v1_policy_arn}");
        assert_eq!(
            policy["description"].as_str(),
            Some(expected_description.as_str()),
            "case {case:?}: expected description {expected_description:?}, got {:?}",
            policy["description"]
        );
        assert_eq!(
            policy["multiAz"], row.multi_az,
            "case {case:?}: expected multiAz {:?}, got {:?}",
            row.multi_az, policy["multiAz"]
        );
        assert_eq!(
            policy["multiRegion"], row.multi_region,
            "case {case:?}: expected multiRegion {:?}, got {:?}",
            row.multi_region, policy["multiRegion"]
        );
        // V1 states no interval between backups, so an imported policy has no data recovery
        // target whatever its scenarios say.
        assert_eq!(
            policy["dataRecovery"],
            Value::Null,
            "case {case:?}: expected no dataRecovery, got {:?}",
            policy["dataRecovery"]
        );
        // The request carries no `sharingEnabled` member, so an imported policy takes the
        // service's default, and nothing references it yet.
        assert_eq!(
            policy["sharingEnabled"].as_bool(),
            Some(false),
            "case {case:?}: expected sharingEnabled false, got {:?}",
            policy["sharingEnabled"]
        );
        assert_eq!(
            policy["associatedServiceCount"].as_i64(),
            Some(0),
            "case {case:?}: expected associatedServiceCount 0, got {:?}",
            policy["associatedServiceCount"]
        );
        // Every member the request stated is echoed, and none it did not.
        for member in ["availabilitySlo", "kmsKeyId", "tags"] {
            let expected = row
                .request
                .get(member)
                .cloned()
                .unwrap_or(if member == "tags" {
                    // A policy's tag map is reported whether or not it carries any tags.
                    json!({})
                } else {
                    Value::Null
                });
            assert_eq!(
                policy[member], expected,
                "case {case:?}: expected {member} {expected:?}, got {:?}", policy[member]
            );
        }

        let policy_arn = policy["policyArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no policyArn in {policy:?}"));
        assert!(
            names_the_imported_policy(policy_arn, row.name),
            "case {case:?}: expected an ARN naming {:?} in {REGION}/{ACCOUNT}, got {policy_arn:?}",
            row.name
        );

        // ROUND TRIP: the stored record is what every later read answers from.
        let (status, read) = get_policy(&router, policy_arn).await;
        let read_back = policy_of(case, status, &read);
        assert_eq!(
            read_back, policy,
            "case {case:?}: GetPolicy answered {read_back:?}, the import answered {policy:?}"
        );
    }
}

/// RULE: an imported policy's name is the V1 policy's, not the caller's, so importing the
/// same V1 policy a second time is refused as the name conflict it is — whatever
/// `clientToken` the repeat carries — and writes nothing.
#[tokio::test]
async fn importing_the_same_v1_policy_twice_is_refused_on_the_name() {
    let router = emulator();
    let name = "Repeat-Import";
    let v1_policy_arn = create_v1_policy(
        &router,
        name,
        json!({"AZ": {"rtoInSecs": 300, "rpoInSecs": 60}}),
    )
    .await;
    let first_request = json!({
        "v1PolicyArn": v1_policy_arn,
        "clientToken": "token-import-one",
        "multiAzDisasterRecoveryApproach": "HOT_STANDBY",
    });
    let (status, answered) = import_policy(&router, first_request.clone()).await;
    let first = policy_of("the first import", status, &answered);
    let first_arn = first["policyArn"].as_str().expect("a policyArn").to_string();

    // (case, the repeat's request body)
    let rows: [(&str, Value); 4] = [
        ("the very same request, same clientToken", first_request),
        (
            "the same clientToken, different members",
            json!({
                "v1PolicyArn": v1_policy_arn,
                "clientToken": "token-import-one",
                "multiAzDisasterRecoveryApproach": "PILOT_LIGHT",
            }),
        ),
        (
            "another clientToken",
            json!({"v1PolicyArn": v1_policy_arn, "clientToken": "token-import-two"}),
        ),
        ("no clientToken at all", json!({"v1PolicyArn": v1_policy_arn})),
    ];
    for (case, body) in rows {
        let (status, refusal) = import_policy(&router, body).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected HTTP 409, got {status} {refusal:?}"
        );
        let code = error_code(&refusal);
        assert_eq!(
            code, "ConflictException",
            "case {case:?}: expected ConflictException, got {code:?} {refusal:?}"
        );
        let expected = format!("{POLICY_RESOURCE_TYPE} with name already exists: {name}");
        assert_eq!(
            refusal["message"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the refusal {expected:?}, got {:?}",
            refusal["message"]
        );
    }

    // Nothing was written for any refused repeat: the account still holds the one policy the
    // first import created, unchanged.
    let count = stored_policy_count(&router).await;
    assert_eq!(count, 1, "expected exactly one stored policy, got {count}");
    let (status, read) = get_policy(&router, &first_arn).await;
    let read_back = policy_of("the first policy after the refusals", status, &read);
    assert_eq!(
        read_back, first,
        "expected the first policy unchanged, got {read_back:?}"
    );
}

/// RULE: one `clientToken` stands for one write, so a token already used for a DIFFERENT
/// import is refused as two requests wearing one token, and writes nothing.
#[tokio::test]
async fn a_token_already_used_for_another_import_is_refused() {
    let router = emulator();
    let token = "token.shared-by-two";
    let first_arn = create_v1_policy(
        &router,
        "First-Source",
        json!({"AZ": {"rtoInSecs": 60, "rpoInSecs": 60}}),
    )
    .await;
    let second_arn = create_v1_policy(
        &router,
        "Second-Source",
        json!({"AZ": {"rtoInSecs": 120, "rpoInSecs": 120}}),
    )
    .await;
    let (status, answered) =
        import_policy(&router, json!({"v1PolicyArn": first_arn, "clientToken": token})).await;
    policy_of("the first import", status, &answered);

    let (status, refusal) = import_policy(
        &router,
        json!({"v1PolicyArn": second_arn, "clientToken": token}),
    )
    .await;
    assert_eq!(status, 409, "expected HTTP 409, got {status} {refusal:?}");
    let code = error_code(&refusal);
    assert_eq!(
        code, "ConflictException",
        "expected ConflictException, got {code:?} {refusal:?}"
    );
    let expected = format!(
        "Got two different request with the same token: {token}, please use a different token"
    );
    assert_eq!(
        refusal["message"].as_str(),
        Some(expected.as_str()),
        "expected the refusal {expected:?}, got {:?}",
        refusal["message"]
    );
    let count = stored_policy_count(&router).await;
    assert_eq!(count, 1, "expected exactly one stored policy, got {count}");

    // The second V1 policy is still importable under a token of its own, so the refusal
    // consumed nothing of it.
    let (status, answered) = import_policy(
        &router,
        json!({"v1PolicyArn": second_arn, "clientToken": "token.second"}),
    )
    .await;
    let second = policy_of("the second import under its own token", status, &answered);
    assert_eq!(
        second["name"].as_str(),
        Some("Second-Source"),
        "expected the second V1 policy's name, got {:?}",
        second["name"]
    );
}

/// RULE: `v1PolicyArn` must name a V1 resiliency policy — a value satisfying the modelled ARN
/// pattern that names another kind of resource, or whose identifier is no name this service
/// can hold, is a fault in the request and is refused `ValidationException`, writing nothing.
#[tokio::test]
async fn an_arn_that_names_no_v1_resiliency_policy_is_refused() {
    let router = emulator();

    // (case, the v1PolicyArn the request carried)
    let rows: [(&str, String); 6] = [
        (
            "a V2 policy ARN",
            format!(
                "arn:aws:resiliencehub:{REGION}:{ACCOUNT}:{POLICY_RESOURCE}/\
                 3f2504e0-4f89-11d3-9a0c-0305e82c3301"
            ),
        ),
        (
            "a V1 application ARN",
            format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:app/3f2504e0-4f89-11d3-9a0c-0305e82c3301"),
        ),
        (
            "another service's ARN",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:assess"),
        ),
        (
            "a resource segment with no identifier behind the kind",
            format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:{V1_POLICY_RESOURCE}/"),
        ),
        (
            "an identifier one character short of a name this service can hold",
            unheld_v1_policy_arn("A"),
        ),
        (
            "an identifier carrying a character a name may not",
            unheld_v1_policy_arn("policy.one"),
        ),
    ];
    for (case, v1_policy_arn) in rows {
        let (status, refusal) = import_policy(&router, json!({"v1PolicyArn": v1_policy_arn})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {refusal:?}"
        );
        let code = error_code(&refusal);
        assert_eq!(
            code, "ValidationException",
            "case {case:?}: expected ValidationException, got {code:?} {refusal:?}"
        );
        assert_eq!(
            refusal["message"].as_str(),
            Some(ARN_VALIDATION_MESSAGE),
            "case {case:?}: expected the refusal {ARN_VALIDATION_MESSAGE:?}, got {:?}",
            refusal["message"]
        );
    }
    let count = stored_policy_count(&router).await;
    assert_eq!(count, 0, "expected no stored policy, got {count}");
}

/// RULE: an imported policy's availability SLO has to name one of the service levels this
/// service offers, and a refused import leaves no policy and no consumed token behind.
#[tokio::test]
async fn an_availability_slo_the_service_does_not_offer_is_refused() {
    let router = emulator();
    let v1_policy_arn = create_v1_policy(
        &router,
        "Slo-Import",
        json!({"AZ": {"rtoInSecs": 600, "rpoInSecs": 600}}),
    )
    .await;
    let refused = json!({
        "v1PolicyArn": v1_policy_arn,
        "clientToken": "token-slo",
        "availabilitySlo": {"target": 99.5},
    });
    let (status, refusal) = import_policy(&router, refused).await;
    assert_eq!(status, 400, "expected HTTP 400, got {status} {refusal:?}");
    let code = error_code(&refusal);
    assert_eq!(
        code, "ValidationException",
        "expected ValidationException, got {code:?} {refusal:?}"
    );
    let expected = unsupported_availability_slo_target_message();
    assert_eq!(
        refusal["message"].as_str(),
        Some(expected.as_str()),
        "expected the refusal {expected:?}, got {:?}",
        refusal["message"]
    );
    let count = stored_policy_count(&router).await;
    assert_eq!(count, 0, "expected no stored policy, got {count}");

    // The same token now carries an offered target: the refused call consumed neither the
    // token nor the name.
    let (status, answered) = import_policy(
        &router,
        json!({
            "v1PolicyArn": v1_policy_arn,
            "clientToken": "token-slo",
            "availabilitySlo": {"target": 99.9},
        }),
    )
    .await;
    let policy = policy_of("the import with an offered target", status, &answered);
    assert_eq!(
        policy["availabilitySlo"],
        json!({"target": 99.9}),
        "expected the offered target, got {:?}",
        policy["availabilitySlo"]
    );
}
