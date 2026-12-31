// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the VALIDATION of an infrastructure configuration's `snsTopicArn`:
//! the notification Image Builder publishes to the topic, and what Amazon SNS's answer to that
//! publish decides about the request.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, this service's front door and the handlers — with the emulator's own Amazon
//! SNS and Amazon SQS mounted beside imagebuilder on one engine, the way the assembled emulator
//! runs them, so the topic a client created with `CreateTopic` is the topic Image Builder
//! publishes to and the queue a client subscribed to it is what observes the publish.
//!
//! The rule under test: a member documented as naming a resource ANOTHER service owns, which
//! that service validates by exercising a PERMISSION on it, is validated by really making that
//! call on the caller's behalf before anything is written — and when the owning service refuses
//! the call, the request is refused as that parameter's value, stating the sentence that
//! service refused it with. `snsTopicArn` is such a member: "Image Builder validates the topic
//! when you create or update the configuration. You must have permission to publish to the
//! topic."
//! (`smithy_query(query="doc",shape="CreateInfrastructureConfigurationRequest",\
//! member="snsTopicArn")`).
//!
//! The rows span what the rule generalises over: which operation carried the value (the create
//! that mints a configuration and the update that replaces one), and what Amazon SNS answers
//! about the topic (it takes the publish, it refuses it as unauthorized, it reports no such
//! topic). The accepted rows are in the same table as the refused ones, so the refusal is not
//! what every row would answer.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::absent_sns_topic_refusal::element;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The error a value this service cannot accept for a parameter is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The member the validated value arrives in, as the API addresses it.
const MEMBER: &str = "snsTopicArn";

/// The instance profile every request here names. No IAM is mounted beside these services, so
/// nothing answers whether it exists and nothing about it is refused — which is what leaves each
/// row's outcome decided by the topic it named.
const PROFILE: &str = "EC2InstanceProfileForImageBuilder";

/// One emulator: imagebuilder, Amazon SNS and Amazon SQS on a single shared engine behind the
/// production router.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// Status, parsed body and the error shape the header names, for one imagebuilder call.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value, String) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header("authorization", authorization("imagebuilder"));
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    let request = builder.body(payload).expect("a well-formed test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(shape_name)
        .unwrap_or_default();
    let raw = response.into_body();
    let parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    (status, parsed, error_type)
}

/// The `Authorization` header every call here carries: one credential, so every service decides
/// each of these calls for the SAME caller.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The shape name a discriminator value names, without its namespace or locator.
fn shape_name(raw: &str) -> String {
    raw.rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// One `awsQuery` Amazon SNS action: `POST /` with the parameters in the form body, each value
/// percent-encoded so a policy document rides it unchanged.
async fn sns(
    router: &MultiServiceRouter,
    action: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (key, value) in parameters {
        body.push_str(&format!("&{key}={}", form_encoded(value)));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://sns.amazonaws.com/")
        .header("host", format!("sns.{REGION}.amazonaws.com"))
        .header("authorization", authorization("sns"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed Amazon SNS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.body()).to_string();
    (status, body)
}

/// `value` as one `application/x-www-form-urlencoded` parameter value.
fn form_encoded(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// One `awsJson1_0` Amazon SQS call that must succeed, answering its parsed body.
async fn sqs(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs"))
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon SQS request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "setup: {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A topic `name`, with the ARN Amazon SNS answered for it and the policy Amazon SNS generates
/// for a topic whose owner has set none.
async fn given_topic(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = sns(router, "CreateTopic", &[("Name", name)]).await;
    assert_eq!(
        status, 200,
        "setup: CreateTopic {name:?} must answer 200, got {status} with {body}"
    );
    element(&body, "TopicArn")
        .unwrap_or_else(|| panic!("setup: CreateTopic {name:?} answered no TopicArn: {body}"))
}

/// Write `policy` as the `Policy` attribute of the topic `arn`.
async fn set_topic_policy(router: &MultiServiceRouter, arn: &str, policy: &str) {
    let (status, body) = sns(
        router,
        "SetTopicAttributes",
        &[
            ("TopicArn", arn),
            ("AttributeName", "Policy"),
            ("AttributeValue", policy),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: SetTopicAttributes on {arn:?} must answer 200, got {status} with {body}"
    );
}

/// A topic policy that explicitly DENIES every principal the publish — the topic a caller may
/// not publish to.
fn deny_publish(topic_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "DenyEveryPublish",
            "Effect": "Deny",
            "Principal": {"AWS": "*"},
            "Action": "SNS:Publish",
            "Resource": topic_arn,
        }],
    })
    .to_string()
}

/// A queue called `name`, subscribed to `topic_arn` with the policy AWS documents for a queue an
/// SNS topic delivers to, and no filter policy, so it observes every notification published to
/// that topic. Answers the queue's URL.
async fn given_subscribed_queue(
    router: &MultiServiceRouter,
    name: &str,
    topic_arn: &str,
) -> String {
    given_filtering_queue(router, name, topic_arn, None).await
}

/// The same queue and subscription, with `filter_policy` written as the subscription's own
/// `FilterPolicy` where one is given — the attribute-keyed filter a client routes Image Builder
/// notifications with. Answers the queue's URL.
async fn given_filtering_queue(
    router: &MultiServiceRouter,
    name: &str,
    topic_arn: &str,
    filter_policy: Option<&Value>,
) -> String {
    let created = sqs(router, "CreateQueue", &json!({ "QueueName": name })).await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: CreateQueue {name:?} answered no QueueUrl: {created}"))
        .to_string();
    let attributes = sqs(
        router,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: {name:?} reported no QueueArn: {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowSNSDelivery",
            "Effect": "Allow",
            "Principal": {"Service": "sns.amazonaws.com"},
            "Action": "sqs:SendMessage",
            "Resource": queue_arn,
        }],
    })
    .to_string();
    sqs(
        router,
        "SetQueueAttributes",
        &json!({ "QueueUrl": url, "Attributes": {"Policy": policy} }),
    )
    .await;
    let document = filter_policy.map(Value::to_string);
    let mut parameters: Vec<(&str, &str)> = vec![
        ("TopicArn", topic_arn),
        ("Protocol", "sqs"),
        ("Endpoint", &queue_arn),
    ];
    if let Some(document) = document.as_deref() {
        parameters.push(("Attributes.entry.1.key", "FilterPolicy"));
        parameters.push(("Attributes.entry.1.value", document));
    }
    let (status, body) = sns(router, "Subscribe", &parameters).await;
    assert_eq!(
        status, 200,
        "setup: Subscribe {name:?} must answer 200, got {status} with {body}"
    );
    url
}

/// Every notification waiting on the queue at `url`: the `Message` each envelope carries,
/// parsed, beside the `MessageAttributes` map that envelope was published with.
async fn drain(router: &MultiServiceRouter, url: &str) -> Vec<(Value, Value)> {
    let received = sqs(
        router,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let body: Value = serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                .unwrap_or_else(|error| panic!("a notification body must be JSON: {error}"));
            let text = body["Message"].as_str().unwrap_or_default().to_string();
            let published: Value =
                serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text));
            let attributes = body
                .get("MessageAttributes")
                .cloned()
                .unwrap_or(Value::Null);
            (published, attributes)
        })
        .collect()
}

/// The name the one attribute of this event class is published under.
const ATTRIBUTE_NAME: &str = "EC2ImageBuilder";

/// The fixed text that attribute carries, which states what the publish is for.
const ATTRIBUTE_VALUE: &str = "Validating SNS Topic publish permissions";

/// The message attributes Image Builder publishes a validation notification with: the one
/// attribute of this event class, whose name, type and value are the same fixed text for every
/// validating operation and every request.
fn validation_attributes() -> Value {
    json!({
        ATTRIBUTE_NAME: {
            "Type": "String",
            "Value": ATTRIBUTE_VALUE,
        },
    })
}

/// The ARN a configuration named `name` carries in [`REGION`].
fn configuration_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:infrastructure-configuration/{name}")
}

/// An ARN for a topic `name` that nothing created, in the form the member's
/// `@pattern ^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$` admits.
fn absent_topic_arn(name: &str) -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:{name}")
}

/// `GetInfrastructureConfiguration` for `arn`.
async fn read(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    let (status, body, _) = call(
        router,
        "GET",
        &format!("/GetInfrastructureConfiguration?infrastructureConfigurationArn={arn}"),
        None,
    )
    .await;
    (status, body)
}

/// The operation a row carries its `snsTopicArn` in — both the ones whose documentation says the
/// topic is validated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Carrier {
    /// `PUT /CreateInfrastructureConfiguration`, which mints a configuration.
    Create,
    /// `PUT /UpdateInfrastructureConfiguration`, which replaces a stored one.
    Update,
}

impl Carrier {
    /// The operation's own name, which is what its validation event is named for.
    fn operation(self) -> &'static str {
        match self {
            Self::Create => "CreateInfrastructureConfiguration",
            Self::Update => "UpdateInfrastructureConfiguration",
        }
    }

    /// The operation named as a configuration NAME may be written, so a row's own
    /// configuration is addressed by the ARN its normalized name carries.
    fn slug(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
        }
    }
}

/// The notification Image Builder publishes while validating a topic for `operation`.
fn validation_notification(operation: &str) -> Value {
    json!({
        "name": format!(
            "EC2 Image Builder: {operation} - Validating caller SNS Topic publish permissions."
        ),
    })
}

/// RULE: a configuration naming a topic the caller may publish to is accepted, and the
/// validation Image Builder performed is the PUBLISH — so every subscriber of that topic
/// receives the notification of this operation's validation event, body and message attribute
/// alike, once per validating call and never for a request that named no topic at all.
///
/// The rows differ along which operation carried the value and whether it carried one at all,
/// and the queue is drained after each row, so every row answers for the notifications ITS own
/// call published.
#[tokio::test]
async fn validating_the_topic_publishes_this_operation_s_validation_event() {
    let router = emulator();
    let topic = given_topic(&router, "image-builder-validation-events").await;
    let queue = given_subscribed_queue(&router, "image-builder-validation-queue", &topic).await;

    // The configuration the update rows replace, minted by the first row itself.
    let target_name = "validation-publish-target";
    let target = configuration_arn(target_name);

    // (case, the operation, whether the request names the topic, what the queue must then hold)
    let rows: &[(&str, Carrier, bool, bool)] = &[
        (
            "the create that mints the configuration",
            Carrier::Create,
            true,
            true,
        ),
        (
            "the update that replaces it",
            Carrier::Update,
            true,
            true,
        ),
        (
            "a create naming no topic at all",
            Carrier::Create,
            false,
            false,
        ),
        (
            "an update naming no topic at all",
            Carrier::Update,
            false,
            false,
        ),
    ];

    for (index, (case, carrier, names_the_topic, publishes)) in rows.iter().enumerate() {
        let name = format!("validation-publish-row-{index}");
        let token = format!("vptok-{index}");
        let mut body = match carrier {
            Carrier::Create => json!({
                "name": if index == 0 { target_name.to_string() } else { name },
                "instanceProfileName": PROFILE,
                "clientToken": token,
            }),
            Carrier::Update => json!({
                "infrastructureConfigurationArn": target,
                "instanceProfileName": PROFILE,
                "clientToken": token,
            }),
        };
        if *names_the_topic {
            body["snsTopicArn"] = Value::String(topic.clone());
        }
        let uri = match carrier {
            Carrier::Create => "/CreateInfrastructureConfiguration",
            Carrier::Update => "/UpdateInfrastructureConfiguration",
        };
        let (status, answered, _) = call(&router, "PUT", uri, Some(&body)).await;
        assert_eq!(
            status, 200,
            "case {case:?} on {carrier:?}: the request must be accepted, got {status} with \
             {answered}"
        );

        let expected: Vec<(Value, Value)> = if *publishes {
            vec![(
                validation_notification(carrier.operation()),
                validation_attributes(),
            )]
        } else {
            Vec::new()
        };
        let seen = drain(&router, &queue).await;
        assert_eq!(
            seen, expected,
            "case {case:?} on {carrier:?}: expected {expected:?} on the subscribed queue, got \
             {seen:?}"
        );
    }

    // The accepted writes are what the read reports, so the validation did not cost the
    // configuration the topic it named: the last row cleared it by naming none.
    let (status, read_back) = read(&router, &target).await;
    assert_eq!(
        status, 200,
        "the configuration must read back, got {status} with {read_back}"
    );
    assert_eq!(
        read_back["infrastructureConfiguration"]["instanceProfileName"]
            .as_str()
            .unwrap_or_default(),
        PROFILE,
        "the configuration must report what the last accepted write stored, got {read_back}"
    );
}

/// RULE: when Amazon SNS REFUSES the validation publish — because no topic exists under the ARN,
/// or because the documents in force do not let this caller publish to it — the request is
/// refused as that parameter's value, HTTP 400 `InvalidParameterValueException`, stating the
/// SENTENCE Amazon SNS refused that publish with; and the refused request writes nothing.
#[tokio::test]
async fn a_publish_amazon_sns_refuses_refuses_the_request_in_its_own_words() {
    let router = emulator();
    let denying = given_topic(&router, "image-builder-denied-events").await;
    set_topic_policy(&router, &denying, &deny_publish(&denying)).await;
    let absent = absent_topic_arn("image-builder-events-never");
    let publishable = given_topic(&router, "image-builder-accepted-events").await;

    // The configuration the update rows replace, created with the topic that takes the publish —
    // so each refusal below is about the value that request carried.
    let target_name = "refused-publish-target";
    let target = configuration_arn(target_name);
    let (status, created, _) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": target_name,
            "instanceProfileName": PROFILE,
            "snsTopicArn": publishable,
            "clientToken": "rptok-setup",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} with {created}"
    );

    // (case, the topic the row names) — the two answers Amazon SNS decides such a publish with.
    let topics: &[(&str, &str)] = &[
        ("a topic whose policy denies the caller the publish", &denying),
        ("an ARN nothing ever created", &absent),
    ];
    for carrier in [Carrier::Create, Carrier::Update] {
        for (index, (case, topic)) in topics.iter().enumerate() {
            // What Amazon SNS itself answers the same publish with, asked over its own wire by
            // the same caller: the sentence the refusal below has to state.
            let (status, answered) = sns(
                &router,
                "Publish",
                &[
                    ("TopicArn", topic),
                    (
                        "Message",
                        &validation_notification(carrier.operation()).to_string(),
                    ),
                ],
            )
            .await;
            assert_ne!(
                status, 200,
                "case {case:?} on {carrier:?}: Amazon SNS must refuse the publish, got \
                 {status} with {answered}"
            );
            let sentence = element(&answered, "Message").unwrap_or_else(|| {
                panic!("case {case:?} on {carrier:?}: Amazon SNS stated no message: {answered}")
            });
            let expected =
                format!("The value supplied for parameter '{MEMBER}' is not valid. {sentence}");

            let name = format!("refused-publish-row-{}-{index}", carrier.slug());
            let token = format!("rptok-{}-{index}", carrier.slug());
            let (status, body, error_type) = match carrier {
                Carrier::Create => {
                    call(
                        &router,
                        "PUT",
                        "/CreateInfrastructureConfiguration",
                        Some(&json!({
                            "name": name,
                            "instanceProfileName": PROFILE,
                            "snsTopicArn": topic,
                            "clientToken": token,
                        })),
                    )
                    .await
                }
                Carrier::Update => {
                    call(
                        &router,
                        "PUT",
                        "/UpdateInfrastructureConfiguration",
                        Some(&json!({
                            "infrastructureConfigurationArn": target,
                            "instanceProfileName": PROFILE,
                            "snsTopicArn": topic,
                            "clientToken": token,
                        })),
                    )
                    .await
                }
            };

            assert_eq!(
                status, 400,
                "case {case:?} on {carrier:?}: expected HTTP 400, got {status} with {body}"
            );
            let code = body
                .get("__type")
                .and_then(Value::as_str)
                .map(shape_name)
                .unwrap_or_default();
            assert_eq!(
                code, INVALID_PARAMETER_VALUE,
                "case {case:?} on {carrier:?}: expected $.__type {INVALID_PARAMETER_VALUE:?}, got \
                 {code:?}"
            );
            assert_eq!(
                error_type, INVALID_PARAMETER_VALUE,
                "case {case:?} on {carrier:?}: expected x-amzn-errortype \
                 {INVALID_PARAMETER_VALUE:?}, got {error_type:?}"
            );
            let message = body.get("message").and_then(Value::as_str).unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?} on {carrier:?}: expected the message {expected:?}, got {message:?}"
            );

            // Nothing of the store changed: a refused create minted no configuration, and a
            // refused update left the stored one reporting the topic it already had.
            match carrier {
                Carrier::Create => {
                    let (status, missing) = read(&router, &configuration_arn(&name)).await;
                    assert_eq!(
                        status, 404,
                        "case {case:?} on {carrier:?}: a refused create must store nothing, got \
                         {status} with {missing}"
                    );
                }
                Carrier::Update => {
                    let (status, read_back) = read(&router, &target).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?} on {carrier:?}: the configuration must read back, got \
                         {status} with {read_back}"
                    );
                    let reported = read_back["infrastructureConfiguration"]["snsTopicArn"]
                        .as_str()
                        .unwrap_or_default();
                    assert_eq!(
                        reported, publishable,
                        "case {case:?} on {carrier:?}: expected the stored topic \
                         {publishable:?}, got {reported:?}"
                    );
                }
            }
        }
    }
}

/// The clause a refusal of a value for `member` states when the grammar that value had to
/// match is one of ANOTHER service's ARNs: that the value does not match the pattern the
/// parameter requires, with none of that grammar echoed.
fn unstated_pattern_clause(member: &str) -> String {
    format!("The value supplied for parameter '{member}' is not valid. {member} does not match the required pattern")
}

/// RULE: a value for a member whose modelled grammar is wholly ANOTHER service's ARN is
/// refused as that parameter's value, HTTP 400 `InvalidParameterValueException`, stating that
/// the value does not match the pattern the parameter requires and echoing none of that
/// grammar — and such a request reaches nothing: no notification is published and nothing is
/// written.
///
/// The rows span the forms the member's own grammar
/// (`^arn:aws[^:]*:sns:[^:]+:[0-9]{12}:[a-zA-Z0-9-_]{1,256}$`,
/// `smithy_query(query="operation",operation="CreateInfrastructureConfiguration")`) excludes,
/// one of which is the FIFO topic its documentation rules out in as many words ("Specify a
/// standard topic. Image Builder doesn't support FIFO topics."), and both operations that
/// carry the member.
#[tokio::test]
async fn a_topic_arn_the_members_grammar_excludes_is_refused_without_quoting_that_grammar() {
    let router = emulator();
    let topic = given_topic(&router, "image-builder-grammar-events").await;
    let queue = given_subscribed_queue(&router, "image-builder-grammar-queue", &topic).await;

    // The configuration the update rows address, created with a topic that takes the publish.
    let target_name = "grammar-refusal-target";
    let target = configuration_arn(target_name);
    let (status, created, _) = call(
        &router,
        "PUT",
        "/CreateInfrastructureConfiguration",
        Some(&json!({
            "name": target_name,
            "instanceProfileName": PROFILE,
            "snsTopicArn": topic,
            "clientToken": "grtok-setup",
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the create must succeed, got {status} with {created}"
    );
    // The setup's own validation notification, so each row below answers for its own call.
    drain(&router, &queue).await;

    // (case, the value the row carries in `snsTopicArn`)
    let values: &[(&str, String)] = &[
        (
            "a FIFO topic's ARN, which the member's documentation rules out",
            format!("arn:aws:sns:{REGION}:{ACCOUNT}:image-builder-grammar-events.fifo"),
        ),
        (
            "an ARN of another service's namespace",
            format!("arn:aws:sqs:{REGION}:{ACCOUNT}:image-builder-grammar-events"),
        ),
        (
            "an ARN whose account field is not twelve digits",
            format!("arn:aws:sns:{REGION}:12345:image-builder-grammar-events"),
        ),
        (
            "an ARN whose topic name carries a character the grammar excludes",
            format!("arn:aws:sns:{REGION}:{ACCOUNT}:image builder events"),
        ),
        ("a value that is no ARN at all", "build-events".to_string()),
    ];

    let expected = unstated_pattern_clause(MEMBER);
    for carrier in [Carrier::Create, Carrier::Update] {
        for (index, (case, value)) in values.iter().enumerate() {
            let name = format!("grammar-refusal-row-{}-{index}", carrier.slug());
            let token = format!("grtok-{}-{index}", carrier.slug());
            let body = match carrier {
                Carrier::Create => json!({
                    "name": name,
                    "instanceProfileName": PROFILE,
                    "snsTopicArn": value,
                    "clientToken": token,
                }),
                Carrier::Update => json!({
                    "infrastructureConfigurationArn": target,
                    "instanceProfileName": PROFILE,
                    "snsTopicArn": value,
                    "clientToken": token,
                }),
            };
            let uri = match carrier {
                Carrier::Create => "/CreateInfrastructureConfiguration",
                Carrier::Update => "/UpdateInfrastructureConfiguration",
            };
            let (status, answered, error_type) = call(&router, "PUT", uri, Some(&body)).await;

            assert_eq!(
                status, 400,
                "case {case:?} on {carrier:?}: expected HTTP 400, got {status} with {answered}"
            );
            let code = answered
                .get("__type")
                .and_then(Value::as_str)
                .map(shape_name)
                .unwrap_or_default();
            assert_eq!(
                code, INVALID_PARAMETER_VALUE,
                "case {case:?} on {carrier:?}: expected $.__type {INVALID_PARAMETER_VALUE:?}, got \
                 {code:?}"
            );
            assert_eq!(
                error_type, INVALID_PARAMETER_VALUE,
                "case {case:?} on {carrier:?}: expected x-amzn-errortype \
                 {INVALID_PARAMETER_VALUE:?}, got {error_type:?}"
            );
            let message = answered
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?} on {carrier:?}: expected the message {expected:?}, got {message:?}"
            );

            // The refused request reached nothing: no validation notification was published,
            // and a refused create minted no configuration.
            let seen = drain(&router, &queue).await;
            assert!(
                seen.is_empty(),
                "case {case:?} on {carrier:?}: a refused request must publish nothing, got \
                 {seen:?}"
            );
            if carrier == Carrier::Create {
                let (status, missing) = read(&router, &configuration_arn(&name)).await;
                assert_eq!(
                    status, 404,
                    "case {case:?} on {carrier:?}: a refused create must store nothing, got \
                     {status} with {missing}"
                );
            }
        }
    }

    // The stored configuration still reports the topic the accepted create gave it, so no
    // refused row wrote over it.
    let (status, read_back) = read(&router, &target).await;
    assert_eq!(
        status, 200,
        "the configuration must read back, got {status} with {read_back}"
    );
    let reported = read_back["infrastructureConfiguration"]["snsTopicArn"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        reported, topic,
        "expected the stored topic {topic:?}, got {reported:?}"
    );
}

/// A subscription filter policy that keys on the one attribute `attribute`, matching `pattern`.
fn keyed_on(attribute: &str, pattern: Value) -> Value {
    let mut policy = serde_json::Map::new();
    policy.insert(attribute.to_string(), pattern);
    Value::Object(policy)
}

/// RULE: the message attribute the validation notification carries is a real ROUTING KEY on the
/// wire — a subscription whose filter policy keys on that attribute's name and value receives
/// the notification, and one whose policy keys on any other value of it, on its absence, or on
/// an attribute the notification does not carry receives nothing, for every operation that
/// validates a topic.
///
/// The rows differ along what the subscriber's policy keys on, which is what the attribute being
/// published rather than absent decides; the admitting rows share the table with the withholding
/// ones, so admission is not what every policy would answer.
#[tokio::test]
async fn the_validation_attribute_is_what_a_filter_policy_routes_the_notification_by() {
    let router = emulator();
    let topic = given_topic(&router, "image-builder-filtered-events").await;

    // (case, the subscription's filter policy, whether that policy admits the notification)
    let rows: &[(&str, Value, bool)] = &[
        (
            "a policy keyed on the attribute's own value",
            keyed_on(ATTRIBUTE_NAME, json!([ATTRIBUTE_VALUE])),
            true,
        ),
        (
            "a policy asking only that the attribute is present",
            keyed_on(ATTRIBUTE_NAME, json!([{ "exists": true }])),
            true,
        ),
        (
            "a policy keyed on another value of the same attribute",
            keyed_on(ATTRIBUTE_NAME, json!(["Image build state change"])),
            false,
        ),
        (
            "a policy asking that the attribute is absent",
            keyed_on(ATTRIBUTE_NAME, json!([{ "exists": false }])),
            false,
        ),
        (
            "a policy keyed on an attribute the notification does not carry",
            keyed_on("EC2ImageBuilderBuildState", json!([{ "exists": true }])),
            false,
        ),
    ];

    let mut queues: Vec<(&str, String, bool)> = Vec::new();
    for (index, (case, policy, admits)) in rows.iter().enumerate() {
        let url = given_filtering_queue(
            &router,
            &format!("image-builder-filter-queue-{index}"),
            &topic,
            Some(policy),
        )
        .await;
        queues.push((case, url, *admits));
    }

    // The configuration the update row replaces, minted by the create row itself.
    let target_name = "filtered-publish-target";
    let target = configuration_arn(target_name);

    for (index, carrier) in [Carrier::Create, Carrier::Update].into_iter().enumerate() {
        let token = format!("fptok-{index}");
        let body = match carrier {
            Carrier::Create => json!({
                "name": target_name,
                "instanceProfileName": PROFILE,
                "snsTopicArn": topic,
                "clientToken": token,
            }),
            Carrier::Update => json!({
                "infrastructureConfigurationArn": target,
                "instanceProfileName": PROFILE,
                "snsTopicArn": topic,
                "clientToken": token,
            }),
        };
        let uri = match carrier {
            Carrier::Create => "/CreateInfrastructureConfiguration",
            Carrier::Update => "/UpdateInfrastructureConfiguration",
        };
        let (status, answered, _) = call(&router, "PUT", uri, Some(&body)).await;
        assert_eq!(
            status, 200,
            "{carrier:?}: the request must be accepted, got {status} with {answered}"
        );

        for (case, url, admits) in &queues {
            let expected: Vec<(Value, Value)> = if *admits {
                vec![(
                    validation_notification(carrier.operation()),
                    validation_attributes(),
                )]
            } else {
                Vec::new()
            };
            let seen = drain(&router, url).await;
            assert_eq!(
                seen, expected,
                "case {case:?} on {carrier:?}: expected {expected:?} on the filtered queue, got \
                 {seen:?}"
            );
        }
    }
}
