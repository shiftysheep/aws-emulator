// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHAT THIS SERVICE ANSWERS a request it will not serve: the
//! errors an operation MODELS, after the request's own modelled constraints, and worded as AWS
//! IoT words them.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value.
//!
//! The rules under test:
//!
//! * every `@pattern` a member's type declares is enforced BEFORE the operation writes
//!   anything, including an expression whose CLASS the framework's boundary does not apply: an
//!   input member declared `^[\p{Graph}\x20]*$` carrying a control character, or any space
//!   other than the ASCII one, is refused `InvalidRequestException` (400) with that member's
//!   constraint clause — at a member the request binds itself and at one it carries INSIDE a
//!   structure — and the record the request would have written or rewritten is left exactly as
//!   it was;
//! * an operation answers only the errors its own model declares, and never before the
//!   request's own members are checked: `DeleteCommandExecution` models
//!   `ConflictException`, `InternalServerException`, `ThrottlingException` and
//!   `ValidationException` and nothing else
//!   (`smithy_query(query="operation",operation="DeleteCommandExecution")`), so a `targetArn`
//!   naming no device this account holds anything of leaves nothing to delete and answers the
//!   modelled success, while an `executionId` outside its own `@length` is the modelled
//!   `ValidationException` whatever that `targetArn` resolves to;
//! * a refusal states AWS's own sentence: the dynamic-thing-group plane refuses a STATIC group
//!   by the ARN this service holds for it, and a policy a delete cannot resolve is refused with
//!   the fixed sentence that echoes nothing of the request;
//! * a `lambdaFunctionArn` that is not the ARN of a Lambda function names no function to
//!   invoke, so the certificate provider over it is refused `InvalidRequestException` (400)
//!   and nothing is created.
//!
//! The rows span what those rules generalise over: the member and the operation carrying it
//! (both audit-suppression writers, both fleet-metric writers, and the thing-group and
//! billing-group members a request carries inside a structure), the CLASS of character outside
//! the expression, the way a `targetArn` names no device, the ARN form a function member is
//! given, and the name a delete is asked for.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoding this crate's suites share, for the `targetArn` a command-execution
// request binds to the query string.
use crate::describe_endpoint::percent_encode;

/// The region every request in this suite is signed for; the ARN assertions read it back.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// `InvalidRequestException` as AWS IoT names it in `x-amzn-errortype`: the shape name, a `:`,
/// and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// A well-formed Lambda FUNCTION ARN: what a certificate provider's `lambdaFunctionArn` has to
/// name.
const PROVIDER_FUNCTION: &str = "arn:aws:lambda:us-west-2:000000000000:function:csr-signer";

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name is
    /// qualified with.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn of(response: http::Response<Bytes>) -> Self {
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Self {
            status,
            error_type,
            body,
        }
    }

    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            // The credential scope names the `iot` signing name the model's `aws.auth#sigv4`
            // trait declares, which is what routes the request.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }
}

/// The clause a refusal states for a member outside its `@pattern`: the submitted text, the
/// member and the expression with the whole-value anchors the model wraps it in dropped.
fn pattern_clause(member: &str, submitted: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{member}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: [\\p{{Graph}}\\x20]*"
    )
}

/// The characters `^[\p{Graph}\x20]*$` admits NOTHING of, each inside otherwise ordinary text:
/// the control characters and the spaces that are not the ASCII one.
///
/// A row is one such class rather than one recorded value — the recorded case is the tab.
fn text_outside_the_expression() -> Vec<(&'static str, String)> {
    vec![
        ("a tab", "re-key due\tafter batch 7 (owner: field ops)".to_owned()),
        ("a newline", "re-key due\nafter batch 7".to_owned()),
        ("a carriage return", "re-key\rdue".to_owned()),
        ("a NUL", "re-key\u{0}due".to_owned()),
        ("a bell", "re-key\u{7}due".to_owned()),
        ("a no-break space", "re-key\u{a0}due".to_owned()),
        ("a line separator", "re-key\u{2028}due".to_owned()),
    ]
}

/// Text that expression admits, so no row below may be refused for it: the ASCII space it
/// names beside the class, punctuation, and visible characters beyond ASCII.
fn text_the_expression_admits() -> Vec<(&'static str, String)> {
    vec![
        ("the empty text", String::new()),
        ("words and the ASCII space", "weak key finding under review".to_owned()),
        ("punctuation and symbols", "re-key: batch #7 (owner=field/ops)!".to_owned()),
        ("visible characters beyond ASCII", "clé faible — à revoir".to_owned()),
    ]
}

/// The pair that identifies the suppression every audit-suppression row is about.
fn suppression_pair() -> Value {
    json!({
        "checkName": "DEVICE_CERTIFICATE_EXPIRING_CHECK",
        "resourceIdentifier": {
            "deviceCertificateId":
                "1f2e3d4c5b6a79880f1e2d3c4b5a69780f1e2d3c4b5a69781f2e3d4c5b6a7988",
        },
    })
}

/// A create body for that suppression, carrying `description`.
fn suppression_create(description: &str) -> Value {
    let mut body = suppression_pair();
    let members = body.as_object_mut().expect("the pair is an object");
    members.insert("suppressIndefinitely".to_owned(), json!(true));
    members.insert("description".to_owned(), json!(description));
    members.insert(
        "clientRequestToken".to_owned(),
        json!("suppression-token-1"),
    );
    body
}

/// An update body for that suppression, carrying `description` alone beside the pair.
fn suppression_update(description: &str) -> Value {
    let mut body = suppression_pair();
    body.as_object_mut()
        .expect("the pair is an object")
        .insert("description".to_owned(), json!(description));
    body
}

/// RULE: a member declared `^[\p{Graph}\x20]*$` is refused when it carries a character that
/// expression admits nothing of — on every operation that binds such a member — with that
/// member's constraint clause under the modelled `InvalidRequestException` (400).
#[tokio::test]
async fn a_member_outside_its_pattern_is_refused_on_every_operation_that_binds_one() {
    for (case, submitted) in text_outside_the_expression() {
        // A fresh emulator per row: a constraint refusal is decided by the REQUEST, so it must
        // not depend on what another row left behind.
        let emulator = Emulator::new();

        // Both writers of an audit suppression bind `description` -> `AuditDescription`.
        for (operation, method, path, body) in [
            (
                "CreateAuditSuppression",
                "POST",
                "/audit/suppressions/create",
                suppression_create(&submitted),
            ),
            (
                "UpdateAuditSuppression",
                "PATCH",
                "/audit/suppressions/update",
                suppression_update(&submitted),
            ),
        ] {
            let reply = emulator.call(method, path, Some(&body)).await;
            assert_eq!(
                (reply.status, reply.error_type.as_deref()),
                (400, Some(QUALIFIED_INVALID_REQUEST)),
                "case {case:?} on {operation}: expected the modelled 400, got {reply:?}"
            );
            assert_eq!(
                reply.message(),
                pattern_clause("description", &submitted),
                "case {case:?} on {operation}: expected the pattern clause, got {:?}",
                reply.message()
            );
        }

        // Both writers of a fleet metric bind `description` -> `FleetMetricDescription`, the
        // same expression at another type, on another plane. Neither reaches the index the
        // metric would read: the member is refused on the request alone.
        for (operation, method, body) in [
            (
                "CreateFleetMetric",
                "PUT",
                json!({
                    "queryString": "thingName:*",
                    "aggregationType": { "name": "Cardinality" },
                    "aggregationField": "thingName",
                    "period": 60,
                    "indexName": "AWS_Things",
                    "description": submitted,
                }),
            ),
            (
                "UpdateFleetMetric",
                "PATCH",
                json!({
                    "indexName": "AWS_Things",
                    "description": submitted,
                }),
            ),
        ] {
            let reply = emulator
                .call(method, "/fleet-metric/refusal-probe", Some(&body))
                .await;
            assert_eq!(
                (reply.status, reply.error_type.as_deref()),
                (400, Some(QUALIFIED_INVALID_REQUEST)),
                "case {case:?} on {operation}: expected the modelled 400, got {reply:?}"
            );
            assert_eq!(
                reply.message(),
                pattern_clause("description", &submitted),
                "case {case:?} on {operation}: expected the pattern clause, got {:?}",
                reply.message()
            );
        }

        // And the members a request carries INSIDE a structure, at two more types on two more
        // resource families: a thing group's and a billing group's own description. The clause
        // names the position the validating walk reports, which is the member path inside the
        // structure the request submitted.
        for (operation, path, member, body) in [
            (
                "CreateThingGroup",
                "/thing-groups/refusal-probe",
                "thingGroupProperties.thingGroupDescription",
                json!({ "thingGroupProperties": { "thingGroupDescription": submitted } }),
            ),
            (
                "CreateBillingGroup",
                "/billing-groups/refusal-probe",
                "billingGroupProperties.billingGroupDescription",
                json!({
                    "billingGroupProperties": { "billingGroupDescription": submitted },
                }),
            ),
        ] {
            let reply = emulator.call("POST", path, Some(&body)).await;
            assert_eq!(
                (reply.status, reply.error_type.as_deref()),
                (400, Some(QUALIFIED_INVALID_REQUEST)),
                "case {case:?} on {operation}: expected the modelled 400, got {reply:?}"
            );
            assert_eq!(
                reply.message(),
                pattern_clause(member, &submitted),
                "case {case:?} on {operation}: expected the pattern clause, got {:?}",
                reply.message()
            );
            // The refused create wrote nothing: the group's own reader holds no record.
            let described = emulator.call("GET", path, None).await;
            assert_eq!(
                described.status, 404,
                "case {case:?} on {operation}: the refused create must have written nothing, \
                 got {described:?}"
            );
        }
    }
}

/// RULE: the refused write leaves the record as it was — the value the expression admits
/// nothing of never reaches this service's state, so the reader reports the description the
/// suppression was created with.
#[tokio::test]
async fn a_refused_update_leaves_the_stored_description_as_it_was() {
    const AS_CREATED: &str = "weak key finding under review";
    for (case, submitted) in text_outside_the_expression() {
        let emulator = Emulator::new();
        let created = emulator
            .call(
                "POST",
                "/audit/suppressions/create",
                Some(&suppression_create(AS_CREATED)),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the suppression must be created, got {created:?}"
        );

        let refused = emulator
            .call(
                "PATCH",
                "/audit/suppressions/update",
                Some(&suppression_update(&submitted)),
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: the update must be refused, got {refused:?}"
        );

        let read = emulator
            .call(
                "POST",
                "/audit/suppressions/describe",
                Some(&suppression_pair()),
            )
            .await;
        assert_eq!(
            (read.status, read.body.get("description")),
            (200, Some(&json!(AS_CREATED))),
            "case {case:?}: the refused description must not be stored, got {read:?}"
        );
    }
}

/// The other side of the same decision: text the expression ADMITS is written and read back,
/// so the refusals above are about the characters the requests carried and not about the
/// member or the operation.
#[tokio::test]
async fn text_the_expression_admits_is_stored_and_read_back() {
    for (case, submitted) in text_the_expression_admits() {
        let emulator = Emulator::new();
        let created = emulator
            .call(
                "POST",
                "/audit/suppressions/create",
                Some(&suppression_create("as created")),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the suppression must be created, got {created:?}"
        );
        let updated = emulator
            .call(
                "PATCH",
                "/audit/suppressions/update",
                Some(&suppression_update(&submitted)),
            )
            .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {updated:?}"
        );
        let read = emulator
            .call(
                "POST",
                "/audit/suppressions/describe",
                Some(&suppression_pair()),
            )
            .await;
        assert_eq!(
            (read.status, read.body.get("description")),
            (200, Some(&json!(submitted))),
            "case {case:?}: the stored description must be reported, got {read:?}"
        );
    }
}

/// RULE: `DeleteCommandExecution` is authorized against the device its `targetArn` names, so
/// an `executionId` the named device holds nothing under leaves the removal nothing to do and
/// answers the modelled success with the empty body — never a not-found answer, which this
/// operation does not model. The device has to be one the account HOLDS; a value naming none
/// is refused by the layer in front of the service
/// ([`a_target_outside_this_account_is_refused_on_the_arn`]).
#[tokio::test]
async fn deleting_through_an_unresolved_target_answers_the_modelled_success() {
    let rows: Vec<(&str, String)> = vec![
        (
            "a thing ARN of this account for a registered device",
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/laser-1"),
        ),
        (
            "the same device named in another partition's ARN",
            format!("arn:aws-cn:iot:{REGION}:{ACCOUNT_ID}:thing/laser-1"),
        ),
    ];
    for (case, target_arn) in rows {
        let emulator = Emulator::new();
        let registered = emulator
            .call("POST", "/things/laser-1", Some(&json!({})))
            .await;
        assert_eq!(
            registered.status, 200,
            "case {case:?}: the device must be registered first, got {registered:?}"
        );
        let reply = emulator
            .call(
                "DELETE",
                &format!(
                    "/command-executions/exec-1?targetArn={}",
                    percent_encode(&target_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_type.as_deref()),
            (200, None),
            "case {case:?}: expected the modelled success, got {reply:?}"
        );
        assert!(
            reply.body.is_null() || reply.body == json!({}),
            "case {case:?}: expected the empty body the model declares, got {:?}",
            reply.body
        );
    }
}

/// RULE: the REMOVAL is authorized against the device it would delete from, so a `targetArn`
/// naming a device OUTSIDE this account is refused on the ARN — HTTP 403 with the access-denied
/// shape the layer in front of the service renders and its fixed sentence — ahead of the
/// request's own members, which is why an `executionId` outside its modelled bound beside such
/// a target is answered about the target and not about the member.
///
/// The rows span the ways an ARN names a device outside this account: another account's ARN,
/// another service's, another IoT resource type's and a `thing/` ARN carrying no device name,
/// each with an `executionId` the model admits and one it does not.
#[tokio::test]
async fn a_target_outside_this_account_is_refused_on_the_arn() {
    let over_long = "a".repeat(65);
    let rows: Vec<(&str, String)> = vec![
        (
            "another account's thing ARN",
            format!("arn:aws:iot:{REGION}:111122223333:thing/laser-1"),
        ),
        (
            "another service's ARN",
            format!("arn:aws:s3:{REGION}:{ACCOUNT_ID}:thing/laser-1"),
        ),
        (
            "another IoT resource type",
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thinggroup/fleet"),
        ),
        (
            "a thing ARN carrying no device name",
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/"),
        ),
    ];
    for (case, target_arn) in rows {
        for (id_case, execution_id) in [
            ("an executionId the model admits", "exec-1"),
            ("an executionId past its modelled bound", over_long.as_str()),
        ] {
            let case = format!("{case}, {id_case}");
            let emulator = Emulator::new();
            let reply = emulator
                .call(
                    "DELETE",
                    &format!(
                        "/command-executions/{execution_id}?targetArn={}",
                        percent_encode(&target_arn)
                    ),
                    None,
                )
                .await;
            assert_eq!(
                (reply.status, reply.error_type.as_deref()),
                (
                    403,
                    Some(
                        "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/"
                    )
                ),
                "case {case:?}: expected the access-denied refusal of the target, got {reply:?}"
            );
            assert_eq!(
                reply
                    .body
                    .get("Message")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default(),
                "targetArn not found in account",
                "case {case:?}: expected the target refusal's fixed sentence, got {:?}",
                reply.body
            );
        }
    }
}

/// RULE: the request's own members are checked before anything about the resource it addresses
/// is resolved, and the refusal is the shape the operation MODELS — an `executionId` outside
/// `CommandExecutionId`'s `@length 1..64` is `ValidationException` (400) naming that member,
/// for every `targetArn` the removal may address.
///
/// The rows span both ends of that bound and the `targetArn` forms that name a device of
/// this account: the registered device's own ARN, the same device named in another
/// partition's ARN, and an ARN naming a device nothing was ever created for — which the
/// removal addresses like any other device of the account.
#[tokio::test]
async fn an_execution_id_outside_its_bound_is_refused_before_the_target_is_resolved() {
    let over_long = "a".repeat(65);
    let targets = [
        (
            "a target of this account",
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/laser-1"),
        ),
        (
            "a target of this account in another partition",
            format!("arn:aws-cn:iot:{REGION}:{ACCOUNT_ID}:thing/laser-1"),
        ),
        (
            "a target of this account nothing was created for",
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/never-created"),
        ),
    ];
    for (target_case, target_arn) in targets {
        let emulator = Emulator::new();
        let registered = emulator
            .call("POST", "/things/laser-1", Some(&json!({})))
            .await;
        assert_eq!(
            registered.status, 200,
            "case {target_case:?}: the device must be registered first, got {registered:?}"
        );
        let reply = emulator
            .call(
                "DELETE",
                &format!(
                    "/command-executions/{over_long}?targetArn={}",
                    percent_encode(&target_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            (reply.status, reply.error_type.as_deref()),
            (400, Some("ValidationException")),
            "case {target_case:?}: expected the modelled ValidationException, got {reply:?}"
        );
        assert_eq!(
            reply.message(),
            format!(
                "1 validation error detected: Value '{over_long}' at 'executionId' failed to \
                 satisfy constraint: Member must have length less than or equal to 64"
            ),
            "case {target_case:?}: expected the length clause of 'executionId', got {:?}",
            reply.message()
        );
    }
}

/// RULE: a `targetArn` that is no ARN at all is a malformed MEMBER, which is the one way this
/// member is refused: the modelled `ValidationException` (400) naming it.
#[tokio::test]
async fn a_target_that_is_no_arn_is_the_modelled_validation_exception() {
    for (case, target_arn) in [
        ("a bare device name", "laser-1"),
        ("an ARN with no fields", "arn:::::"),
    ] {
        let emulator = Emulator::new();
        let reply = emulator
            .call(
                "DELETE",
                &format!(
                    "/command-executions/exec-1?targetArn={}",
                    percent_encode(target_arn)
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                reply.status,
                reply.error_type.as_deref(),
                reply.message().as_str()
            ),
            (400, Some("ValidationException"), "Invalid targetArn"),
            "case {case:?}: expected the malformed-member refusal, got {reply:?}"
        );
    }
}

/// RULE: the dynamic-thing-group plane does not serve a STATIC group, and it refuses one by the
/// ARN this service holds for that group — the sentence's one variable part — leaving the group
/// in place.
///
/// The rows differ along the group's name, which is what the ARN carries.
#[tokio::test]
async fn deleting_a_static_group_as_a_dynamic_one_names_the_group_by_its_arn() {
    for (case, group_name) in [
        ("a plain name", "statgrp-probe"),
        ("a name of the modelled character class", "stat:grp_probe-7"),
    ] {
        let emulator = Emulator::new();
        let created = emulator
            .call(
                "POST",
                &format!("/thing-groups/{group_name}"),
                Some(&json!({})),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the static group must be created, got {created:?}"
        );
        // The ARN the refusal has to name is the one the group's own reader reports, so the
        // sentence is checked against this service's state rather than against a spelling this
        // suite composes.
        let described = emulator
            .call("GET", &format!("/thing-groups/{group_name}"), None)
            .await;
        let group_arn = described
            .body
            .get("thingGroupArn")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the reader must report the ARN"))
            .to_owned();

        let refused = emulator
            .call("DELETE", &format!("/dynamic-thing-groups/{group_name}"), None)
            .await;
        assert_eq!(
            (refused.status, refused.error_type.as_deref()),
            (400, Some(QUALIFIED_INVALID_REQUEST)),
            "case {case:?}: expected the modelled 400, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            format!(
                "This operation does not support static thing groups. Thing group arn: \
                 {group_arn}"
            ),
            "case {case:?}: expected AWS's static-group sentence, got {:?}",
            refused.message()
        );

        // Nothing was removed: the group's own reader still reports it.
        let still_there = emulator
            .call("GET", &format!("/thing-groups/{group_name}"), None)
            .await;
        assert_eq!(
            still_there.status, 200,
            "case {case:?}: the refused delete must leave the group, got {still_there:?}"
        );
    }
}

/// RULE: a DELETE that resolves a `policyName` to nothing is refused with the fixed sentence
/// this service states for a policy it could not resolve — no part of the request is echoed
/// back — while a policy it DOES hold is refused for the version instead, in the version
/// family's own sentence.
///
/// The rows differ along the requested name, including one far longer than any policy could be
/// addressed by, so a sentence that echoed it would differ per row.
#[tokio::test]
async fn deleting_a_version_of_an_unknown_policy_states_the_fixed_sentence() {
    let long_name = format!("edgename{}", "n".repeat(120));
    for (case, policy_name) in [
        ("a short name", "no-such-policy".to_owned()),
        ("a name at the modelled maximum", long_name),
        ("a name of the modelled character class", "a_b+c=d,e.f@g-1".to_owned()),
    ] {
        let emulator = Emulator::new();
        let reply = emulator
            .call(
                "DELETE",
                &format!("/policies/{policy_name}/version/1"),
                None,
            )
            .await;
        assert_eq!(
            (
                reply.status,
                reply.error_type.as_deref(),
                reply.message().as_str()
            ),
            (
                404,
                Some("ResourceNotFoundException"),
                "Policy not found"
            ),
            "case {case:?}: expected the fixed policy-miss sentence, got {reply:?}"
        );
    }

    // A policy the account DOES hold is refused for the version it does not hold, which is the
    // other sentence: the two misses are not one.
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "POST",
            "/policies/held-policy",
            Some(&json!({
                "policyDocument": r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"iot:Connect","Resource":"*"}]}"#,
            })),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the policy must be created, got {created:?}"
    );
    let reply = emulator
        .call("DELETE", "/policies/held-policy/version/7", None)
        .await;
    assert_eq!(
        (reply.status, reply.message().as_str()),
        (
            404,
            "Policy version does not exist (name=held-policy, versionId=7)"
        ),
        "a held policy is refused for the version it does not hold, got {reply:?}"
    );
}

/// RULE: a certificate provider IS the Lambda function it names, so a `lambdaFunctionArn` that
/// is not the ARN of a Lambda function names no function to invoke: the create is refused
/// `InvalidRequestException` (400) and the account holds no provider under that name
/// afterwards.
///
/// The rows span the ways a value fails to name a function: a bare name, an ARN of another
/// service, an ARN of another Lambda resource type, a value that is no ARN at all and the empty
/// value — against the well-formed function ARNs beside them, a plain one and one qualified by
/// a version.
#[tokio::test]
async fn a_provider_over_something_that_is_no_lambda_function_is_refused() {
    let padded = format!("sim2real-probe{}", "x".repeat(160));
    let rows: Vec<(&str, String, bool)> = vec![
        ("a bare function name", "csr-signer".to_owned(), false),
        ("a long value that is no ARN", padded, false),
        (
            "another service's ARN",
            format!("arn:aws:states:{REGION}:{ACCOUNT_ID}:stateMachine:csr-signer"),
            false,
        ),
        (
            "another Lambda resource type",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT_ID}:layer:csr-signer"),
            false,
        ),
        ("the empty value", String::new(), false),
        ("a function ARN", PROVIDER_FUNCTION.to_owned(), true),
        (
            "a function ARN qualified by a version",
            format!("{PROVIDER_FUNCTION}:3"),
            true,
        ),
    ];

    for (case, lambda_function_arn, admitted) in rows {
        let emulator = Emulator::new();
        let name = "cpp-probe";
        let reply = emulator
            .call(
                "POST",
                &format!("/certificate-providers/{name}"),
                Some(&json!({
                    "lambdaFunctionArn": lambda_function_arn,
                    "accountDefaultForOperations": ["CreateCertificateFromCsr"],
                })),
            )
            .await;
        let described = emulator
            .call("GET", &format!("/certificate-providers/{name}"), None)
            .await;
        if admitted {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: a function ARN must be served, got {reply:?}"
            );
            assert_eq!(
                (described.status, described.body.get("lambdaFunctionArn")),
                (200, Some(&json!(lambda_function_arn))),
                "case {case:?}: the created provider must report its function, got {described:?}"
            );
            continue;
        }
        assert_eq!(
            (reply.status, reply.error_type.as_deref()),
            (400, Some(QUALIFIED_INVALID_REQUEST)),
            "case {case:?}: expected the modelled 400, got {reply:?}"
        );
        assert_eq!(
            reply.message(),
            format!("{lambda_function_arn} is not a valid ARN"),
            "case {case:?}: expected the sentence to open with the submitted value, got {:?}",
            reply.message()
        );
        assert_eq!(
            described.status, 404,
            "case {case:?}: the refused create must have written nothing, got {described:?}"
        );
    }
}
