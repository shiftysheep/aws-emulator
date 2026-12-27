// SPDX-License-Identifier: CC0-1.0

//! WHO writes the record of an asynchronous invocation Lambda gave up on, and what therefore
//! happens when that writer may not reach the destination the request names — Lambda and IAM
//! on ONE engine, with a real IAM role behind the function.
//!
//! RULE: Lambda delivers an invocation record to the destination of a
//! `FunctionEventInvokeConfig` ACTING AS the function's execution role, so the call that
//! CONFIGURES the pair refuses a destination whose writes the policies in force on that role
//! withhold, with the modelled `InvalidParameterValueException` (HTTP 400) and nothing
//! persisted, rather than storing a delivery path no record could ever reach. Delivery to a
//! destination takes every call that destination's kind needs: a queue takes one
//! (`sqs:SendMessage`), while an Amazon S3 bucket — where the record is written as an object
//! INSIDE the bucket — takes `s3:PutObject` and `s3:ListBucket` together, so a role holding
//! only one of them reaches no record there either.
//!
//! The rows differ along what the rule generalises over: the KIND of destination (an Amazon S3
//! bucket, whose delivery takes two calls, and an Amazon SQS queue, whose delivery takes one),
//! which of the calls the role's policies grant (all of them, each one alone, none at all, and
//! a grant together with an explicit deny), the ARN FORM a grant is written with (the bucket
//! itself and the object space inside it), and whether the configuration arrives on
//! `PutFunctionEventInvokeConfig` or on `UpdateFunctionEventInvokeConfig`.
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is made in, and the Region every ARN carries.
const REGION: &str = "us-east-1";

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the asynchronous-invocation configuration of a function is bound.
const EVENT_INVOKE_URI: &str = "/2019-09-25/functions";

/// The modelled 400 a refused configuration answers
/// (`smithy_query(query="operation",operation="PutFunctionEventInvokeConfig")`).
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The bucket every S3 row names as its on-failure destination, as an ARN.
const BUCKET: &str = "arn:aws:s3:::invocation-records";

/// The queue the one SQS row names, as an ARN.
const QUEUE: &str = "arn:aws:sqs:us-east-1:000000000000:invocation-records";

/// The sentence Lambda refuses a destination the execution role may not write with, written
/// out here rather than imported from the emulator so a wrong value there fails a row.
///
/// Fixed text apart from the CALL that was withheld and WHAT it would have been made on: the
/// destination's own ARN as the request carried it for the kinds whose delivery is one call on
/// it, and the service for an Amazon S3 bucket.
fn refusal_sentence(action: &str, on: &str) -> String {
    format!("The function execution role does not have permissions to call {action} on {on}")
}

/// Lambda and IAM on ONE engine: the role the destination's writes are judged against is a
/// resource of this same emulator.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 credential scope naming `signing_name` in [`REGION`]. Nothing in it is verified:
/// the harness turns request authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=not-verified"
    )
}

/// What one Lambda call answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }

    fn message(&self) -> String {
        let body = self.json();
        body.get("Message")
            .or_else(|| body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One Lambda call, over its own restJson1 routes.
async fn lambda(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", authorization("lambda"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// One awsQuery call to IAM that must be served.
async fn iam(router: &MultiServiceRouter, case: &str, action: &str, parameters: &[(&str, &str)]) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-08");
    for (name, value) in parameters {
        form.append_pair(name, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(bytes::Bytes::from(form.finish()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: IAM {action} must succeed, got {status} {answered}"
    );
}

/// The ARN of the role `name`, as IAM holds it.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// A role of `name` trusted by AWS Lambda, carrying one inline document: `granted` allowed on
/// each resource it is paired with, plus an explicit deny where the case states one.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    granted: &[(&str, &str)],
    denied: Option<(&str, &str)>,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        router,
        case,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    let mut statements: Vec<Value> = granted
        .iter()
        .map(|(action, resource)| {
            json!({ "Effect": "Allow", "Action": action, "Resource": resource })
        })
        .collect();
    if let Some((action, resource)) = denied {
        statements.push(json!({ "Effect": "Deny", "Action": action, "Resource": resource }));
    }
    // A role granted nothing at all carries no document: an empty `Statement` is not a
    // document IAM accepts, and a role with no policy is a role that may make no call.
    if !statements.is_empty() {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        iam(
            router,
            case,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "destination"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
    }
    role_arn(name)
}

/// Create a .zip function of `name` running as `role`, asserting it was stored.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str, role: &str) {
    let package: Vec<u8> = (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect();
    let answer = lambda(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(&package) },
        }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "case {case:?}: CreateFunction must be served, got {} {}",
        answer.status,
        answer.text()
    );
}

/// What a destination row grants and what it expects back.
struct Row {
    case: &'static str,
    /// The destination the configuration names in its on-failure slot.
    destination: &'static str,
    /// The `(action, resource)` pairs the role's inline document ALLOWS.
    granted: &'static [(&'static str, &'static str)],
    /// The `(action, resource)` pair it explicitly DENIES, where the row states one.
    denied: Option<(&'static str, &'static str)>,
    /// The call the refusal must name, or `None` when the configuration must be served.
    withheld: Option<&'static str>,
    /// What the refusal names that call as having been made on.
    refused_on: &'static str,
}

/// The object space INSIDE [`BUCKET`], which is what a least-privilege `s3:PutObject` grant
/// names.
const BUCKET_OBJECTS: &str = "arn:aws:s3:::invocation-records/*";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bucket whose role may list the bucket and put objects",
            granted: &[("s3:ListBucket", BUCKET), ("s3:PutObject", BUCKET_OBJECTS)],
            destination: BUCKET,
            denied: None,
            withheld: None,
            refused_on: "S3",
        },
        Row {
            case: "a bucket whose role may put objects but not list the bucket",
            granted: &[("s3:PutObject", BUCKET_OBJECTS)],
            destination: BUCKET,
            denied: None,
            withheld: Some("ListBucket"),
            refused_on: "S3",
        },
        Row {
            case: "a bucket whose role may list the bucket but not put objects",
            granted: &[("s3:ListBucket", BUCKET)],
            destination: BUCKET,
            denied: None,
            withheld: Some("PutObject"),
            refused_on: "S3",
        },
        Row {
            case: "a bucket whose role is granted nothing on it",
            granted: &[("sqs:SendMessage", QUEUE)],
            destination: BUCKET,
            denied: None,
            withheld: Some("ListBucket"),
            refused_on: "S3",
        },
        Row {
            case: "a bucket whose role is granted both calls and denied one of them",
            granted: &[("s3:ListBucket", BUCKET), ("s3:PutObject", BUCKET_OBJECTS)],
            destination: BUCKET,
            denied: Some(("s3:PutObject", BUCKET_OBJECTS)),
            withheld: Some("PutObject"),
            refused_on: "S3",
        },
        Row {
            case: "a bucket whose role is granted both calls on the bucket's whole space",
            granted: &[("s3:*", BUCKET), ("s3:*", BUCKET_OBJECTS)],
            destination: BUCKET,
            denied: None,
            withheld: None,
            refused_on: "S3",
        },
        Row {
            case: "a queue whose role may send to it, the one-call kind",
            granted: &[("sqs:SendMessage", QUEUE)],
            destination: QUEUE,
            denied: None,
            withheld: None,
            refused_on: QUEUE,
        },
        Row {
            case: "a queue whose role may not send to it",
            granted: &[("s3:PutObject", BUCKET_OBJECTS)],
            destination: QUEUE,
            denied: None,
            withheld: Some("SendMessage"),
            refused_on: QUEUE,
        },
    ]
}

/// RULE: a `FunctionEventInvokeConfig` naming a destination the function's execution role
/// cannot write is refused at CONFIGURE time, and one it can write is served — on both the
/// operations that write such a configuration.
#[tokio::test]
async fn an_event_invoke_destination_is_authorized_against_the_execution_role() {
    let router = emulator();
    for (index, row) in rows().iter().enumerate() {
        let name = format!("destination-{index}");
        let role = given_role(&router, row.case, &name, row.granted, row.denied).await;
        given_function(&router, row.case, &name, &role).await;

        // A configuration naming no destination at all, so the UPDATE below has one to
        // change: that operation changes an existing configuration and creates none.
        let created = lambda(
            &router,
            "PUT",
            &format!("{EVENT_INVOKE_URI}/{name}/event-invoke-config"),
            &json!({ "MaximumRetryAttempts": 1 }),
        )
        .await;
        assert_eq!(
            created.status,
            200,
            "case {:?}: the destinationless configuration must be served, got {} {}",
            row.case,
            created.status,
            created.text()
        );

        let body = json!({
            "DestinationConfig": { "OnFailure": { "Destination": row.destination } },
        });
        for (operation, method) in [
            ("PutFunctionEventInvokeConfig", "PUT"),
            ("UpdateFunctionEventInvokeConfig", "POST"),
        ] {
            let answer = lambda(
                &router,
                method,
                &format!("{EVENT_INVOKE_URI}/{name}/event-invoke-config"),
                &body,
            )
            .await;
            match row.withheld {
                Some(call) => {
                    assert_eq!(
                        (answer.status, answer.error_code(), answer.message()),
                        (
                            400,
                            INVALID_PARAMETER.to_string(),
                            refusal_sentence(call, row.refused_on)
                        ),
                        "case {:?}: {operation} answered {}",
                        row.case,
                        answer.text()
                    );
                }
                None => assert_eq!(
                    answer.status,
                    200,
                    "case {:?}: {operation} must be served, got {} {}",
                    row.case,
                    answer.status,
                    answer.text()
                ),
            }
        }

        // What the function HOLDS: the destination only where the configuration was served,
        // so a refusal that persisted the path anyway fails here.
        let read = lambda(
            &router,
            "GET",
            &format!("{EVENT_INVOKE_URI}/{name}/event-invoke-config"),
            &Value::Null,
        )
        .await;
        let held = read
            .json()
            .get("DestinationConfig")
            .and_then(|config| config.get("OnFailure"))
            .and_then(|slot| slot.get("Destination"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let expected = match row.withheld {
            Some(_) => None,
            None => Some(row.destination.to_string()),
        };
        assert_eq!(
            held,
            expected,
            "case {:?}: the stored on-failure destination must be {expected:?}, got {held:?} in \
             {}",
            row.case,
            read.text()
        );
    }
}
