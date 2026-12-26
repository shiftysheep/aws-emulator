// SPDX-License-Identifier: CC0-1.0

//! The ATTACHMENTS a send states, over this surface's two sends, end to end over HTTP.
//!
//! The rule these rows pin: an attachment is part of the message content a send states
//! (`Message$Attachments`/`Template$Attachments`, "the List of attachments to include in your
//! email. All recipients will receive the same attachments"), so a send carrying one Amazon SES
//! will carry is ACCEPTED and the file travels in the message SES assembles — and a send carrying
//! one it will not is refused as the caller's input: a file name whose extension is one of the
//! types SES restricts (compared without regard to case, since a name's extension names the same
//! type in any case) and a `ContentType` that is no media type. The reading is the request's own,
//! so it is settled before any resource the content names is resolved — a blocked attachment is
//! refused even when the template the send names does not exist.
//!
//! HOW each send reports it is the difference between them: a single send refuses the one message
//! it was sending (`BadRequestException`, 400), while a bulk send states the files once for every
//! message of the call, so a file SES will not carry composes no message for ANY destination and
//! the call is answered 200 with every entry's own `INVALID_PARAMETER` slot carrying that defect
//! and no `MessageId` — the partial-success contract `BulkEmailEntryResults` states.
//!
//! The rows span what the rule generalises over: which send states the attachment and in which
//! content form (a simple message's own member and a template's), the restricted extension (one
//! the issue cited, one it did not, each in lower and upper case), a file name with no extension
//! at all, the two ways a media type can be no media type, and whether the template the send
//! names exists.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::ComAmazonawsSesv2SimpleemailserviceV2State;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The verified sending domain, and the address inside it every send is from.
const SENDER_DOMAIN: &str = "attach.example.com";
const SENDER: &str = "sender@attach.example.com";

/// The mailbox every send is addressed to, which is inside the account's own domain, so the
/// account RECEIVES what it sent.
const RECIPIENT: &str = "rcpt@attach.example.com";

/// The stored template a bulk send renders from, and the parts it carries.
const TEMPLATE: &str = "attachments";
const SUBJECT: &str = "Your receipt";
const TEXT: &str = "Thanks.";

/// A template name the account holds nothing under, for the rows that pin the ORDER of the
/// attachment reading against template resolution.
const ABSENT_TEMPLATE: &str = "no-such-template";

/// The bucket the account's receipt rule saves a received message into.
const BUCKET: &str = "attach-inbound";

/// How long the end-to-end row waits for the received object, and how long it waits between two
/// listings. The wait is for the CONDITION — the object being there — so a loaded host makes it
/// more patient and never less.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One answered request: the status, the error code when there was one, and the parsed body.
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The message the error carried.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The `(Status, MessageId, Error)` of every `BulkEmailEntryResults` entry, in order.
    fn results(&self) -> Vec<(String, String, String)> {
        self.body
            .get("BulkEmailEntryResults")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        let member = |name: &str| {
                            row.get(name)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        (member("Status"), member("MessageId"), member("Error"))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// This surface beside the classic one — whose store owns what the ACCOUNT does with mail it
/// receives — and the object store a receipt rule writes into, on ONE engine.
struct Ses {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These rows exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_ses_simpleemailservice::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    /// One call of this surface's own REST API.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{REGION}.amazonaws.com{path}"))
            .header("host", format!("email.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{REGION}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(|raw| {
                raw.split('#')
                    .next_back()
                    .unwrap_or(raw)
                    .split(':')
                    .next()
                    .unwrap_or(raw)
                    .to_string()
            });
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

    /// One call of the CLASSIC surface's query API, which is where the account's receipt rule
    /// sets live.
    async fn classic(&self, case: &str, action: &str, params: &[(&str, &str)]) {
        let mut body = format!("Action={action}&Version=2010-12-01");
        for (name, value) in params {
            body.push('&');
            body.push_str(&crate::json_wire::query_component(name));
            body.push('=');
            body.push_str(&crate::json_wire::query_component(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://email.{REGION}.amazonaws.com/"))
            .header("host", format!("email.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{REGION}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(body))
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let answered = String::from_utf8_lossy(response.body()).into_owned();
        assert_eq!(
            status, 200,
            "case {case:?}: {action}: expected 200, got {status} with {answered}"
        );
    }

    /// An Amazon S3 client over this emulator's own in-process callback.
    fn s3(&self) -> aws_sdk_s3::Client {
        let callback = smithy_server_runtime::EmbeddedEmulator::from_router(self.router.clone());
        service_common::s3_client::s3_client(&callback, REGION)
    }

    /// The account with [`SENDER_DOMAIN`] verified and [`TEMPLATE`] stored.
    async fn seed(&self, case: &str) {
        let identity = self
            .call(
                "POST",
                "/v2/email/identities",
                Some(json!({"EmailIdentity": SENDER_DOMAIN})),
            )
            .await;
        assert_eq!(
            identity.status, 200,
            "case {case:?}: the sending domain must be created first, got {:?}",
            identity.body
        );
        let template = self
            .call(
                "POST",
                "/v2/email/templates",
                Some(json!({
                    "TemplateName": TEMPLATE,
                    "TemplateContent": {"Subject": SUBJECT, "Text": TEXT},
                })),
            )
            .await;
        assert_eq!(
            template.status, 200,
            "case {case:?}: the template must be created first, got {:?}",
            template.body
        );
        // A domain identity is verified by the Easy DKIM records its owner publishes, and this
        // suite serves no DNS: the verification instant the record carries is moved into the
        // past, the way every other suite of this crate stands in for that publication. The
        // wait is then for the CONDITION — the identity reporting itself verified with its Easy
        // DKIM setup in place — rather than for a span of time.
        {
            let state = self
                .engine
                .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
            let past = SystemTime::now()
                .checked_sub(Duration::from_secs(1))
                .expect("an instant before now");
            for record in state.lock().identities.values_mut() {
                record.verification_due_at = past;
            }
        }
        let deadline = Instant::now() + DELIVERY_DEADLINE;
        loop {
            let identity = self
                .call("GET", &format!("/v2/email/identities/{SENDER_DOMAIN}"), None)
                .await;
            let verified = identity.body.get("VerifiedForSendingStatus") == Some(&Value::Bool(true));
            let dkim = identity
                .body
                .pointer("/DkimAttributes/Status")
                .and_then(Value::as_str)
                == Some("SUCCESS");
            if verified && dkim {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {SENDER_DOMAIN} did not report itself verified within {}s, last \
                 read {:?}",
                DELIVERY_DEADLINE.as_secs(),
                identity.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// One attachment, as the request carries it: its name, its stated media type and its bytes.
fn attachment(file_name: &str, content_type: Option<&str>, raw: &[u8]) -> Value {
    let mut carried = json!({
        "FileName": file_name,
        "RawContent": aws_smithy_types::base64::encode(raw),
    });
    if let Some(content_type) = content_type {
        carried["ContentType"] = json!(content_type);
    }
    carried
}

/// How SES refuses an attachment it will not carry under the name the request gave it
/// (`service_com_amazonaws_sesv2_simpleemailservice_v2::state::send_validation::illegal_file_name`).
fn illegal_filename(file_name: &str) -> String {
    format!("Illegal filename '{file_name}'.")
}

/// One row: the attachment the send states, and what the two sends must answer for it.
struct Row {
    case: &'static str,
    file_name: &'static str,
    content_type: Option<&'static str>,
    /// The sentence both sends report, and `None` for an attachment SES carries.
    refusal: Option<String>,
}

/// The rows. The extensions are the ones the Amazon SES Developer Guide lists as unsupported
/// attachment types, which
/// `…::state::send_validation::UNSUPPORTED_ATTACHMENT_EXTENSIONS` carries: `exe` and `bat` are
/// cited by the issue, `vbs` and `jar` are entries of that same list which it does not cite.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a legal attachment",
            file_name: "notes.txt",
            content_type: Some("text/plain"),
            refusal: None,
        },
        Row {
            case: "a legal attachment whose name carries no extension at all",
            file_name: "README",
            content_type: Some("application/octet-stream"),
            refusal: None,
        },
        Row {
            case: "a legal attachment that states no media type",
            file_name: "report.pdf",
            content_type: None,
            refusal: None,
        },
        Row {
            case: "a legal attachment whose name carries the character that closes a quoted \
                   parameter",
            file_name: "re\"port.csv",
            content_type: Some("text/csv"),
            refusal: None,
        },
        Row {
            case: "a restricted extension",
            file_name: "report.exe",
            content_type: Some("application/octet-stream"),
            refusal: Some(illegal_filename("report.exe")),
        },
        Row {
            case: "the same extension in upper case",
            file_name: "REPORT.EXE",
            content_type: Some("application/octet-stream"),
            refusal: Some(illegal_filename("REPORT.EXE")),
        },
        Row {
            case: "another restricted extension",
            file_name: "notes.bat",
            content_type: Some("text/plain"),
            refusal: Some(illegal_filename("notes.bat")),
        },
        Row {
            case: "a restricted extension the issue did not cite",
            file_name: "macro.vbs",
            content_type: Some("text/plain"),
            refusal: Some(illegal_filename("macro.vbs")),
        },
        Row {
            case: "a restricted extension the issue did not cite, in mixed case",
            file_name: "Archive.Jar",
            content_type: Some("application/java-archive"),
            refusal: Some(illegal_filename("Archive.Jar")),
        },
        Row {
            case: "a media type carrying no '/' at all",
            file_name: "notes.txt",
            content_type: Some("textcsv"),
            refusal: Some(
                "In Content-Type string <textcsv>, expected '/', got null".to_string(),
            ),
        },
        Row {
            case: "a media type carrying no subtype",
            file_name: "notes.txt",
            content_type: Some("text/"),
            refusal: Some(
                "In Content-Type string <text/>, expected MIME subtype, got null".to_string(),
            ),
        },
    ]
}

/// RULE: a single send carrying an attachment Amazon SES will carry is accepted with a
/// `MessageId`, and one carrying an attachment it will not is refused `BadRequestException`
/// naming the offending attachment — whichever content form states it, and whether or not the
/// template it names exists.
#[tokio::test]
async fn a_single_send_carries_the_attachments_ses_carries_and_refuses_the_rest() {
    let ses = Ses::new();
    ses.seed("a single send with attachments").await;
    for row in rows() {
        let carried = attachment(row.file_name, row.content_type, b"the file's bytes");
        // The two content forms that state attachments, and — for the templated one — a
        // template the account does NOT hold, which pins the attachment reading ahead of
        // resolving it.
        let forms: [(&str, Value); 3] = [
            (
                "a simple message",
                json!({"Simple": {
                    "Subject": {"Data": SUBJECT},
                    "Body": {"Text": {"Data": TEXT}},
                    "Attachments": [carried.clone()],
                }}),
            ),
            (
                "a templated message",
                json!({"Template": {
                    "TemplateName": TEMPLATE,
                    "TemplateData": "{}",
                    "Attachments": [carried.clone()],
                }}),
            ),
            (
                "a templated message whose template the account does not hold",
                json!({"Template": {
                    "TemplateName": ABSENT_TEMPLATE,
                    "TemplateData": "{}",
                    "Attachments": [carried.clone()],
                }}),
            ),
        ];
        for (form, content) in forms {
            let case = format!("{}, as {form}", row.case);
            let absent_template = form.contains("does not hold");
            let reply = ses
                .call(
                    "POST",
                    "/v2/email/outbound-emails",
                    Some(json!({
                        "FromEmailAddress": SENDER,
                        "Destination": {"ToAddresses": [RECIPIENT]},
                        "Content": content,
                    })),
                )
                .await;
            match (&row.refusal, absent_template) {
                (Some(refusal), _) => {
                    assert_eq!(
                        (reply.status, reply.error_code.as_deref()),
                        (400, Some("BadRequestException")),
                        "case {case:?}: expected the attachment to be refused, got {} {:?}",
                        reply.status,
                        reply.body
                    );
                    assert_eq!(
                        &reply.message(),
                        refusal,
                        "case {case:?}: expected {refusal:?}, got {:?}",
                        reply.message()
                    );
                }
                // A legal attachment on a template the account does not hold is served as far
                // as the template, which is then the 404 that call deserves.
                (None, true) => {
                    assert_eq!(
                        (reply.status, reply.error_code.as_deref()),
                        (404, Some("NotFoundException")),
                        "case {case:?}: expected the missing template to be reported, got {} {:?}",
                        reply.status,
                        reply.body
                    );
                }
                (None, false) => {
                    assert_eq!(
                        reply.status,
                        200,
                        "case {case:?}: expected the send to be accepted, got {} {:?} ({})",
                        reply.status,
                        reply.body,
                        reply.message()
                    );
                    let message_id = reply
                        .body
                        .get("MessageId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    assert!(
                        !message_id.is_empty(),
                        "case {case:?}: expected a MessageId, got {:?}",
                        reply.body
                    );
                }
            }
        }
    }
}

/// RULE: a bulk send states its attachments once for every message of the call, so an
/// attachment Amazon SES will not carry composes no message for any destination: the call is
/// answered 200 with that defect in EVERY entry's own result slot and no `MessageId`, while an
/// attachment it carries leaves every entry accepted. Settled off the request alone, so the
/// template the call names is not even looked up for it.
#[tokio::test]
async fn a_bulk_send_reports_a_refused_attachment_in_every_entry_result() {
    let ses = Ses::new();
    ses.seed("a bulk send with attachments").await;
    let entries = json!([
        {"Destination": {"ToAddresses": [RECIPIENT]}},
        {"Destination": {"ToAddresses": ["second@elsewhere.example.org"]}},
    ]);
    for row in rows() {
        let carried = attachment(row.file_name, row.content_type, b"the file's bytes");
        for template_name in [TEMPLATE, ABSENT_TEMPLATE] {
            let case = format!("{}, through the template {template_name:?}", row.case);
            let logged_before = {
                let state = ses
                    .engine
                    .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
                let count = state.lock().sent_messages.len();
                count
            };
            let reply = ses
                .call(
                    "POST",
                    "/v2/email/outbound-bulk-emails",
                    Some(json!({
                        "FromEmailAddress": SENDER,
                        "DefaultContent": {"Template": {
                            "TemplateName": template_name,
                            "TemplateData": "{}",
                            "Attachments": [carried.clone()],
                        }},
                        "BulkEmailEntries": entries.clone(),
                    })),
                )
                .await;
            let Some(refusal) = row.refusal.as_deref() else {
                // A legal attachment: the call is served, so the template it names decides it.
                if template_name == ABSENT_TEMPLATE {
                    assert_eq!(
                        (reply.status, reply.error_code.as_deref()),
                        (404, Some("NotFoundException")),
                        "case {case:?}: expected the missing template to be reported, got {} {:?}",
                        reply.status,
                        reply.body
                    );
                    continue;
                }
                assert_eq!(
                    reply.status,
                    200,
                    "case {case:?}: expected the send to be accepted, got {} {:?} ({})",
                    reply.status,
                    reply.body,
                    reply.message()
                );
                for (index, result) in reply.results().iter().enumerate() {
                    assert_eq!(
                        result.0, "SUCCESS",
                        "case {case:?}: expected entry {index} to be accepted, got {result:?}"
                    );
                    assert!(
                        !result.1.is_empty(),
                        "case {case:?}: expected entry {index} to carry a MessageId, got \
                         {result:?}"
                    );
                }
                continue;
            };
            assert_eq!(
                reply.status,
                200,
                "case {case:?}: expected the call to be settled on its entries, got {} {:?} ({})",
                reply.status,
                reply.body,
                reply.message()
            );
            let results = reply.results();
            assert_eq!(
                results.len(),
                2,
                "case {case:?}: expected one result per entry, got {results:?}"
            );
            for (index, result) in results.iter().enumerate() {
                assert_eq!(
                    (result.0.as_str(), result.2.as_str()),
                    ("INVALID_PARAMETER", refusal),
                    "case {case:?}: expected entry {index} to carry the attachment's defect, got \
                     {result:?}"
                );
                assert!(
                    result.1.is_empty(),
                    "case {case:?}: a refused entry carries no MessageId, got {result:?}"
                );
            }
            let logged = {
                let state = ses
                    .engine
                    .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
                let count = state.lock().sent_messages.len();
                count
            };
            assert_eq!(
                logged, logged_before,
                "case {case:?}: a call that composed nothing appends no message to the outbound \
                 log, got {logged} where the log held {logged_before}"
            );
        }
    }
}

/// RULE: what this emulator ASSEMBLES from a send's attachments is bounded, and a message whose
/// files total more than that bound is refused with the sentence naming the emulator and the
/// bound — while a message exactly at the bound is carried.
#[tokio::test]
async fn a_send_past_the_emulators_attachment_ceiling_is_refused() {
    let ses = Ses::new();
    ses.seed("the emulator's attachment ceiling").await;
    let bound = service_com_amazonaws_sesv2_simpleemailservice_v2::state::send_validation::MAX_ATTACHED_BYTES;
    // (case, how many bytes of attachment the send carries, whether it is refused)
    let rows: [(&str, usize, bool); 3] = [
        ("one byte under the bound", bound - 1, false),
        ("exactly the bound", bound, false),
        ("one byte over the bound", bound + 1, true),
    ];
    for (case, bytes, refused) in rows {
        let reply = ses
            .call(
                "POST",
                "/v2/email/outbound-emails",
                Some(json!({
                    "FromEmailAddress": SENDER,
                    "Destination": {"ToAddresses": [RECIPIENT]},
                    "Content": {"Simple": {
                        "Subject": {"Data": SUBJECT},
                        "Body": {"Text": {"Data": TEXT}},
                        "Attachments": [attachment(
                            "payload.bin",
                            Some("application/octet-stream"),
                            &vec![b'x'; bytes],
                        )],
                    }},
                })),
            )
            .await;
        if refused {
            assert_eq!(
                (reply.status, reply.error_code.as_deref()),
                (400, Some("BadRequestException")),
                "case {case:?}: expected the send to be refused, got {} {:?}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.message(),
                format!(
                    "The attachments of this message are more than the {bound} bytes this \
                     emulator carries."
                ),
                "case {case:?}: expected the emulator's own sentence, got {:?}",
                reply.message()
            );
            continue;
        }
        assert_eq!(
            reply.status,
            200,
            "case {case:?}: expected the send to be accepted, got {} {:?} ({})",
            reply.status,
            reply.body,
            reply.message()
        );
    }
}

/// RULE: an accepted attachment TRAVELS in the message Amazon SES assembles — the document is a
/// `multipart/mixed` whose first part is the body and whose later parts are the files, each
/// declared under the name and the media type the send stated and carrying exactly the bytes it
/// submitted.
///
/// Read back where the account itself receives the message: a message accepted for a recipient
/// the account holds a verified identity for is saved by the active receipt rule, so what is
/// asserted is the document that really left this surface rather than anything the test
/// composed.
#[tokio::test]
async fn an_accepted_attachment_travels_in_the_message_the_account_receives() {
    let case = "a send carrying two files";
    let prefix = "attached/";
    let ses = Ses::new();
    ses.seed(case).await;

    // The bucket the rule saves into, and the account's active receipt rule set.
    ses.s3()
        .create_bucket()
        .bucket(BUCKET)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: creating {BUCKET}: {error}"));
    // The inbound-mail bucket policy the Amazon SES Developer Guide writes, which is what the
    // classic surface's pre-flight reads before it accepts a rule that writes into the bucket.
    let policy = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Sid":"AllowSESPuts","Effect":"Allow","Principal":{{"Service":"ses.amazonaws.com"}},"Action":"s3:PutObject","Resource":"arn:aws:s3:::{BUCKET}/*","Condition":{{"StringEquals":{{"aws:Referer":"{account}"}}}}}}]}}"#,
        account = engine::EMULATOR_ACCOUNT_ID
    );
    ses.s3()
        .put_bucket_policy()
        .bucket(BUCKET)
        .policy(policy)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: putting {BUCKET}'s policy: {error}"));
    ses.classic(case, "CreateReceiptRuleSet", &[("RuleSetName", "received")])
        .await;
    ses.classic(
        case,
        "CreateReceiptRule",
        &[
            ("RuleSetName", "received"),
            ("Rule.Name", "to-inbox"),
            ("Rule.Enabled", "true"),
            ("Rule.Recipients.member.1", RECIPIENT),
            ("Rule.Actions.member.1.S3Action.BucketName", BUCKET),
            ("Rule.Actions.member.1.S3Action.ObjectKeyPrefix", prefix),
        ],
    )
    .await;
    ses.classic(case, "SetActiveReceiptRuleSet", &[("RuleSetName", "received")])
        .await;

    // Bytes no 7-bit path carries as they are, so the part has to be encoded to survive.
    let binary: Vec<u8> = (0u8..=255).collect();
    let text = b"the plain-text file".to_vec();
    let reply = ses
        .call(
            "POST",
            "/v2/email/outbound-emails",
            Some(json!({
                "FromEmailAddress": SENDER,
                "Destination": {"ToAddresses": [RECIPIENT]},
                "Content": {"Simple": {
                    "Subject": {"Data": SUBJECT},
                    "Body": {"Text": {"Data": TEXT}},
                    "Attachments": [
                        attachment("notes.txt", Some("text/plain"), &text),
                        attachment("image.png", Some("image/png"), &binary),
                    ],
                }},
            })),
        )
        .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: expected the send to be accepted, got {} {:?} ({})",
        reply.status,
        reply.body,
        reply.message()
    );
    let message_id = reply
        .body
        .get("MessageId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a MessageId, got {:?}", reply.body))
        .to_string();

    // The object the matching rule saves, waited for until it is there.
    let key = format!("{prefix}{message_id}");
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    let stored = loop {
        let read = ses
            .s3()
            .get_object()
            .bucket(BUCKET)
            .key(&key)
            .send()
            .await;
        if let Ok(object) = read {
            break object
                .body
                .collect()
                .await
                .unwrap_or_else(|error| panic!("case {case:?}: reading {key}: {error}"))
                .to_vec();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no object appeared at {BUCKET}/{key} within {}s",
            DELIVERY_DEADLINE.as_secs()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };

    let parsed = mailparse::parse_mail(&stored)
        .unwrap_or_else(|error| panic!("case {case:?}: the stored object is a message: {error}"));
    let content_type = parsed.ctype.mimetype.clone();
    assert_eq!(
        content_type, "multipart/mixed",
        "case {case:?}: expected a mixed document, got {content_type:?} in {}",
        String::from_utf8_lossy(&stored)
    );
    // The body first, then one part per file, in the order the send listed them.
    let parts: Vec<String> = parsed
        .subparts
        .iter()
        .map(|part| part.ctype.mimetype.clone())
        .collect();
    assert_eq!(
        parts.len(),
        3,
        "case {case:?}: expected the body and one part per file, got {parts:?}"
    );
    for (index, (file_name, media_type, expected)) in [
        ("notes.txt", "text/plain", text.clone()),
        ("image.png", "image/png", binary.clone()),
    ]
    .into_iter()
    .enumerate()
    {
        let part = &parsed.subparts[index + 1];
        assert_eq!(
            part.ctype.mimetype, media_type,
            "case {case:?}: expected {file_name} to be declared {media_type:?}, got {:?}",
            part.ctype.mimetype
        );
        let disposition = part.get_content_disposition();
        assert_eq!(
            disposition.params.get("filename").map(String::as_str),
            Some(file_name),
            "case {case:?}: expected the part to be named {file_name:?}, got {:?}",
            disposition.params
        );
        let carried = part
            .get_body_raw()
            .unwrap_or_else(|error| panic!("case {case:?}: decoding {file_name}: {error}"));
        assert_eq!(
            carried,
            expected,
            "case {case:?}: expected {file_name} to carry the bytes that were sent, got {} bytes",
            carried.len()
        );
    }
}
