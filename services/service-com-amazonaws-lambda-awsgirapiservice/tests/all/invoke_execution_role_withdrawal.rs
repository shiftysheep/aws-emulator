// SPDX-License-Identifier: CC0-1.0

//! DELETING a function's execution role, and what the next invocation of that function does.
//!
//! RULE: Lambda assumes the function's execution role to run the function and to vend the
//! credentials the handler's own SDK signs with — "the Amazon Resource Name (ARN) of the
//! function's execution role" is what the function RUNS AS (`FunctionConfiguration$Role`) — so
//! the role is resolved AT THE INSTANT OF THE INVOCATION and not at the write that named it:
//! once the account's IAM no longer holds a role at that ARN, nothing can be assumed from it and
//! the side effect the handler would have had does not happen. An execution environment that was
//! already vended a session of the role keeps it, because deleting a role invalidates the
//! temporary credentials issued for it rather than taking them off the environment, so the
//! handler runs and every call its own SDK makes is refused by the service serving it; an
//! invocation with no such credential has nothing to run with at all and is refused outright.
//! Put a role back at that ARN and the identical invocation is served again, which is what makes
//! deleting or replacing a function's role the way an operator withdraws everything that
//! function may do.
//!
//! `Invoke` models no authorization error at all
//! (`smithy_query(query="operation", operation="Invoke")`), so the outright refusal is the AWS
//! COMMON one: HTTP 403 with the error code `AccessDeniedException`, carrying the sentence this
//! service words for a role it cannot assume.
//!
//! The rows differ along what the rule generalises over: WHICH ARN the function's role is held
//! at — a role at the account root and a role under IAM's `/service-role/` path, the two forms a
//! role ARN takes — and WHETHER the function ran while the role stood, which is what decides
//! whether its execution environment was ever vended a session of that role and so which of the
//! two answers above it gets. Every row drives all three phases of the role's lifetime: held,
//! taken away, and put back at the same ARN. Each phase asserts both halves — what the
//! invocation answered, and what the bucket the handler writes to holds on the first read after
//! that answer — because an invocation that is stopped and still writes would be no stop at all.
//!
//! Lambda, IAM, the token service that mints the role's sessions and the bucket the handler
//! writes to are the real ones, mounted on ONE engine exactly as `core/router` assembles them.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{element, iam};
use crate::event_source_mappings::{await_function_active, call, router_on, Answer};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
// The one .zip writer this crate's suites package a Python handler with.
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The runtime every function below is created with, and the module and attribute its package
/// carries the handler as.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// How long one invocation is given, as the function's own `Timeout`: well past what any run
/// needs on any host, because what is under test is whether the function ran at all.
const FUNCTION_TIMEOUT: i64 = 120;

/// The service principal a Lambda execution role lets assume it.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The name of the inline policy each role below carries the handler's one grant in.
const INLINE_POLICY: &str = "writes-the-marker";

/// The Region every request below is addressed to and signed for.
const REGION: &str = "us-east-1";

/// What the handler answers with when its write went through.
const WROTE: &str = "WROTE";

/// The bytes the handler writes under its marker key.
const MARKER_BODY: &str = "ok";

/// How Lambda words the refusal of an invocation whose function names a role it cannot assume.
/// Fixed WHOLE: the condition is the function's own and the request names no part of it.
const ROLE_NOT_ASSUMABLE: &str = "The role defined for the function cannot be assumed by Lambda.";

/// The error code and status the AWS COMMON authorization refusal is answered with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const FORBIDDEN_STATUS: u16 = 403;

/// The `FunctionError` a run reports for an exception the handler did not handle.
const UNHANDLED: &str = "Unhandled";

/// The code Amazon S3 refuses a credential that resolves to NO principal with — "the AWS access
/// key ID that you provided does not exist in our records" — which is what a session of a
/// DELETED role is. Terminal, and the opposite of `AccessDenied`: it says the credential itself
/// is not one this account accepts rather than that a grant is missing.
const UNKNOWN_CREDENTIAL_CODE: &str = "InvalidAccessKeyId";

/// The code Amazon S3 answers a read of a key a bucket does not hold.
const NO_SUCH_KEY: &str = "NoSuchKey";

/// The handler every row runs: write the marker the event names into the bucket the environment
/// carries, and answer what the write came to. The client is built INSIDE the handler, so each
/// invocation signs with the credentials its own execution environment was given.
const HANDLER_SOURCE: &str = r#"
import os

import boto3


def lambda_handler(event, context):
    objects = boto3.client("s3")
    objects.put_object(
        Bucket=os.environ["BUCKET_NAME"], Key=event["marker"], Body=b"ok"
    )
    return {"body": "WROTE", "marker": event["marker"]}
"#;

/// AWS Lambda over the SAME engine as the bucket its handlers write to, the IAM store its
/// execution roles live in and the token service their sessions are minted by — what
/// `core/router` assembles. The engine is answered beside the router, so a case can move this
/// emulator's own clock ([`past_the_withdrawal_propagation`]).
fn router_with_identity() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = router_on(&engine);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// Move this emulator's own clock PAST the span a delete takes to reach a temporary credential
/// already issued for the identity it took away
/// (`iam::state::CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS`).
///
/// The account stops holding the role at the instant of the delete, while the credentials it had
/// issued keep resolving for that span, so a case that reads the far side of that boundary
/// crosses it on the clock the going was stamped from rather than by waiting for real time.
fn past_the_withdrawal_propagation(engine: &engine::InMemoryEngine) {
    let span = ::std::time::Duration::from_secs(
        u64::try_from(
            ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::CREDENTIAL_WITHDRAWAL_PROPAGATION_SECONDS,
        )
        .expect("the propagation span is a count of seconds"),
    );
    ::service_common::clock::advance(engine, span)
        .expect("the shared in-memory engine holds a clock store");
}

/// One Amazon S3 request, path style, as the account's own credential — what a client makes.
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> (u16, String) {
    let host = format!("s3.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host.clone())
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/s3/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    (
        parts.status.as_u16(),
        String::from_utf8_lossy(&body).to_string(),
    )
}

/// Create the bucket `name`, which is where the handler's marker objects land.
async fn create_bucket(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = s3(router, "PUT", &format!("/{name}"), &[]).await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: expected CreateBucket {name:?} to be served, got {status} {created}"
    );
    format!("arn:aws:s3:::{name}")
}

/// One row: what the case is called, the IAM PATH the role is held under, whether the function
/// was INVOKED while the role still stood — which is what decides whether its execution
/// environment was ever vended a session of that role — and the names of the role, the function
/// and the bucket it writes to.
struct Row {
    case: &'static str,
    path: &'static str,
    invoked_while_held: bool,
    role: &'static str,
    function: &'static str,
    bucket: &'static str,
}

/// The rows span what the rule generalises over: the two forms a role ARN of this account takes
/// — the account root and the path AWS files a service role under — and whether the function
/// ran at all while the role stood, which is what decides whether anything of the role is left
/// to run with once it is gone.
const ROWS: [Row; 2] = [
    Row {
        case: "a role held at the account root, invoked while it stood",
        path: "/",
        invoked_while_held: true,
        role: "invoke-role-withdrawal-root",
        function: "invoke-role-withdrawal-root",
        bucket: "invoke-role-withdrawal-root",
    },
    Row {
        case: "a role held under the service-role path, never invoked while it stood",
        path: "/service-role/",
        invoked_while_held: false,
        role: "invoke-role-withdrawal-path",
        function: "invoke-role-withdrawal-path",
        bucket: "invoke-role-withdrawal-path",
    },
];

/// A trust policy letting this service assume the role, which is what makes the role one
/// `CreateFunction` accepts.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": LAMBDA_PRINCIPAL },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Create the role `name` under `path`, carrying the one grant the handler's write needs on
/// the objects of `bucket_arn`, and answer the ARN IAM persisted.
///
/// The one creator of a row's role, so the role put BACK at an ARN is created exactly as the one
/// taken away from it was.
async fn create_role(
    router: &MultiServiceRouter,
    case: &str,
    path: &str,
    name: &str,
    bucket_arn: &str,
) -> String {
    let (status, created) = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name),
            ("Path", path),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateRole {name:?} to answer 200, got {status}: {created}"
    );
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "s3:PutObject",
            "Resource": format!("{bucket_arn}/*"),
        }],
    })
    .to_string();
    let (status, written) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", INLINE_POLICY),
            ("PolicyDocument", &document),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutRolePolicy on {name:?} to answer 200, got {status}: {written}"
    );
    element(&created, "Arn")
}

/// Take the role `name` away, the way a client does it: the inline policy it carries first —
/// "you must delete the role's policies" before the role itself — and then the role.
async fn delete_role(router: &MultiServiceRouter, case: &str, name: &str) {
    let (status, dropped) = iam(
        router,
        "DeleteRolePolicy",
        &[("RoleName", name), ("PolicyName", INLINE_POLICY)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteRolePolicy on {name:?} to answer 200, got {status}: \
         {dropped}"
    );
    let (status, deleted) = iam(router, "DeleteRole", &[("RoleName", name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteRole {name:?} to answer 200, got {status}: {deleted}"
    );
    // The role is gone where a client reads it: the next `GetRole` finds nothing.
    let (status, read) = iam(router, "GetRole", &[("RoleName", name)]).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected GetRole {name:?} to report the role gone, got {status}: {read}"
    );
}

/// Create the function `name`, running as `role_arn`, carrying `bucket` as the `BUCKET_NAME`
/// variable its handler reads.
async fn create_writer(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    bucket: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Environment": { "Variables": { "BUCKET_NAME": bucket } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
}

/// Invoke `function` with the marker `marker`, the way `aws lambda invoke` does.
async fn invoke(router: &MultiServiceRouter, function: &str, marker: &str) -> Answer {
    call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        &json!({ "marker": marker }),
    )
    .await
}

/// Whether the bucket `bucket` holds the object `marker`, and what the read of it answered:
/// the first read a client makes after the invocation answered.
async fn marker_body(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    marker: &str,
) -> Option<String> {
    let (status, body) = s3(router, "GET", &format!("/{bucket}/{marker}"), &[]).await;
    if (200..300).contains(&status) {
        return Some(body);
    }
    assert!(
        body.contains(NO_SUCH_KEY),
        "case {case:?}: expected the read of {marker:?} to answer the object or \
         {NO_SUCH_KEY}, got {status} {body}"
    );
    None
}

/// Assert that the invocation RAN and its handler's write landed: the handler's own answer, and
/// the object in the bucket by the time the caller read it.
async fn assert_ran(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    answered: &Answer,
    bucket: &str,
    marker: &str,
) {
    assert_eq!(
        answered.status,
        200,
        "case {case:?} ({phase}): expected Invoke to answer 200, got {} {}",
        answered.status,
        answered.text()
    );
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?} ({phase}): the handler must run to completion, got {}",
        answered.text()
    );
    assert_eq!(
        answered.json()["body"],
        json!(WROTE),
        "case {case:?} ({phase}): expected the handler's own answer, got {}",
        answered.text()
    );
    let held = marker_body(router, case, bucket, marker).await;
    assert_eq!(
        held.as_deref(),
        Some(MARKER_BODY),
        "case {case:?} ({phase}): the handler's write must be in the bucket by the time the \
         invocation answered, got {held:?}"
    );
}

/// RULE: the function's execution role is resolved at the instant of the invocation, so once the
/// account's IAM no longer holds that role the work the handler would have done does not happen —
/// the invocation is refused outright where nothing of the role is left to run with, and where
/// the execution environment still holds the role's own credential the handler's every call is
/// refused by the service serving it — and an invocation made after a role is put back at that
/// ARN is served again.
#[tokio::test]
async fn deleting_the_execution_role_stops_the_next_invocation_and_its_side_effect() {
    let _stream = one_invocation_stream_at_a_time().await;
    let setup = "setup";
    let (router, engine) = router_with_identity();
    // One bucket, one role and one function per row, so what a row reads back is its own
    // invocation's write and nothing left over. They are created FIRST, so the windows their
    // creates opened run down together rather than one after another.
    let mut buckets: Vec<String> = Vec::new();
    for row in &ROWS {
        let bucket_arn = create_bucket(&router, setup, row.bucket).await;
        let role_arn = create_role(&router, row.case, row.path, row.role, &bucket_arn).await;
        assert!(
            role_arn.ends_with(&format!("role{}{}", row.path, row.role)),
            "case {:?}: expected the role to be held under {}, got {role_arn}",
            row.case,
            row.path
        );
        create_writer(&router, row.case, row.function, &role_arn, row.bucket).await;
        buckets.push(bucket_arn);
    }

    for (index, row) in ROWS.iter().enumerate() {
        let bucket_arn = &buckets[index];
        let bucket = row.bucket;
        let case = row.case;
        await_function_active(&router, case, row.function).await;

        // While the role stands: the invocation runs and the handler's write lands. The
        // positive control, so what the invocation after the delete comes to is about the role
        // and nothing else. The row that is never invoked while the role stands skips it, which
        // is what leaves its execution environments holding no session of the role.
        if row.invoked_while_held {
            let answered = invoke(&router, row.function, "while-held").await;
            assert_ran(
                &router,
                case,
                "while the role is held",
                &answered,
                bucket,
                "while-held",
            )
            .await;
        }

        // The role is taken away, with nothing else about the function touched. The going of
        // the role reaches the credentials it had issued one propagation span later, which this
        // case crosses on the emulator's own clock so the invocation below reads the far side
        // of that boundary.
        delete_role(&router, case, row.role).await;
        past_the_withdrawal_propagation(&engine);
        let stopped = invoke(&router, row.function, "after-delete").await;
        if row.invoked_while_held {
            // The execution environment holds the credential it was vended, which the delete
            // invalidated where principals are resolved: the handler runs and its own write is
            // refused, which the invocation reports as the function's error.
            assert_eq!(
                stopped.status,
                200,
                "case {case:?}: a run whose environment holds the role's own credential answers \
                 the handler's failure, got {} {}",
                stopped.status,
                stopped.text()
            );
            assert_eq!(
                stopped.header("x-amz-function-error").as_deref(),
                Some(UNHANDLED),
                "case {case:?}: expected the handler's own failure to be reported, got {}",
                stopped.text()
            );
            let reported = stopped
                .string("errorMessage")
                .unwrap_or_else(|| stopped.text());
            assert!(
                reported.contains(UNKNOWN_CREDENTIAL_CODE),
                "case {case:?}: expected the handler's write to be refused as a credential that \
                 resolves to nobody ({UNKNOWN_CREDENTIAL_CODE}), got {reported:?}"
            );
        } else {
            // Nothing of the role is left to run with, so there is no execution environment to
            // build and the invocation itself is refused.
            assert_eq!(
                stopped.status,
                FORBIDDEN_STATUS,
                "case {case:?}: an invocation with no credential of its execution role must be \
                 refused, got {} {}",
                stopped.status,
                stopped.text()
            );
            assert_eq!(
                stopped.error_code(),
                ACCESS_DENIED,
                "case {case:?}: expected the AWS common authorization refusal, got {}",
                stopped.text()
            );
            assert_eq!(
                stopped.string("Message"),
                Some(ROLE_NOT_ASSUMABLE.to_string()),
                "case {case:?}: expected {ROLE_NOT_ASSUMABLE:?}, got {}",
                stopped.text()
            );
        }
        let held = marker_body(&router, case, bucket, "after-delete").await;
        assert_eq!(
            held, None,
            "case {case:?}: an invocation made with no live execution role must leave no side \
             effect, got {held:?}"
        );

        // The role is put back at the same ARN, and the identical invocation is served again —
        // which is what makes what happened above track the role's existence rather than the
        // function's.
        let restored = create_role(&router, case, row.path, row.role, bucket_arn).await;
        let answered = invoke(&router, row.function, "after-restore").await;
        assert_ran(
            &router,
            case,
            "once the role is put back",
            &answered,
            bucket,
            "after-restore",
        )
        .await;
        assert!(
            restored.ends_with(&format!("role{}{}", row.path, row.role)),
            "case {case:?}: the role must be put back at the ARN it was taken from, got {restored}"
        );
    }
}
