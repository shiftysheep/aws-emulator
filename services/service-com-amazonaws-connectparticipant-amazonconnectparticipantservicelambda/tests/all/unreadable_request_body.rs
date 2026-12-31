// SPDX-License-Identifier: CC0-1.0

//! The request BODY this service could not read, and the refusal it answers with.
//!
//! THE RULE UNDER TEST: a member of an operation's input whose target is an enumerated type
//! admits exactly the values that type declares, so a body carrying any other value is not a
//! body that can be read into the operation's input at all. Such a request is refused where
//! the body is READ — ahead of the member-level validation the handlers' own refusals come
//! from — with HTTP 400, the error code `InvalidRequestException` (not a shape of this
//! service's model, because the refusal is the frontend's) and one wholly fixed sentence,
//! `Invalid request body`, carrying no member name, no submitted value and no accepted set.
//!
//! The rows span every enumerated member of this service's inputs, which the model places in
//! the request body throughout — `GetAttachment$UrlContentDisposition` (`ContentDisposition`),
//! `GetTranscript$ScanDirection` (`ScanDirection`), `GetTranscript$SortOrder` (`SortKey`) and
//! the elements of `CreateParticipantConnection$Type` (`ConnectionType`) — and the two sides
//! of the rule: a value the set DOES declare is read into the input and the request answered
//! on its own merits, and a refusal of any other class keeps this service's modelled
//! validation report, which names the member that failed.
//!
//! Every case goes over the wire, through the same `MultiServiceRouter` the production router
//! dispatches with, so the HTTP status and the restJson1 envelope are exercised together.

use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint host the requests address.
const HOST: &str = "participant.connect.us-east-1.amazonaws.com";

/// A SigV4 credential scope naming this service's signing name, which is what the router
/// resolves a request's target service from.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/\
                             execute-api/aws4_request, SignedHeaders=host, Signature=00";

/// The error code a body this service could not read is refused with, and the whole sentence.
/// Spelled out here rather than read from the service, so this checks the wording instead of
/// restating the service's own constant.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";
/// See [`INVALID_REQUEST_EXCEPTION`].
const INVALID_REQUEST_BODY: &str = "Invalid request body";

/// The modelled error (HTTP 400) a value the body CARRIED is refused with: "The input fails to
/// satisfy the constraints specified by Amazon Connect".
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// An attachment id of the form this service mints, naming no attachment of any chat: every
/// `GetAttachment` row below carries it, so a request whose body is read reaches the handler
/// and is answered on the parameter it names.
const UNKNOWN_ATTACHMENT_ID: &str = "00000000-0000-4000-8000-000000000000";

/// One service mounted on one shared engine, plus that engine — the store a STARTED chat is
/// registered in.
struct Harness {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(participant::EmulatedService::new(engine.clone()));
        Self { router, engine }
    }

    /// This service's store in the shared engine.
    fn store(
        &self,
    ) -> ::engine::ServiceState<
        participant::state::ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState,
    > {
        participant::state::service_state(&*self.engine).expect("the connectparticipant store")
    }

    /// Register the chat a `StartChatContact` would have started for `participant_token`. A
    /// participant token is issued where a chat is STARTED, so a test that connects one
    /// registers the chat first; registering one token twice keeps the first session.
    fn start_chat(&self, participant_token: &str) {
        let store = self.store();
        let mut state = store.lock();
        if state.participant_tokens.contains_key(participant_token) {
            return;
        }
        let session = participant::state::ChatSession {
            // A chat shares attachments only while the Amazon Connect instance it belongs to
            // is configured with somewhere to keep an attached file, which the component that
            // starts the chat writes onto the session: this one is, so a `GetAttachment` of it
            // is answered on the attachment id it names rather than denied outright.
            attachments_shared: true,
            ..participant::state::ChatSession::started(
                participant::state::new_id(),
                participant::state::new_id(),
                Some("sim-customer".to_string()),
                SystemTime::now() + participant::state::CONNECTION_TOKEN_TTL,
            )
        };
        state.register_session(participant_token.to_string(), session);
    }

    /// POST `path` with `bearer` in `X-Amz-Bearer`, returning the status and the decoded body.
    async fn post(&self, path: &str, bearer: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{HOST}{path}"))
            .header("host", HOST)
            .header("content-type", "application/json")
            .header("authorization", AUTHORIZATION)
            .header("x-amz-bearer", bearer)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("serialize the request body"),
            ))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let decoded = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, decoded)
    }

    /// Open a connection for `participant_token` and answer its `ConnectionToken`.
    async fn connect(&self, participant_token: &str) -> String {
        self.start_chat(participant_token);
        let (status, body) = self
            .post(
                "/participant/connection",
                participant_token,
                &json!({"Type": ["CONNECTION_CREDENTIALS"]}),
            )
            .await;
        assert_eq!(status, 200, "CreateParticipantConnection: got {body:?}");
        body["ConnectionCredentials"]["ConnectionToken"]
            .as_str()
            .unwrap_or_else(|| panic!("no ConnectionToken: {body:?}"))
            .to_string()
    }
}

/// The `__type` discriminator of a restJson1 error body.
fn error_type(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .to_string()
}

/// The explanatory text of an error body, read out of the one member this service's error
/// documents report it in (`src/service/wire.rs`).
fn error_message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Which credential one call carries: the connection token every operation but
/// `CreateParticipantConnection` authenticates with, or the participant token that one takes.
#[derive(Debug, Clone, Copy)]
enum Bearer {
    Connection,
    Participant,
}

/// One case: the operation's path, the credential it carries, and the body it sends.
struct Call {
    case: &'static str,
    path: &'static str,
    bearer: Bearer,
    body: Value,
}

#[tokio::test]
async fn a_value_outside_an_enumerated_member_is_refused_as_a_body_this_service_cannot_read() {
    let harness = Harness::new();
    let participant_token = "participant-token-unreadable-body";
    let connection_token = harness.connect(participant_token).await;

    // The rows span the four enumerated members of this service's inputs and the ways a value
    // can fall outside a declared set: another word entirely, the right word in the wrong
    // case, one with trailing whitespace, the empty string, and an element of a list whose
    // other elements are declared values.
    let rows = vec![
        Call {
            case: "a disposition outside ContentDisposition",
            path: "/participant/attachment",
            bearer: Bearer::Connection,
            body: json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID,
                         "UrlContentDisposition": "DOWNLOAD"}),
        },
        Call {
            case: "a disposition in the wrong case",
            path: "/participant/attachment",
            bearer: Bearer::Connection,
            body: json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID,
                         "UrlContentDisposition": "inline"}),
        },
        Call {
            case: "a disposition with trailing whitespace",
            path: "/participant/attachment",
            bearer: Bearer::Connection,
            body: json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID,
                         "UrlContentDisposition": "ATTACHMENT "}),
        },
        Call {
            case: "an empty disposition",
            path: "/participant/attachment",
            bearer: Bearer::Connection,
            body: json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID, "UrlContentDisposition": ""}),
        },
        Call {
            case: "a disposition carried as an HTTP header value",
            path: "/participant/attachment",
            bearer: Bearer::Connection,
            body: json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID,
                         "UrlContentDisposition": "attachment; filename=\"note.txt\""}),
        },
        Call {
            case: "a scan direction outside ScanDirection",
            path: "/participant/transcript",
            bearer: Bearer::Connection,
            body: json!({"ScanDirection": "SIDEWAYS"}),
        },
        Call {
            case: "a sort order outside SortKey",
            path: "/participant/transcript",
            bearer: Bearer::Connection,
            body: json!({"SortOrder": "RANDOM"}),
        },
        Call {
            case: "a scan direction and a sort order both outside their sets",
            path: "/participant/transcript",
            bearer: Bearer::Connection,
            body: json!({"ScanDirection": "forward", "SortOrder": "ascending"}),
        },
        Call {
            case: "a connection type outside ConnectionType",
            path: "/participant/connection",
            bearer: Bearer::Participant,
            body: json!({"Type": ["SMOKE_SIGNAL"]}),
        },
        Call {
            case: "a declared connection type beside one outside the set",
            path: "/participant/connection",
            bearer: Bearer::Participant,
            body: json!({"Type": ["CONNECTION_CREDENTIALS", "SMOKE_SIGNAL"]}),
        },
        Call {
            case: "a connection type in the wrong case",
            path: "/participant/connection",
            bearer: Bearer::Participant,
            body: json!({"Type": ["connection_credentials"]}),
        },
    ];

    for row in rows {
        let bearer = match row.bearer {
            Bearer::Connection => connection_token.as_str(),
            Bearer::Participant => participant_token,
        };
        let (status, document) = harness.post(row.path, bearer, &row.body).await;
        let case = row.case;
        assert_eq!(status, 400, "case {case:?}: got {document:?}");
        assert_eq!(
            error_type(&document),
            INVALID_REQUEST_EXCEPTION,
            "case {case:?}: expected the code {INVALID_REQUEST_EXCEPTION:?}, got {document:?}"
        );
        let message = error_message(&document);
        assert_eq!(
            message, INVALID_REQUEST_BODY,
            "case {case:?}: expected {INVALID_REQUEST_BODY:?}, got {message:?}"
        );
        // What the framework's own report of the member constraint states: the member path as
        // the boundary spells it, the accepted set, and the frame of a constraint report. A
        // refusal of a body this service could not read states none of them.
        for fragment in [
            "urlContentDisposition",
            "scanDirection",
            "sortOrder",
            "INLINE",
            "ATTACHMENT",
            "WEBSOCKET",
            "validation error",
            "enum value set",
        ] {
            assert!(
                !message.contains(fragment),
                "case {case:?}: the sentence must carry nothing of the request or the model, \
                 but {message:?} contains {fragment:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_value_an_enumerated_member_declares_is_read_into_the_input() {
    // The other side of the rule, over every value each of these members declares
    // (`smithy_query(query="shape",shape="ContentDisposition,ScanDirection,SortKey")`): the
    // body IS read, so the request is answered on its own merits — 200 for the transcript
    // reads, and, for `GetAttachment`, this service's modelled refusal of the attachment id
    // the row names, which exists for no chat.
    let harness = Harness::new();
    let connection_token = harness.connect("participant-token-declared-values").await;

    for disposition in ["INLINE", "ATTACHMENT"] {
        let case = format!("GetAttachment with UrlContentDisposition {disposition:?}");
        let (status, document) = harness
            .post(
                "/participant/attachment",
                &connection_token,
                &json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID,
                        "UrlContentDisposition": disposition}),
            )
            .await;
        assert_eq!(
            (status, error_type(&document).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the body to be read and the attachment id answered on, \
             got {document:?}"
        );
        let message = error_message(&document);
        assert!(
            !message.contains(INVALID_REQUEST_BODY),
            "case {case:?}: expected a refusal of the parameter, not of the body, got \
             {message:?}"
        );
    }

    for scan_direction in ["FORWARD", "BACKWARD"] {
        for sort_order in ["ASCENDING", "DESCENDING"] {
            let case = format!("GetTranscript {scan_direction} / {sort_order}");
            let (status, document) = harness
                .post(
                    "/participant/transcript",
                    &connection_token,
                    &json!({"ScanDirection": scan_direction, "SortOrder": sort_order,
                            "MaxResults": 10}),
                )
                .await;
            assert_eq!(status, 200, "case {case:?}: got {document:?}");
            assert!(
                document.get("Transcript").is_some(),
                "case {case:?}: expected a transcript page, got {document:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_refusal_of_another_class_keeps_the_services_modelled_report() {
    // A value the body CARRIED — one outside a `@range`, one outside a `@length`, and a
    // required member the body does not carry at all — is not a body this service could not
    // read: each keeps the modelled validation error, which names the member that failed.
    let harness = Harness::new();
    let connection_token = harness.connect("participant-token-other-classes").await;

    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "an expiry past UrlExpiryInSeconds' maximum",
            json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID, "UrlExpiryInSeconds": 3000}),
            "urlExpiryInSeconds",
        ),
        (
            "an expiry below UrlExpiryInSeconds' minimum",
            json!({"AttachmentId": UNKNOWN_ATTACHMENT_ID, "UrlExpiryInSeconds": 1}),
            "urlExpiryInSeconds",
        ),
        (
            "an AttachmentId the body does not carry",
            json!({"UrlContentDisposition": "INLINE"}),
            "attachmentId",
        ),
        (
            "an empty AttachmentId",
            json!({"AttachmentId": ""}),
            "attachmentId",
        ),
    ];

    for (case, body, member) in rows {
        let (status, document) = harness
            .post("/participant/attachment", &connection_token, &body)
            .await;
        assert_eq!(
            (status, error_type(&document).as_str()),
            (400, VALIDATION_EXCEPTION),
            "case {case:?}: expected the modelled validation report, got {document:?}"
        );
        let message = error_message(&document);
        assert!(
            message.contains(member),
            "case {case:?}: expected the report to name {member:?}, got {message:?}"
        );
        assert_ne!(
            message, INVALID_REQUEST_BODY,
            "case {case:?}: expected the modelled report rather than the body refusal"
        );
    }
}
