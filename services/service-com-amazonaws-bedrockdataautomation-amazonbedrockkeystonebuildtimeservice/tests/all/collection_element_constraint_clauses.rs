// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service states for a collection's ELEMENTS, and in
//! which order it states the clauses of one member.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed-looking request — so routing, HTTP binding, the centralized constraint walk, the
//! refusal seam and response serialization are all exercised, exactly as an AWS SDK
//! `bedrock-data-automation` client would.
//!
//! Three rules, each asserted over a TABLE whose rows differ along what the rule generalises
//! over rather than over one recorded request:
//!
//! 1. a constraint broken by one ELEMENT of a collection is stated at the COLLECTION
//!    member — no element position and no step into the collection — with the whole
//!    constraint set that element shape declares nested inside `Member must satisfy
//!    constraint: [ … ]`, so however many elements of one collection offend, and however
//!    many of an element's constraints they break, the refusal is ONE validation error about
//!    ONE member;
//! 2. a member that broke SEVERAL of its own constraints states the EXPRESSION it had to
//!    match first and every bound on it after;
//! 3. a tagging call whose `resourceARN` names a resource of NEITHER Bedrock plane is
//!    answered out of THIS model, so the expression its clause quotes is this model's own
//!    taggable-resource expression and not a neighbouring Bedrock model's.
//!
//! Neither clause states a value the request carried, which is this service's one rule for
//! every clause (`tests/all/refusal_wording.rs` and
//! `tests/all/constraint_requirement_wording.rs` are that rule over the classes a scalar
//! member breaks), so each row also asserts the offending value is nowhere in the answer.
//!
//! WHY BOTH SERVICES ARE MOUNTED: `POST /untagResource` and `POST /listTagsForResource` are
//! bound identically by this model and by the Bedrock control plane, and the family's claim
//! rule (`service_common::bedrock`) gives that segment to the control plane, whose front door
//! hands a call about one of THIS service's resources — and one about a resource of neither
//! plane — to this model, the way the assembled emulator reaches it
//! (`tests/all/resource_tagging.rs` states that rule).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::EmulatedService as ControlPlane;
use service_com_amazonaws_bedrockdataautomation_amazonbedrockkeystonebuildtimeservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{encode_label, error_code, string_at};

/// A SigV4 `Authorization` header for the signing name the whole Bedrock family shares.
fn authorization() -> String {
    "AWS4-HMAC-SHA256 Credential=AKIDTESTKEY/20240101/us-east-1/bedrock/aws4_request, \
     SignedHeaders=host, Signature=0123456789abcdef"
        .to_string()
}

/// This service beside the Bedrock control plane on ONE engine, as the assembled emulator
/// mounts them; request authentication off, so the suite signs nothing for real.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(ControlPlane::new(Arc::clone(&engine)));
    router
}

/// Dispatch one request and return its status, the raw body text (so a case can assert a
/// value is nowhere in the answer) and the decoded JSON body.
///
/// Addressed at the EMULATOR's own endpoint, which is the host a client pointed at this
/// emulator sends and the one every recorded request carries — so a tagging call on the paths
/// both Bedrock planes bind is placed by the `resourceARN` in its body rather than by the
/// endpoint its host names.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, String, Value) {
    call_addressed_to(router, "localhost:9297", method, uri, body).await
}

/// [`call`] addressed to the endpoint host `host`.
async fn call_addressed_to(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> (u16, String, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", host)
        .header("content-type", "application/json")
        .header("authorization", authorization())
        .body(Bytes::from(
            serde_json::to_vec(body).expect("serializable body"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let text = String::from_utf8_lossy(&bytes).to_string();
    let decoded = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, text, decoded)
}

/// Mint one blueprint through `CreateBlueprint` and return the `blueprintArn` it answered,
/// so a tagging row addresses a resource this store really holds.
async fn live_blueprint(router: &MultiServiceRouter) -> String {
    let (status, _, payload) = call(
        router,
        "PUT",
        "/blueprints/",
        &json!({ "blueprintName": "element-clause-rows", "type": "DOCUMENT", "schema": "{}" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "expected the seed CreateBlueprint to be 201, got {status} with {payload:?}"
    );
    let blueprint = payload
        .get("blueprint")
        .cloned()
        .unwrap_or_else(|| panic!("the seed CreateBlueprint answers a blueprint: {payload:?}"));
    string_at(&blueprint, "blueprintArn", "seed blueprint")
}

/// The constraint set a TAG KEY has to satisfy, as a clause nests it: the `@length` bounds
/// the model declares for `TagKey` (`smithy_query(query="shape",shape="TagKey")`:
/// `@length(min: 1, max: 128)`) and the expression this service publishes for it
/// (`src/service/element_constraints.rs` records where that comes from), quoted without the
/// `^`/`$` a whole-value pattern wraps it in.
const TAG_KEY_SET: &str = "Member must have length less than or equal to 128, Member must \
                           have length greater than or equal to 1, Member must satisfy \
                           regular expression pattern: \
                           [\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*";

/// The values `PIIEntityType` admits, in the order this service states a value set
/// (`src/service/validation.rs` states that rule: the order the set's own hash table is
/// walked, which is neither the model's declaration order nor a sorted one). Membership
/// source: `smithy_query(query="shape",shape="PIIEntityType")`, all thirty-two of them.
const PII_ENTITY_TYPE_SET: &str = "US_INDIVIDUAL_TAX_IDENTIFICATION_NUMBER, ALL, \
                                   US_BANK_ROUTING_NUMBER, MAC_ADDRESS, AWS_ACCESS_KEY, \
                                   VEHICLE_IDENTIFICATION_NUMBER, CREDIT_DEBIT_CARD_EXPIRY, \
                                   CA_HEALTH_NUMBER, NAME, \
                                   UK_UNIQUE_TAXPAYER_REFERENCE_NUMBER, \
                                   INTERNATIONAL_BANK_ACCOUNT_NUMBER, \
                                   CREDIT_DEBIT_CARD_CVV, PHONE, URL, \
                                   UK_NATIONAL_INSURANCE_NUMBER, \
                                   UK_NATIONAL_HEALTH_SERVICE_NUMBER, AWS_SECRET_KEY, \
                                   DRIVER_ID, ADDRESS, US_PASSPORT_NUMBER, PIN, USERNAME, \
                                   US_SOCIAL_SECURITY_NUMBER, LICENSE_PLATE, SWIFT_CODE, \
                                   PASSWORD, IP_ADDRESS, EMAIL, US_BANK_ACCOUNT_NUMBER, \
                                   CA_SOCIAL_INSURANCE_NUMBER, CREDIT_DEBIT_CARD_NUMBER, AGE";

/// The member path the PII entity types of an audio override sit at — the traversal the
/// model declares to them (`smithy_query(query="shape",shape="OverrideConfiguration")` and
/// the structures under it).
const PII_ENTITY_TYPES_PATH: &str = "overrideConfiguration.audio.sensitiveDataConfiguration.\
                                     piiEntitiesConfiguration.piiEntityTypes";

/// The one clause a collection's elements earn: the collection member, and the element
/// shape's whole set nested inside the wrapper.
fn element_set_error(collection: &str, set: &str) -> String {
    format!(
        "1 validation error detected: Value at '{collection}' failed to satisfy constraint: \
         Member must satisfy constraint: [{set}]"
    )
}

/// A `CreateDataAutomationProject` body whose audio override asks for `types` as the PII
/// entity types to detect.
fn project_with_pii_types(name: &str, types: &[&str]) -> Value {
    json!({
        "projectName": name,
        "standardOutputConfiguration": {},
        "overrideConfiguration": {
            "audio": {
                "sensitiveDataConfiguration": {
                    "detectionMode": "DETECTION",
                    "piiEntitiesConfiguration": { "piiEntityTypes": types },
                }
            }
        },
    })
}

/// One request whose collection carries offending elements.
struct ElementCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    /// A value the whole answer must NOT carry, where the row carries one to look for.
    withheld: Option<String>,
    expected: String,
}

/// The rows: a top-level collection of constrained STRINGS (`tagKeys`, whose element shape
/// carries two length bounds and an expression) and one of an ENUMERATED type nested four
/// structures deep (`piiEntityTypes`), each with the offender at different positions, in
/// lists of different lengths, and with one and with several offenders.
fn element_cases(blueprint_arn: &str) -> Vec<ElementCase> {
    let too_long = "k".repeat(129);
    let untag = |keys: Value| json!({ "resourceARN": blueprint_arn, "tagKeys": keys });
    let tag_keys_error = element_set_error("tagKeys", TAG_KEY_SET);
    let pii_error = element_set_error(
        PII_ENTITY_TYPES_PATH,
        &format!("Member must satisfy enum value set: [{PII_ENTITY_TYPE_SET}]"),
    );
    vec![
        ElementCase {
            case: "the only tag key is past its element shape's ceiling",
            method: "POST",
            uri: "/untagResource".to_string(),
            body: untag(json!([too_long])),
            withheld: Some(too_long.clone()),
            expected: tag_keys_error.clone(),
        },
        ElementCase {
            case: "the third of five tag keys is past that ceiling",
            method: "POST",
            uri: "/untagResource".to_string(),
            body: untag(json!(["a", "b", too_long, "d", "e"])),
            withheld: Some(too_long.clone()),
            expected: tag_keys_error.clone(),
        },
        ElementCase {
            case: "two tag keys offend: still one validation error about one member",
            method: "POST",
            uri: "/untagResource".to_string(),
            body: untag(json!([too_long, "b", too_long])),
            withheld: Some(too_long.clone()),
            expected: tag_keys_error.clone(),
        },
        ElementCase {
            case: "a tag key under its element shape's floor earns the same whole set",
            method: "POST",
            uri: "/untagResource".to_string(),
            body: untag(json!(["a", ""])),
            withheld: None,
            expected: tag_keys_error.clone(),
        },
        ElementCase {
            case: "the only PII entity type is outside the value set",
            method: "PUT",
            uri: "/data-automation-projects/".to_string(),
            body: project_with_pii_types("pii-first", &["NOT_A_PII_ENTITY_TYPE"]),
            withheld: Some("NOT_A_PII_ENTITY_TYPE".to_string()),
            expected: pii_error.clone(),
        },
        ElementCase {
            case: "the third of four PII entity types is outside the value set",
            method: "PUT",
            uri: "/data-automation-projects/".to_string(),
            body: project_with_pii_types(
                "pii-third",
                &["NAME", "EMAIL", "NOT_A_PII_ENTITY_TYPE", "AGE"],
            ),
            withheld: Some("NOT_A_PII_ENTITY_TYPE".to_string()),
            expected: pii_error.clone(),
        },
        ElementCase {
            case: "two PII entity types offend: still one validation error",
            method: "PUT",
            uri: "/data-automation-projects/".to_string(),
            body: project_with_pii_types("pii-two", &["NOPE", "NAME", "ALSO_NOPE"]),
            withheld: Some("ALSO_NOPE".to_string()),
            expected: pii_error,
        },
    ]
}

/// RULE 1: a constraint broken by one element of a collection is refused `400`
/// `ValidationException` stating the COLLECTION member and the element shape's whole
/// constraint set, with no element position, no step into the collection and no value.
#[tokio::test]
async fn an_elements_constraint_is_stated_at_its_collection_member() {
    let router = emulator();
    let blueprint_arn = live_blueprint(&router).await;
    for row in element_cases(&blueprint_arn) {
        let ElementCase {
            case,
            method,
            uri,
            body,
            withheld,
            expected,
        } = row;
        let (status, text, payload) = call(&router, method, &uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled ValidationException status 400, got {status} \
             with {payload:?}"
        );
        assert_eq!(
            error_code(&payload),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {payload:?}"
        );
        let message = string_at(&payload, "message", case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            withheld
                .as_ref()
                .is_none_or(|value| !text.contains(value.as_str())),
            "case {case:?}: expected the refusal to state no value, but it echoed \
             {withheld:?}: {text}"
        );
    }
}

/// One request whose member breaks both its expression and one of its bounds.
struct OrderCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Value,
    member: &'static str,
    /// The expression the member declares, as the clause quotes it.
    pattern: &'static str,
    /// The bound clause's requirement, stated second.
    bound: &'static str,
}

/// The unanchored form of the expression `EntityId` declares (source:
/// `smithy_query(query="shape",shape="EntityId")`), which `DataAutomationLibraryName`
/// declares too.
const NAME_PATTERN: &str = "[a-zA-Z0-9-_]+";

/// The unanchored form of the expression `ClientToken` declares (source:
/// `smithy_query(query="shape",shape="ClientToken")`).
const CLIENT_TOKEN_PATTERN: &str = "[a-zA-Z0-9](-*[a-zA-Z0-9]){0,256}";

/// The rows: a member bound to a URI LABEL and two carried in the BODY, one of them a
/// member the model marks `@sensitive`, over both halves of a `@length` — a value past the
/// ceiling and one under the floor.
fn order_cases() -> Vec<OrderCase> {
    let long_bad_id = format!("{}!", "e".repeat(128));
    let long_bad_name = format!("{}!", "n".repeat(128));
    vec![
        OrderCase {
            case: "entityId past its ceiling and outside its expression, in a URI label",
            method: "POST",
            uri: format!(
                "/data-automation-libraries/{}/entityType/VOCABULARY/entities/{}",
                encode_label(
                    "arn:aws:bedrock:us-east-1:000000000000:data-automation-library/abcdefabcdef"
                ),
                encode_label(&long_bad_id)
            ),
            body: json!({}),
            member: "entityId",
            pattern: NAME_PATTERN,
            bound: "Member must have length less than or equal to 128",
        },
        OrderCase {
            case: "clientToken under its floor and outside its expression, a body member",
            method: "PUT",
            uri: "/blueprints/".to_string(),
            body: json!({
                "blueprintName": "well-formed",
                "type": "DOCUMENT",
                "schema": "{}",
                "clientToken": "not a token",
            }),
            member: "clientToken",
            pattern: CLIENT_TOKEN_PATTERN,
            bound: "Member must have length greater than or equal to 33",
        },
        OrderCase {
            case: "projectName past its ceiling and outside its expression, a @sensitive \
                   body member",
            method: "PUT",
            uri: "/data-automation-projects/".to_string(),
            body: json!({
                "projectName": long_bad_name,
                "standardOutputConfiguration": {},
            }),
            member: "projectName",
            pattern: NAME_PATTERN,
            bound: "Member must have length less than or equal to 128",
        },
    ]
}

/// RULE 2: a member that broke several of its constraints is refused with the EXPRESSION it
/// had to match stated first and the bound on it second, joined in one counted envelope.
#[tokio::test]
async fn the_expression_of_a_member_is_stated_before_its_bound() {
    let router = emulator();
    for row in order_cases() {
        let OrderCase {
            case,
            method,
            uri,
            body,
            member,
            pattern,
            bound,
        } = row;
        let (status, _, payload) = call(&router, method, &uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the modelled ValidationException status 400, got {status} \
             with {payload:?}"
        );
        let expected = format!(
            "2 validation errors detected: Value at '{member}' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: {pattern}; Value at '{member}' \
             failed to satisfy constraint: {bound}"
        );
        let message = string_at(&payload, "message", case);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// The unanchored form of the expression `TaggableResourceArn` declares (source:
/// `smithy_query(query="shape",shape="TaggableResourceArn")`): THIS model's
/// taggable-resource alternation, which names none of a neighbouring Bedrock model's
/// resource types.
const TAGGABLE_RESOURCE_ARN_PATTERN: &str = "arn:aws(|-cn|-iso|-iso-[a-z]|-us-gov):bedrock:\
                                             [a-z0-9-]*:[0-9]{12}:(blueprint|\
                                             data-automation-project|\
                                             blueprint-optimization-invocation|\
                                             data-automation-library|\
                                             data-automation-library-ingestion-job)/\
                                             [a-zA-Z0-9-]{12,36}";

/// RULE 3: a tagging call whose `resourceARN` names a resource of NEITHER Bedrock plane is
/// answered out of this model, so the clause quotes THIS model's taggable-resource
/// expression — and where the value misses a bound as well, the expression is stated first.
///
/// The rows span the ways such a value misses: under the 20-character floor as well as
/// outside the expression, inside the length bounds but outside the expression, and an ARN
/// of another vendor's namespace entirely — over two of the three tagging operations, and
/// over both hosts a call arrives with: the emulator's own endpoint, where the `resourceARN`
/// in the body is what places the call (the tier a replayed recording runs through), and the
/// endpoint host AWS itself tells the two planes apart by.
#[tokio::test]
async fn a_target_of_neither_plane_is_judged_by_this_models_expression() {
    let pattern_clause = format!(
        "Value at 'resourceARN' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {TAGGABLE_RESOURCE_ARN_PATTERN}"
    );
    // (case, the operation's URI, the body, the whole message)
    let rows: [(&str, &str, Value, String); 3] = [
        (
            "a truncated ARN, under the length floor and outside the expression",
            "/listTagsForResource",
            json!({ "resourceARN": "arn:aws:bedrock:" }),
            format!(
                "2 validation errors detected: {pattern_clause}; Value at 'resourceARN' \
                 failed to satisfy constraint: Member must have length greater than or equal \
                 to 20"
            ),
        ),
        (
            "a value inside the length bounds and outside the expression",
            "/listTagsForResource",
            json!({ "resourceARN": "not a taggable arn!!" }),
            format!("1 validation error detected: {pattern_clause}"),
        ),
        (
            "another vendor's ARN, on the untag path",
            "/untagResource",
            json!({
                "resourceARN": "arn:aws:sqs:us-east-1:000000000000:queue/orders",
                "tagKeys": ["team"],
            }),
            format!("1 validation error detected: {pattern_clause}"),
        ),
    ];

    let router = emulator();
    for (case, uri, body, expected) in rows {
        // Both hosts: the emulator's own endpoint, where the body places the call, and this
        // model's own endpoint, which places it outright.
        for host in ["localhost:9297", "bedrock-data-automation.us-east-1.amazonaws.com"] {
            let (status, _, payload) = call_addressed_to(&router, host, "POST", uri, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?} at {host:?}: expected the modelled ValidationException status \
                 400, got {status} with {payload:?}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {case:?} at {host:?}: expected ValidationException, got {payload:?}"
            );
            let message = string_at(&payload, "message", case);
            assert_eq!(
                message, expected,
                "case {case:?} at {host:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
