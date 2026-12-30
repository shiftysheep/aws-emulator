// SPDX-License-Identifier: CC0-1.0

//! The code a pool's custom email sender was handed, read off the sink queue by EVERY request
//! form a consumer of that queue can read it with.
//!
//! The rule pinned here: a `CustomEmailSender` "routes all email notifications from a user pool
//! to a Lambda function" (`LambdaConfigType$CustomEmailSender`, this service's model) and the
//! code it is handed travels "encrypted with the key that you provided in the KMSKeyID
//! parameter" ("Amazon Cognito uses the key to encrypt codes and temporary passwords sent to
//! `CustomEmailSender` and `CustomSMSSender`", `LambdaConfigType$KMSKeyID`) — so a registration
//! on such a pool hands its confirmation code to that function, and wherever that function
//! forwards the message, the holder of the pool's key recovers the code out of what was
//! delivered and the code it recovers is the credential `ConfirmSignUp` accepts. Which REQUEST
//! FORM the consumer reads that delivery with decides nothing: Amazon SQS publishes one API in
//! two request forms (an `awsJson1_0` call and the legacy AWS Query `POST` of an
//! `application/x-www-form-urlencoded` body whose `Action` names the operation, answered in
//! that form's own XML or — for a caller that asks for it — as the same document in JSON), and
//! all of them read the same queue.
//!
//! The rows differ along exactly that: the request form the consumer polls the queue with. Each
//! row makes a registration of its own against one pool, reads ITS OWN delivery back through
//! that form, opens the code with the pool's key, and confirms the registration with it — so
//! every row asserts both halves, the delivery the function received and what the code it
//! carried then does.
//!
//! What the sibling suites own and this one does not repeat: the stages that issue a code
//! (`crate::custom_email_sender_trigger`), the estates a registration can be made in
//! (`crate::custom_sender_sign_up_delivery_estates`), the alias-collision chain the delivered
//! codes drive (`crate::custom_sender_alias_collision_chain`) and the function that OPENS the
//! code itself (`crate::custom_email_sender_node_handler`). What this one adds is the READER:
//! the delivery is in the queue for any client of it, whichever of the queue API's request
//! forms that client speaks.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_email_sender_node_handler::{
    cognito, create_runtime_function, kms, ok, opened_code, router, sqs, GOOD_PASSWORD, REGION,
};
use crate::custom_email_sender_sign_up_delivery::{forwarder_deployment, FORWARDER};

/// How many decimal digits a sign-up's confirmation code carries.
const VERIFICATION_CODE_DIGITS: usize = 6;

/// The `triggerSource` every delivery below carries: the trigger's own name and the stage that
/// issued the code.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// The media type the AWS Query request form carries its fields in.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// The version field an AWS Query request of Amazon SQS's API names (the API version its query
/// form publishes).
const QUEUE_API_VERSION: &str = "2012-11-05";

/// The serialization a caller with no XML parser asks the query form to answer in.
const JSON_MEDIA_TYPE: &str = "application/json";

/// How long a row waits for the delivery its registration owes, and how often it looks again.
/// Generous: what is asserted is that the delivery is there at all, never how fast the host is.
const DELIVERY_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
/// See [`DELIVERY_WAIT`].
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_millis(50);

/// How long one poll of the queue waits for a message to appear: inside the documented
/// `ReceiveMessageRequest$WaitTimeSeconds` range ("an integer from 0 to 20").
const RECEIVE_WAIT_SECONDS: i64 = 1;

/// How many messages one poll takes at a time: the most
/// `ReceiveMessageRequest$MaxNumberOfMessages` admits ("valid values: 1 to 10").
const RECEIVE_AT_A_TIME: i64 = 10;

/// Which request form a row's consumer reads the queue with.
#[derive(Clone, Copy, Debug)]
enum Reader {
    /// The `awsJson1_0` call a current SDK makes.
    Json,
    /// The legacy AWS Query `POST`, answered in that form's own XML.
    QueryXml,
    /// The same request, asking for the document as JSON.
    QueryJson,
}

/// One row: the account that registers, the address it presents and the form its consumer reads
/// the delivery with.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// The name the registration is made under.
    username: &'static str,
    /// Which form this row's consumer polls the queue with.
    reader: Reader,
}

/// RULE: the code a registration hands to the pool's custom email sender reaches the queue that
/// function forwards to, and a consumer of that queue reads it there whichever request form of
/// the queue API it speaks — the code it recovers under the pool's key being the credential the
/// confirmation accepts.
#[tokio::test]
async fn the_delivered_code_is_read_by_every_request_form_of_the_queue_api() {
    let rows = [
        Row {
            case: "a consumer reading the queue with the current SDK's own call",
            username: "json-reader",
            reader: Reader::Json,
        },
        Row {
            case: "a consumer reading it in the queue API's legacy request form",
            username: "query-reader",
            reader: Reader::QueryXml,
        },
        Row {
            case: "the same legacy request, asking for the document as JSON",
            username: "query-json-reader",
            reader: Reader::QueryJson,
        },
    ];

    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "read-back-sign-up-codes" }),
    )
    .await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must mint a URL, got {queue}"))
        .to_string();
    let created = kms(
        &router,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {created}"))
        .to_string();
    let function_arn = create_runtime_function(
        &router,
        "read-back-code-forwarder",
        &forwarder_deployment(&queue_url),
        FORWARDER,
    )
    .await;
    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "read-back-sender-pool",
            "AutoVerifiedAttributes": ["email"],
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    )
    .await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": "read-back-app" }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    let mut delivered: Vec<String> = Vec::new();
    for row in &rows {
        let case = row.case;
        let registered = ok(
            &router,
            "SignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "Password": GOOD_PASSWORD,
                "UserAttributes": [
                    { "Name": "email", "Value": format!("{}@example.test", row.username) },
                ],
            }),
        )
        .await;
        assert_eq!(
            (
                registered["UserConfirmed"].as_bool(),
                registered["CodeDeliveryDetails"]["DeliveryMedium"].as_str(),
            ),
            (Some(false), Some("EMAIL")),
            "case {case:?}: expected an unconfirmed registration owing an emailed code, got \
             {registered}"
        );

        // The delivery this registration made, read off the queue through THIS row's request
        // form: the stage's own trigger source, the account the registration stored, and the
        // code the function was handed.
        let report = next_delivery(
            &router,
            case,
            &queue_url,
            row.reader,
            row.username,
            SIGN_UP_SOURCE,
        )
        .await;
        assert_eq!(
            (report["source"].as_str(), report["user"].as_str()),
            (Some(SIGN_UP_SOURCE), Some(row.username)),
            "case {case:?}: expected this registration's own delivery, got {report}"
        );
        let encrypted = report["code"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a code in the delivery, got {report}"));
        let code = opened_code(&router, case, encrypted, &key_arn).await;
        assert!(
            code.len() == VERIFICATION_CODE_DIGITS
                && code.chars().all(|digit| digit.is_ascii_digit()),
            "case {case:?}: expected the {VERIFICATION_CODE_DIGITS} digits a confirmation code \
             carries, got {code:?}"
        );
        assert!(
            !delivered.contains(&code),
            "case {case:?}: expected a code of this registration's own, got one already \
             delivered ({code:?})"
        );
        delivered.push(code.clone());

        // And the code that was read off the queue is the credential the confirmation accepts.
        let (status, answered) = cognito(
            &router,
            "ConfirmSignUp",
            &json!({
                "ClientId": client_id,
                "Username": row.username,
                "ConfirmationCode": code,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delivered code to confirm the account, got {status} \
             with {answered}"
        );
        assert_eq!(
            email_verified(&router, &user_pool_id, row.username).await,
            "true",
            "case {case:?}: expected the confirmation to verify the address"
        );
    }
}

/// What `AdminGetUser` reports as `username`'s `email_verified`, or `<absent>`.
async fn email_verified(router: &MultiServiceRouter, user_pool_id: &str, username: &str) -> String {
    let read = ok(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": username }),
    )
    .await;
    read["UserAttributes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|held| held["Name"].as_str() == Some("email_verified"))
        .and_then(|held| held["Value"].as_str())
        .unwrap_or("<absent>")
        .to_string()
}

/// The next delivery on the queue that names `username` under `source`, read through `reader`'s
/// request form and parsed as the document the trigger function forwarded, waited for until
/// [`DELIVERY_WAIT`] is spent.
///
/// Every message a poll hands over is DELETED and matched: a row reads its own registration's
/// delivery and never another row's, whatever a lapsed visibility window brings back.
async fn next_delivery(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
    reader: Reader,
    username: &str,
    source: &str,
) -> Value {
    let deadline = std::time::Instant::now() + DELIVERY_WAIT;
    let mut seen: Vec<Value> = Vec::new();
    while std::time::Instant::now() < deadline {
        for (handle, body) in received_messages(router, case, queue_url, reader).await {
            sqs(
                router,
                "DeleteMessage",
                &json!({ "QueueUrl": queue_url, "ReceiptHandle": handle }),
            )
            .await;
            let delivered: Value = serde_json::from_str(&body).unwrap_or_else(|error| {
                panic!("case {case:?}: the delivery must be JSON ({error}): {body}")
            });
            if delivered["user"].as_str() == Some(username)
                && delivered["source"].as_str() == Some(source)
            {
                return delivered;
            }
            seen.push(delivered);
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    panic!(
        "case {case:?}: no {source} delivery for {username:?} reached the queue within \
         {DELIVERY_WAIT:?}, saw {seen:?}"
    );
}

/// The receipt handle and body of every message this poll took off the queue, read through
/// `reader`'s request form.
async fn received_messages(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
    reader: Reader,
) -> Vec<(String, String)> {
    match reader {
        Reader::Json => {
            let received = sqs(
                router,
                "ReceiveMessage",
                &json!({
                    "QueueUrl": queue_url,
                    "MaxNumberOfMessages": RECEIVE_AT_A_TIME,
                    "WaitTimeSeconds": RECEIVE_WAIT_SECONDS,
                }),
            )
            .await;
            received["Messages"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|message| {
                    Some((
                        message["ReceiptHandle"].as_str()?.to_string(),
                        message["Body"].as_str()?.to_string(),
                    ))
                })
                .collect()
        }
        Reader::QueryXml => {
            let answered = query_receive(router, case, queue_url, None).await;
            let handles = element_texts(case, &answered, "ReceiptHandle");
            let bodies = element_texts(case, &answered, "Body");
            handles.into_iter().zip(bodies).collect()
        }
        Reader::QueryJson => {
            let answered = query_receive(router, case, queue_url, Some(JSON_MEDIA_TYPE)).await;
            let document: Value = serde_json::from_str(&answered).unwrap_or_else(|error| {
                panic!("case {case:?}: the answer must be a JSON document ({error}): {answered}")
            });
            let result = &document["ReceiveMessageResponse"]["ReceiveMessageResult"]["Message"];
            let carried = match result {
                Value::Array(messages) => messages.clone(),
                Value::Null => Vec::new(),
                one => vec![one.clone()],
            };
            carried
                .iter()
                .filter_map(|message| {
                    Some((
                        message["ReceiptHandle"].as_str()?.to_string(),
                        message["Body"].as_str()?.to_string(),
                    ))
                })
                .collect()
        }
    }
}

/// One `ReceiveMessage` in the queue API's legacy AWS Query request form, answered in the
/// serialization `accepted` asks for — `None` for a caller that asks for nothing in particular,
/// which is answered that form's own XML.
async fn query_receive(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
    accepted: Option<&str>,
) -> String {
    // The fields this form carries, encoded by the crate that defines the
    // `application/x-www-form-urlencoded` serialization rather than by a rule written here.
    let body = ::form_urlencoded::Serializer::new(String::new())
        .append_pair("Action", "ReceiveMessage")
        .append_pair("Version", QUEUE_API_VERSION)
        .append_pair("QueueUrl", queue_url)
        .append_pair("MaxNumberOfMessages", &RECEIVE_AT_A_TIME.to_string())
        .append_pair("WaitTimeSeconds", &RECEIVE_WAIT_SECONDS.to_string())
        .finish();
    let mut builder = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{REGION}.amazonaws.com"))
        .header("content-type", FORM_CONTENT_TYPE)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/sqs/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    if let Some(accepted) = accepted {
        builder = builder.header("accept", accepted);
    }
    let request = builder
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: the queue API's legacy request form must be served, got {status} with \
         {answered}"
    );
    answered
}

/// The character data of every `<tag>` element of an XML document, in document order.
///
/// Read with the XML reader this workspace already reads that encoding with: the reader walks
/// the document and reports each entity reference as its own event, which the same library's
/// unescaper resolves (`services/common/src/xml_document.rs` reads one the same way), so
/// nothing about the encoding is re-derived here.
fn element_texts(case: &str, document: &str, tag: &str) -> Vec<String> {
    let mut reader = ::quick_xml::Reader::from_str(document);
    let mut texts: Vec<String> = Vec::new();
    let mut read = String::new();
    let mut inside = false;
    loop {
        let event = reader.read_event().unwrap_or_else(|error| {
            panic!("case {case:?}: the answer must be well-formed XML ({error}): {document}")
        });
        match event {
            ::quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == tag.as_bytes();
                read.clear();
            }
            ::quick_xml::events::Event::Text(chunk) if inside => {
                let decoded = chunk.xml10_content().unwrap_or_else(|error| {
                    panic!("case {case:?}: <{tag}> must decode ({error}): {document}")
                });
                read.push_str(&decoded);
            }
            ::quick_xml::events::Event::GeneralRef(reference) if inside => {
                let named = reference.decode().unwrap_or_else(|error| {
                    panic!("case {case:?}: <{tag}> must decode ({error}): {document}")
                });
                let reference = format!("&{named};");
                let resolved =
                    ::quick_xml::escape::unescape(&reference).unwrap_or_else(|error| {
                        panic!("case {case:?}: <{tag}> names an entity ({error}): {document}")
                    });
                read.push_str(&resolved);
            }
            ::quick_xml::events::Event::End(_) if inside => {
                texts.push(std::mem::take(&mut read));
                inside = false;
            }
            ::quick_xml::events::Event::Eof => return texts,
            _ => {}
        }
    }
}

