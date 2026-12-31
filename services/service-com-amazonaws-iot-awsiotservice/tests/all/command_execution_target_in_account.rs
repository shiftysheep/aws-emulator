// SPDX-License-Identifier: CC0-1.0

//! WHICH `targetArn` a command-execution request may address, end to end over the wire —
//! `GET`/`DELETE /command-executions/{executionId}?targetArn=…` through the same router the
//! emulator serves from.
//!
//! RULE: a command-execution request addresses a device of the caller's own account, and
//! WHICH device its `targetArn` names is decided by the ARN alone. A value that is no ARN at
//! all carries no account to read it in and is the modelled `ValidationException` (HTTP 400)
//! naming the member, on either operation.
//!
//! A REMOVAL is authorized against the device it deletes from, so `DeleteCommandExecution`
//! refuses every value that names a device OUTSIDE this account — another account's ARN,
//! another service's, another IoT resource type's and a `thing/` ARN whose name no
//! `/things/{thingName}` request could address — on the ARN
//! itself, ahead of the request's own
//! members: HTTP 403 with the access-denied shape the layer in front of the service renders
//! and its fixed sentence, which is not one of the errors this operation models
//! (`smithy_query(query="operation",operation="DeleteCommandExecution")`:
//! `ConflictException`, `InternalServerException`, `ThrottlingException`,
//! `ValidationException`) because it is that layer's answer rather than a handler's. A device
//! of THIS account is the caller's to address whatever the account holds under that name, and
//! an `executionId` it
//! holds nothing under leaves the removal nothing to do: the modelled success, HTTP 200 with
//! the empty body, the operation modelling no not-found error.
//!
//! The REPORT of one execution takes no such decision: it models no access-denied error, so
//! every one of those values is a device this account holds no execution of, answered with
//! the modelled 404 for the `executionId` — and an `executionId` the model itself refuses is
//! answered as the constraint violation it is.
//!
//! The rows span what the rule generalises over: what the account holds of the device (a
//! registered thing, a device only an execution addresses, neither), which end of the ARN
//! differs (account, partition, service, resource type, the device name's own form), whether
//! the `executionId` satisfies its modelled pattern, and both operations that bind the
//! member. Each row asserts the status, the error code and the whole sentence, naming the
//! case and the actual answer.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use service_common::iot_job_executions::{now_epoch_seconds, JobExecutionRecord, JobExecutionStore};
use smithy_server_runtime::MultiServiceRouter;

use crate::describe_endpoint::percent_encode;

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The whole sentence a value that is no ARN at all is refused with, under the modelled
/// lowercase `message` member.
const INVALID_TARGET_MESSAGE: &str = "Invalid targetArn";

/// An `executionId` of the form `CommandExecutionId` admits (`@length 1..64`,
/// `@pattern ^[a-zA-Z0-9_-]+$`).
const WELL_FORMED_EXECUTION_ID: &str = "execution-0001";

/// An `executionId` that violates that pattern, so a request carrying it is refused on the
/// member whatever the target beside it names. A dot rather than a path separator: the
/// member is a path label, so a value carrying `/` would address another route entirely.
const MALFORMED_EXECUTION_ID: &str = "execution.0001";

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The refusal's sentence, whichever case the member carrying it is spelled in: the
    /// modelled errors of this service use `message`, and the access-denied answer the
    /// capitalised `Message`.
    fn sentence(&self) -> String {
        for member in ["Message", "message"] {
            if let Some(text) = self.body.get(member).and_then(Value::as_str) {
                return text.to_string();
            }
        }
        String::new()
    }

    fn code(&self) -> &str {
        self.error_code.as_deref().unwrap_or_default()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, with the
/// engine kept so a row can seed the SHARED execution store the way the IoT Jobs data plane's
/// `StartCommandExecution` writes it.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0000"
                ),
            )
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateThing`, so the account's registry holds a device of that name.
    async fn create_thing(&self, thing_name: &str) {
        let reply = self
            .call("POST", &format!("/things/{thing_name}"), Some(&json!({})))
            .await;
        assert_eq!(
            reply.status, 200,
            "the device {thing_name} must be creatable, got {reply:?}"
        );
    }

    /// Enqueue one execution against `thing_name` in the SHARED store, the way the Jobs data
    /// plane's start writes it — the one way a device the registry does not hold becomes a
    /// device this account holds something of.
    fn start_execution_against(&self, thing_name: &str, execution_id: &str) {
        let mut record = JobExecutionRecord::queued(
            execution_id.to_string(),
            thing_name.to_string(),
            Some(
                json!({
                    "commandArn": format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:command/reboot"),
                    "parameters": {},
                })
                .to_string(),
            ),
            now_epoch_seconds(),
        );
        record.command_arn = Some(format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:command/reboot"));
        let store = self.engine.state::<JobExecutionStore>();
        let mut store = store.lock();
        store
            .try_insert_execution(record)
            .unwrap_or_else(|why| panic!("seeding execution {execution_id}: {why}"));
    }

    async fn get_execution(&self, execution_id: &str, target_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/command-executions/{execution_id}?targetArn={}",
                percent_encode(target_arn)
            ),
            None,
        )
        .await
    }

    async fn delete_execution(&self, execution_id: &str, target_arn: &str) -> Reply {
        self.call(
            "DELETE",
            &format!(
                "/command-executions/{execution_id}?targetArn={}",
                percent_encode(target_arn)
            ),
            None,
        )
        .await
    }
}

/// A thing ARN of this account in [`REGION`].
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}")
}

/// Assert `reply` is the modelled success a delete with nothing to remove answers: the status
/// the model declares, no error code and the empty body.
fn assert_nothing_to_delete(reply: &Reply, case: &str) {
    assert_eq!(
        (reply.status, reply.code()),
        (200, ""),
        "case {case:?}: expected the modelled success, got {reply:?}"
    );
    assert_eq!(
        reply.sentence(),
        String::new(),
        "case {case:?}: expected no sentence at all, got {:?}",
        reply.sentence()
    );
}

/// Assert `reply` is the authorization refusal the REMOVAL answers a target outside this
/// account with: HTTP 403, the access-denied shape the layer in front of the service renders,
/// and that layer's fixed sentence under the capitalised `Message`.
fn assert_target_refused(reply: &Reply, case: &str) {
    assert_eq!(
        (reply.status, reply.code()),
        (
            403,
            "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/"
        ),
        "case {case:?}: expected the access-denied refusal of the target, got {reply:?}"
    );
    assert_eq!(
        reply.sentence(),
        "targetArn not found in account",
        "case {case:?}: expected the target refusal's fixed sentence, got {:?}",
        reply.sentence()
    );
}

/// Assert `reply` is the modelled refusal of the `executionId` MEMBER, which a delete answers
/// whatever its target names.
fn assert_malformed_execution_id(reply: &Reply, case: &str) {
    assert_eq!(
        (reply.status, reply.code()),
        (400, "ValidationException"),
        "case {case:?}: expected the member's own constraint failure, got {reply:?}"
    );
}

/// Assert `reply` is the modelled not-found for `execution_id`, with nothing of the target in
/// its sentence.
fn assert_execution_not_found(reply: &Reply, case: &str, execution_id: &str, target_arn: &str) {
    assert_eq!(
        (reply.status, reply.code()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected the modelled not-found, got {reply:?}"
    );
    let expected = format!("Command execution {execution_id} cannot be found.");
    assert_eq!(
        reply.sentence(),
        expected,
        "case {case:?}: expected the sentence {expected:?}, got {:?}",
        reply.sentence()
    );
    assert!(
        !reply.sentence().contains(target_arn),
        "case {case:?}: the sentence names the executionId and no part of the target, got {:?}",
        reply.sentence()
    );
}

/// RULE: a `targetArn` that can name no device of this account is a device the REMOVAL may
/// not address at all, so the removal is refused on the ARN ahead of the request's own
/// members, whatever the `executionId` looks like, while the REPORT — which takes no such
/// decision — answers the modelled not-found for an `executionId` the model admits and the
/// constraint violation for one it does not.
#[tokio::test]
async fn a_target_that_names_no_device_of_the_account_is_refused_on_the_arn() {
    let emulator = Emulator::new();
    // One device the registry holds and one only an execution addresses, so every row below
    // is about the ARN the request carried rather than about an empty account.
    emulator.create_thing("registered-device").await;
    emulator.start_execution_against("addressed-device", WELL_FORMED_EXECUTION_ID);

    // (case, the targetArn, the executionId)
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a thing ARN of another account".to_string(),
            format!("arn:aws:iot:{REGION}:111122223333:thing/registered-device"),
            WELL_FORMED_EXECUTION_ID,
        ),
        (
            // The target the removal may not address is read BEFORE the request's own
            // members, so the executionId's modelled pattern is not what answers its delete.
            "the same ARN, with an executionId outside its modelled pattern".to_string(),
            format!("arn:aws:iot:{REGION}:111122223333:thing/registered-device"),
            MALFORMED_EXECUTION_ID,
        ),
        (
            "another service's ARN with a thing resource".to_string(),
            format!("arn:aws:s3:{REGION}:{ACCOUNT_ID}:thing/registered-device"),
            WELL_FORMED_EXECUTION_ID,
        ),
        (
            "another IoT resource type of this account".to_string(),
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thinggroup/fleet"),
            WELL_FORMED_EXECUTION_ID,
        ),
        (
            "a thing ARN carrying no device name".to_string(),
            format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/"),
            WELL_FORMED_EXECUTION_ID,
        ),
    ];

    for (case, target_arn, execution_id) in rows {
        let read = emulator.get_execution(execution_id, &target_arn).await;
        if execution_id == MALFORMED_EXECUTION_ID {
            // No target decision stands in front of the REPORT, so the model's own refusal
            // of the member is what answers it.
            assert_eq!(
                (read.status, read.code()),
                (400, "ValidationException"),
                "case {case:?}: GetCommandExecution answers the member's own constraint, got \
                 {read:?}"
            );
        } else {
            assert_execution_not_found(
                &read,
                &format!("GetCommandExecution: {case}"),
                execution_id,
                &target_arn,
            );
        }
        let deleted = emulator.delete_execution(execution_id, &target_arn).await;
        let deleted_case = format!("DeleteCommandExecution: {case}");
        assert_target_refused(&deleted, &deleted_case);
    }
}

/// RULE: an ARN of this account's own form naming a device the account holds NOTHING of is
/// still a device the REMOVAL may delete from — it is the caller's to address — so the removal
/// is served and leaves nothing to remove, while the REPORT reaches the execution store and
/// refuses the `executionId` as the modelled not-found; where that member is outside its
/// modelled pattern either operation answers the constraint violation it is.
#[tokio::test]
async fn a_device_the_account_holds_nothing_of_is_read_from_and_served_by_the_removal() {
    let emulator = Emulator::new();
    emulator.create_thing("registered-device").await;
    emulator.start_execution_against("addressed-device", WELL_FORMED_EXECUTION_ID);

    let target_arn = thing_arn("device-nobody-created");
    let reported = emulator
        .get_execution(WELL_FORMED_EXECUTION_ID, &target_arn)
        .await;
    assert_eq!(
        (reported.status, reported.code()),
        (404, "ResourceNotFoundException"),
        "a report of an execution no device holds is the modelled not-found, got {reported:?}"
    );
    assert_eq!(
        reported.sentence(),
        format!("Command execution {WELL_FORMED_EXECUTION_ID} cannot be found."),
        "the sentence names the executionId the request carried, got {:?}",
        reported.sentence()
    );

    // The member's own constraint is what refuses the report whose `executionId` is outside
    // the modelled pattern: no target refusal stands in front of it here.
    let malformed = emulator
        .get_execution(MALFORMED_EXECUTION_ID, &target_arn)
        .await;
    assert_malformed_execution_id(&malformed, "GetCommandExecution with a malformed id");

    // The REMOVAL addresses a device of this account whatever it holds under that name: an
    // `executionId` the model admits leaves nothing to remove, and one outside its modelled
    // pattern is the member's own constraint failure.
    let deleted = emulator
        .delete_execution(WELL_FORMED_EXECUTION_ID, &target_arn)
        .await;
    assert_nothing_to_delete(
        &deleted,
        "DeleteCommandExecution on a device nothing was created for",
    );
    let refused = emulator
        .delete_execution(MALFORMED_EXECUTION_ID, &target_arn)
        .await;
    assert_malformed_execution_id(&refused, "DeleteCommandExecution with a malformed id");
}

/// RULE, the other side: a device the account DOES hold something of is addressed, and the
/// answer is then the execution store's — as it is for every other device.
#[tokio::test]
async fn a_target_the_account_holds_is_addressed() {
    let emulator = Emulator::new();
    emulator.create_thing("registered-device").await;
    emulator.start_execution_against("addressed-device", WELL_FORMED_EXECUTION_ID);

    // (case, the device the ARN names, the executionId, whether that device holds it)
    let rows: [(&str, &str, &str, bool); 3] = [
        (
            "a registered device holding no such execution",
            "registered-device",
            "execution-nobody-started",
            false,
        ),
        (
            "a device the registry does not hold, holding the execution a start addressed",
            "addressed-device",
            WELL_FORMED_EXECUTION_ID,
            true,
        ),
        (
            "that same device, asked for an execution it holds nothing under",
            "addressed-device",
            "execution-nobody-started",
            false,
        ),
    ];

    for (case, thing_name, execution_id, holds) in rows {
        let target_arn = thing_arn(thing_name);
        let read = emulator.get_execution(execution_id, &target_arn).await;
        if holds {
            assert_eq!(
                read.status, 200,
                "case {case:?}: the execution the account holds must be reported, got {read:?}"
            );
            assert_eq!(
                read.body.get("targetArn").and_then(Value::as_str),
                Some(target_arn.as_str()),
                "case {case:?}: the report echoes the targetArn it was asked for, got {read:?}"
            );
        } else {
            assert_eq!(
                (read.status, read.code()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: an executionId the device holds nothing under is the modelled \
                 not-found, got {read:?}"
            );
        }

        // The DELETE resolves the same target: an executionId the device holds nothing under
        // leaves nothing to remove.
        let deleted = emulator.delete_execution("execution-nobody-started", &target_arn).await;
        assert_nothing_to_delete(&deleted, case);
    }
}

/// RULE: a value that is no ARN at all carries no account to read it in, so it is the modelled
/// constraint failure naming the member.
#[tokio::test]
async fn a_target_that_is_no_arn_is_the_modelled_refusal() {
    let emulator = Emulator::new();
    emulator.create_thing("registered-device").await;

    for case in [
        "registered-device",
        "arn:::::",
        "arn:aws:iot",
        "not an arn at all",
    ] {
        let read = emulator.get_execution(WELL_FORMED_EXECUTION_ID, case).await;
        assert_eq!(
            (read.status, read.code()),
            (400, "ValidationException"),
            "case {case:?}: a value that is no ARN is the modelled 400, got {read:?}"
        );
        assert_eq!(
            read.sentence(),
            INVALID_TARGET_MESSAGE,
            "case {case:?}: expected the sentence {INVALID_TARGET_MESSAGE:?}, got {:?}",
            read.sentence()
        );
    }
}
