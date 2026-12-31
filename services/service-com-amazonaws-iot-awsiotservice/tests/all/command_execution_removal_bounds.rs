// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the BOUNDS `DeleteCommandExecution` admits its two members
//! inside, over the real wire path (`MultiServiceRouter::dispatch` of a restJson1
//! `DELETE /command-executions/{executionId}?targetArn=…` signed for the `iot` signing name).
//!
//! RULE: a removal whose members the MODEL admits is served — HTTP 200 with the empty body the
//! output declares — whatever this account holds under the `executionId` it names, because the
//! operation declares no not-found error at all
//! (`smithy_query(query="operation",operation="DeleteCommandExecution")`: `ConflictException`
//! 409, `InternalServerException` 500, `ThrottlingException` 400, `ValidationException` 400),
//! and a member OUTSIDE its modelled bound is refused with the modelled `ValidationException`
//! (400) naming that member. The REPORT of one execution models a not-found of its own
//! (`GetCommandExecution`: `ResourceNotFoundException` 404), so the same `executionId` that
//! leaves the removal nothing to do is answered 404 by the report — which is what makes the
//! removal's 200 the idempotent success rather than a refusal the model does not declare.
//!
//! The tables span the constraints themselves rather than one recorded case:
//!
//! * `executionId` targets `CommandExecutionId`, `@length 1..64` with
//!   `@pattern ^[a-zA-Z0-9_-]+$` (`smithy_query(query="shape",shape="CommandExecutionId")`), so
//!   the rows sit at BOTH published bounds (1 and 64 characters), inside them, across the
//!   character class the pattern admits, and one character PAST the maximum;
//! * `targetArn` targets `TargetArn`, `@length 0..2048`
//!   (`smithy_query(query="shape",shape="TargetArn")`), so the rows sit at the empty end of that
//!   bound, at a device name the model admits (`ThingName`, `@length 1..128`) and at a value
//!   filled out to the 2048-character maximum, whose device name no account could hold.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The ONE percent-encoding this crate's suites share, for the `targetArn` a command-execution
// request binds to the query string.
use crate::describe_endpoint::percent_encode;

/// The region every request in this suite is signed for.
const REGION: &str = "us-west-2";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`).
const ACCOUNT_ID: &str = "000000000000";

/// `CommandExecutionId`'s published `@length` maximum, which the refusal clause states.
const EXECUTION_ID_MAX: usize = 64;

/// `ThingName`'s published `@length` maximum: the longest device name a `/things/{thingName}`
/// request can address, so the longest one a `thing/` ARN can name a device of this account by.
const THING_NAME_MAX: usize = 128;

/// `TargetArn`'s published `@length` maximum.
const TARGET_ARN_MAX: usize = 2048;

/// The access-denied shape the layer in FRONT of this service answers a `targetArn` naming no
/// device of this account with, as `x-amzn-errortype` carries it.
const ACCESS_DENIED: &str =
    "AccessDeniedException:http://internal.amazon.com/coral/com.amazon.coral.service/";

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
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

    /// Whether this is the empty body `DeleteCommandExecutionResponse` declares (the shape has
    /// no members at all).
    fn is_the_empty_success(&self) -> bool {
        self.status == 200 && (self.body.is_null() || self.body == json!({}))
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

    async fn call(&self, method: &str, path: &str) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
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
            .body(Bytes::new())
            .expect("the request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }

    /// `DeleteCommandExecution` for `execution_id` against `target_arn`.
    async fn delete_execution(&self, execution_id: &str, target_arn: &str) -> Reply {
        self.call(
            "DELETE",
            &format!(
                "/command-executions/{execution_id}?targetArn={}",
                percent_encode(target_arn)
            ),
        )
        .await
    }

    /// `GetCommandExecution` for `execution_id` against `target_arn`.
    async fn get_execution(&self, execution_id: &str, target_arn: &str) -> Reply {
        self.call(
            "GET",
            &format!(
                "/command-executions/{execution_id}?targetArn={}",
                percent_encode(target_arn)
            ),
        )
        .await
    }
}

/// A `thing/` ARN of THIS account naming the device `thing_name`.
fn thing_arn(thing_name: &str) -> String {
    format!("arn:aws:iot:{REGION}:{ACCOUNT_ID}:thing/{thing_name}")
}

/// The clause a refusal states for an `executionId` past `CommandExecutionId`'s `@length`
/// maximum: the submitted value, the member it was bound to and the published limit.
fn too_long_clause(submitted: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at 'executionId' failed to satisfy \
         constraint: Member must have length less than or equal to {EXECUTION_ID_MAX}"
    )
}

/// RULE: every `executionId` inside `CommandExecutionId`'s modelled bound and character class is
/// a removal this service SERVES — the empty 200 — while the REPORT of the same id answers its
/// own modelled not-found, and an id one character past the bound is the modelled
/// `ValidationException` naming the member and the limit.
///
/// The rows span the bound itself (1 and 64, its published ends, plus a value inside and one
/// past the maximum) and the character class the pattern admits (letters of both cases, digits,
/// the underscore and the hyphen).
#[tokio::test]
async fn the_execution_id_bound_decides_what_the_removal_serves() {
    let shortest = "a".to_owned();
    let longest = "e".repeat(EXECUTION_ID_MAX);
    let past_the_bound = "e".repeat(EXECUTION_ID_MAX + 1);
    // (case, the executionId the request names, whether the model admits it)
    let rows: Vec<(&str, String, bool)> = vec![
        ("the shortest id the model admits", shortest, true),
        ("an id of two characters", "e7".to_owned(), true),
        (
            "an id across the modelled character class",
            "Exec_9-id-Z0".to_owned(),
            true,
        ),
        ("the longest id the model admits", longest.clone(), true),
        (
            "an id one character past the modelled maximum",
            past_the_bound.clone(),
            false,
        ),
    ];

    let target_arn = thing_arn("laser-1");
    for (case, execution_id, admitted) in rows {
        let emulator = Emulator::new();
        let removed = emulator.delete_execution(&execution_id, &target_arn).await;
        if !admitted {
            assert_eq!(
                (removed.status, removed.error_type.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: expected the modelled ValidationException for \
                 {execution_id:?}, got {removed:?}"
            );
            assert_eq!(
                removed.message(),
                too_long_clause(&execution_id),
                "case {case:?}: expected the length clause of 'executionId', got {:?}",
                removed.message()
            );
            continue;
        }
        assert!(
            removed.is_the_empty_success(),
            "case {case:?}: expected the empty 200 the model declares for {execution_id:?}, got \
             {removed:?}"
        );
        // The removal found nothing to do: the REPORT of the same id, which models a not-found
        // of its own, says so — which is what makes the 200 above the idempotent success and
        // not a refusal the model does not declare.
        let reported = emulator.get_execution(&execution_id, &target_arn).await;
        assert_eq!(
            (
                reported.status,
                reported.error_type.as_deref(),
                reported.message().as_str()
            ),
            (
                404,
                Some("ResourceNotFoundException"),
                format!("Command execution {execution_id} cannot be found.").as_str()
            ),
            "case {case:?}: expected the report's modelled not-found for {execution_id:?}, got \
             {reported:?}"
        );
    }
}

/// RULE: WHICH device a removal addresses is read off the `targetArn` alone — a value that is
/// no ARN at all is the malformed MEMBER (the modelled `ValidationException`, 400), an ARN
/// naming a device of this account is served whatever the account holds under it, and an ARN
/// whose device name no account could hold names no device of this one, which the layer in
/// front of the service refuses with its access-denied answer.
///
/// The rows span `TargetArn`'s own `@length 0..2048`: its empty end, a device name at
/// `ThingName`'s published maximum, one character past that maximum, and a value filled out to
/// the 2048-character maximum.
#[tokio::test]
async fn the_target_arn_bound_decides_which_device_the_removal_addresses() {
    /// What this service answers a `targetArn` with.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Answer {
        /// The removal is served: the empty 200.
        Served,
        /// The member is malformed: the modelled `ValidationException` naming it.
        Malformed,
        /// The value names no device of this account: the access-denied refusal in front of
        /// the service.
        NoDeviceOfThisAccount,
    }

    let longest_name = "d".repeat(THING_NAME_MAX);
    let past_the_name_bound = "d".repeat(THING_NAME_MAX + 1);
    let longest_target = {
        let prefix = thing_arn("");
        let padding = TARGET_ARN_MAX - prefix.len();
        format!("{prefix}{}", "d".repeat(padding))
    };
    assert_eq!(
        longest_target.len(),
        TARGET_ARN_MAX,
        "the longest target must sit exactly at the member's published maximum"
    );
    // (case, the targetArn the request names, what this service answers it with)
    let rows: Vec<(&str, String, Answer)> = vec![
        ("the empty value", String::new(), Answer::Malformed),
        (
            "a value that is no ARN at all",
            "laser-1".to_owned(),
            Answer::Malformed,
        ),
        (
            "a device of this account",
            thing_arn("laser-1"),
            Answer::Served,
        ),
        (
            "a device of this account at the modelled name maximum",
            thing_arn(&longest_name),
            Answer::Served,
        ),
        (
            "a device name one character past the modelled maximum",
            thing_arn(&past_the_name_bound),
            Answer::NoDeviceOfThisAccount,
        ),
        (
            "a value at the member's published maximum",
            longest_target,
            Answer::NoDeviceOfThisAccount,
        ),
        (
            "a device of another account",
            format!("arn:aws:iot:{REGION}:111122223333:thing/laser-1"),
            Answer::NoDeviceOfThisAccount,
        ),
    ];

    for (case, target_arn, expected) in rows {
        let emulator = Emulator::new();
        let reply = emulator.delete_execution("exec-1", &target_arn).await;
        match expected {
            Answer::Served => assert!(
                reply.is_the_empty_success(),
                "case {case:?}: expected the empty 200 the model declares, got {reply:?}"
            ),
            Answer::Malformed => assert_eq!(
                (
                    reply.status,
                    reply.error_type.as_deref(),
                    reply.message().as_str()
                ),
                (400, Some("ValidationException"), "Invalid targetArn"),
                "case {case:?}: expected the malformed-member refusal, got {reply:?}"
            ),
            Answer::NoDeviceOfThisAccount => {
                assert_eq!(
                    (reply.status, reply.error_type.as_deref()),
                    (403, Some(ACCESS_DENIED)),
                    "case {case:?}: expected the access-denied refusal of the target, got \
                     {reply:?}"
                );
                assert_eq!(
                    reply
                        .body
                        .get("Message")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                    "targetArn not found in account",
                    "case {case:?}: expected the target refusal's fixed sentence, got {:?}",
                    reply.body
                );
            }
        }
    }
}
