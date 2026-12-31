// SPDX-License-Identifier: CC0-1.0

//! The VIEWS of an instance, and the view a chat's flow SHOWS to its customer.
//!
//! Two rules, driven over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! 1. **A view's content is what was written to the alias the write's status names**:
//!    `CreateView` "associates either the $SAVED qualifier or both of the $SAVED and $LATEST
//!    qualifiers with the provided view content based on the status", `UpdateViewContent`
//!    always updates `$SAVED` "but the $LATEST alias' content will only be updated if Status is
//!    PUBLISHED", and `CreateViewVersion` publishes `$LATEST` as the next immutable version,
//!    "return[ing] the highest version if there is no change in content compared to that
//!    version". So every read reports the stored content of the qualifier it names, and a
//!    qualifier a view holds no content for is reported as the missing resource it is. The rows
//!    differ along what the rule generalises over: the status each write states, which
//!    qualifier the read names, how many actions the content carries, and whether the content
//!    changed between publishes.
//! 2. **A Show view block shows a published view to the chat's customer**: the view token
//!    `DescribeView` resolves is "an encrypted token originating from the interactive message of
//!    a ShowView block operation" (`DescribeViewRequest$ViewToken`), so running a chat through a
//!    flow carrying that block delivers the chat an interactive message carrying a token of its
//!    own, that token resolves on that chat's connection to the published view, and the same
//!    token on ANOTHER chat's connection resolves to nothing and is refused.
//!
//! The second rule spans both halves of a chat, so the Connect Participant Service is mounted
//! beside Amazon Connect on ONE engine — the shape `core/router/src/lib.rs` mounts them in —
//! because a view shown to a chat is only shown if that service serves it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use engine::InMemoryEngine;
use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::EmulatedService as Connect;
use service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda::EmulatedService as Participant;
use smithy_server_runtime::MultiServiceRouter;

use super::harness::connect_managed;

/// The endpoint host every request addresses.
const HOST: &str = "connect.us-east-1.amazonaws.com";

/// The Region the credential scope names, which is also the Region the handlers mint in.
const REGION: &str = "us-east-1";

/// This service's signing name, and the participant endpoint's.
const CONNECT_SIGNING_NAME: &str = "connect";
/// See [`CONNECT_SIGNING_NAME`].
const PARTICIPANT_SIGNING_NAME: &str = "execute-api";

/// How long a case keeps looking for the interactive message the flow delivers before giving
/// up, and how long between looks. Generous: what is waited on is the CONDITION — the flow
/// having reached its Show view block — and never a span, so a slow host only looks more times.
const DEADLINE: Duration = Duration::from_secs(30);
/// See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// The fixed sentence the participant service refuses a credential that authorises nothing
/// with, written out here rather than read off the implementation so the suite pins it.
const ACCESS_DENIED: &str = "Access denied";

/// One answered request: the HTTP status, the `x-amzn-errortype` code (empty on a success) and
/// the parsed JSON body.
struct Answer {
    status: u16,
    error_code: String,
    body: Value,
}

/// The two services of one chat, mounted on one shared engine.
struct Views {
    router: MultiServiceRouter,
}

impl Views {
    fn new() -> Self {
        let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(Connect::new(Arc::clone(&engine)));
        router.register_service(Participant::new(Arc::clone(&engine)));
        Self { router }
    }

    /// Send `body` to `uri`, signed for `signing_name` and carrying `bearer` as the
    /// participant/connection token when one is given.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        signing_name: &str,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> Answer {
        let payload = body.map_or_else(Bytes::new, |value| {
            Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
        });
        let mut request = http::Request::builder()
            .method(method)
            .uri(format!("https://{HOST}{uri}"))
            .header("host", HOST)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=TESTKEY/20240101/{REGION}/{signing_name}/\
                     aws4_request, SignedHeaders=host, Signature=abc"
                ),
            );
        if let Some(bearer) = bearer {
            request = request.header("x-amz-bearer", bearer);
        }
        let response = self
            .router
            .dispatch(request.body(payload).expect("a well-formed test request"))
            .await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_code,
            body,
        }
    }

    /// One Amazon Connect call.
    async fn connect(&self, method: &str, uri: &str, body: Option<Value>) -> Answer {
        self.send(method, uri, CONNECT_SIGNING_NAME, None, body).await
    }

    /// An instance, by its identifier.
    async fn instance(&self, alias: &str) -> String {
        let created = self
            .connect("PUT", "/instance", Some(connect_managed(alias)))
            .await;
        assert_eq!(
            created.status, 200,
            "setup: CreateInstance {alias} got {}",
            created.body
        );
        created.body["Id"].as_str().expect("Id").to_string()
    }

    /// `CreateView`: `PUT /views/{InstanceId}`.
    async fn create_view(&self, instance_id: &str, body: Value) -> Answer {
        self.connect("PUT", &format!("/views/{instance_id}"), Some(body))
            .await
    }

    /// `DescribeView`: `GET /views/{InstanceId}/{ViewId}` — the label exactly as the row states
    /// it, qualifier and all.
    async fn describe_view(&self, instance_id: &str, label: &str) -> Answer {
        self.connect("GET", &format!("/views/{instance_id}/{label}"), None)
            .await
    }

    /// `UpdateViewContent`: `POST /views/{InstanceId}/{ViewId}`.
    async fn update_view_content(&self, instance_id: &str, label: &str, body: Value) -> Answer {
        self.connect("POST", &format!("/views/{instance_id}/{label}"), Some(body))
            .await
    }

    /// `CreateViewVersion`: `PUT /views/{InstanceId}/{ViewId}/versions`.
    async fn create_view_version(&self, instance_id: &str, label: &str, body: Value) -> Answer {
        self.connect(
            "PUT",
            &format!("/views/{instance_id}/{label}/versions"),
            Some(body),
        )
        .await
    }

    /// `StartChatContact` on `flow_id`, answering the `ParticipantToken` it minted.
    async fn start_chat(&self, instance_id: &str, flow_id: &str, display_name: &str) -> String {
        let started = self
            .connect(
                "PUT",
                "/contact/chat",
                Some(json!({
                    "InstanceId": instance_id,
                    "ContactFlowId": flow_id,
                    "ParticipantDetails": { "DisplayName": display_name },
                    "SupportedMessagingContentTypes": [
                        "text/plain",
                        "application/vnd.amazonaws.connect.message.interactive",
                    ],
                })),
            )
            .await;
        assert_eq!(
            started.status, 200,
            "setup: StartChatContact got {}",
            started.body
        );
        started.body["ParticipantToken"]
            .as_str()
            .unwrap_or_else(|| panic!("a start answers a ParticipantToken, got {}", started.body))
            .to_string()
    }

    /// The connection token a participant token opens a connection with.
    async fn connection_token(&self, participant_token: &str) -> String {
        let answer = self
            .send(
                "POST",
                "/participant/connection",
                PARTICIPANT_SIGNING_NAME,
                Some(participant_token),
                Some(json!({"Type": ["CONNECTION_CREDENTIALS"]})),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "setup: CreateParticipantConnection got {}",
            answer.body
        );
        answer.body["ConnectionCredentials"]["ConnectionToken"]
            .as_str()
            .unwrap_or_else(|| panic!("no ConnectionToken: {}", answer.body))
            .to_string()
    }

    /// The chat's transcript, as the participant reads it.
    async fn transcript(&self, connection_token: &str) -> Vec<Value> {
        let answer = self
            .send(
                "POST",
                "/participant/transcript",
                PARTICIPANT_SIGNING_NAME,
                Some(connection_token),
                Some(json!({"MaxResults": 100, "SortOrder": "ASCENDING",
                            "ScanDirection": "FORWARD"})),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "GetTranscript got {} {}",
            answer.status, answer.body
        );
        answer.body["Transcript"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// `DescribeView` on the PARTICIPANT endpoint:
    /// `GET /participant/views/{ViewToken}`, with the connection token in `X-Amz-Bearer`.
    async fn participant_describe_view(&self, view_token: &str, connection_token: &str) -> Answer {
        self.send(
            "GET",
            &format!("/participant/views/{view_token}"),
            PARTICIPANT_SIGNING_NAME,
            Some(connection_token),
            None,
        )
        .await
    }

    /// Look for the interactive message the Show view block delivers, until the chat holds one
    /// or [`DEADLINE`] passes: the flow runs on its own, so what is waited for is the CONDITION
    /// of that item being there. Answers the view token it carries.
    async fn shown_view_token(&self, case: &str, connection_token: &str) -> String {
        let deadline = Instant::now() + DEADLINE;
        loop {
            let items = self.transcript(connection_token).await;
            let shown = items.iter().find(|item| {
                item["ContentType"].as_str()
                    == Some("application/vnd.amazonaws.connect.message.interactive")
            });
            if let Some(item) = shown {
                let document: Value =
                    serde_json::from_str(item["Content"].as_str().unwrap_or_default())
                        .unwrap_or_else(|error| {
                            panic!(
                                "case {case:?}: the interactive message carries a JSON document, \
                                 got {item} ({error})"
                            )
                        });
                assert_eq!(
                    document["templateType"].as_str(),
                    Some("ViewResource"),
                    "case {case:?}: expected a view-resource interactive message, got {document}"
                );
                return document["data"]["content"]["viewToken"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a view token, got {document}")
                    })
                    .to_string();
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the chat was never shown a view; its transcript holds {items:?}"
            );
            tokio::time::sleep(LOOK_AGAIN).await;
        }
    }
}

/// A view content as a caller submits one: `ViewInputContent` carries a template and the
/// actions the view offers.
fn content(template: &str, actions: &[&str]) -> Value {
    json!({"Template": template, "Actions": actions})
}

/// The template a row writes, as a document naming `title`.
fn template(title: &str) -> String {
    json!({"Head": {"Title": title}}).to_string()
}

#[tokio::test]
async fn a_views_content_is_what_was_written_to_the_qualifier_a_read_names() {
    let views = Views::new();
    let instance_id = views.instance("views-content").await;

    // A create that SAVES associates the working copy alone, so a read naming no qualifier —
    // which is a read of `$LATEST` — finds no published content at all, while `$SAVED` reports
    // exactly what was submitted.
    let saved = views
        .create_view(
            &instance_id,
            json!({"Name": "draft-view", "Status": "SAVED",
                   "Content": content(&template("Draft"), &["Next"])}),
        )
        .await;
    assert_eq!(saved.status, 200, "CreateView SAVED: got {}", saved.body);
    let draft_id = saved.body["View"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a create answers the view, got {}", saved.body))
        .to_string();
    assert_eq!(
        saved.body["View"]["Content"]["Template"].as_str(),
        Some(template("Draft").as_str()),
        "CreateView SAVED: expected the submitted template, got {}",
        saved.body
    );
    assert_eq!(
        saved.body["View"]["Type"].as_str(),
        Some("CUSTOMER_MANAGED"),
        "CreateView SAVED: expected a customer-managed view, got {}",
        saved.body
    );

    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "the working copy of a saved view",
            format!("{draft_id}:$SAVED"),
            Some("Draft"),
        ),
        (
            "the published content of a saved view",
            format!("{draft_id}:$LATEST"),
            None,
        ),
        (
            "a saved view with no qualifier, which names the published content",
            draft_id.clone(),
            None,
        ),
        ("a view this instance does not hold", "11111111-2222-3333-4444-555555555555".to_string(), None),
    ];
    for (case, label, expected) in rows {
        let read = views.describe_view(&instance_id, &label).await;
        match expected {
            Some(title) => {
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: expected the stored content, got {} {}",
                    read.status, read.body
                );
                assert_eq!(
                    read.body["View"]["Content"]["Template"].as_str(),
                    Some(template(title).as_str()),
                    "case {case:?}: expected the template that was written, got {}",
                    read.body
                );
            }
            None => {
                assert_eq!(
                    (read.status, read.error_code.as_str()),
                    (404, "ResourceNotFoundException"),
                    "case {case:?}: expected the missing resource, got {} {}",
                    read.status,
                    read.body
                );
            }
        }
    }

    // An update that PUBLISHES moves both aliases; one that saves moves the working copy alone.
    let published = views
        .update_view_content(
            &instance_id,
            &draft_id,
            json!({"Status": "PUBLISHED",
                   "Content": content(&template("Published"), &["Next", "Back"])}),
        )
        .await;
    assert_eq!(
        published.status, 200,
        "UpdateViewContent PUBLISHED: got {}",
        published.body
    );
    let further = views
        .update_view_content(
            &instance_id,
            &draft_id,
            json!({"Status": "SAVED", "Content": content(&template("Further draft"), &[])}),
        )
        .await;
    assert_eq!(
        further.status, 200,
        "UpdateViewContent SAVED: got {}",
        further.body
    );
    let after: Vec<(&str, String, &str, usize)> = vec![
        (
            "the working copy after a save",
            format!("{draft_id}:$SAVED"),
            "Further draft",
            0,
        ),
        (
            "the published content after that save",
            format!("{draft_id}:$LATEST"),
            "Published",
            2,
        ),
    ];
    for (case, label, title, actions) in after {
        let read = views.describe_view(&instance_id, &label).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: got {} {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["View"]["Content"]["Template"].as_str(),
            Some(template(title).as_str()),
            "case {case:?}: expected the template that was written, got {}",
            read.body
        );
        assert_eq!(
            read.body["View"]["Content"]["Actions"]
                .as_array()
                .map(Vec::len),
            Some(actions),
            "case {case:?}: expected {actions} actions, got {}",
            read.body
        );
    }

    // A publish snapshots the published content as version 1, and a second publish of the
    // SAME content "returns the highest version" rather than minting another.
    let first = views
        .create_view_version(&instance_id, &draft_id, json!({}))
        .await;
    assert_eq!(
        first.status, 200,
        "CreateViewVersion: got {}",
        first.body
    );
    assert_eq!(
        first.body["View"]["Version"].as_i64(),
        Some(1),
        "CreateViewVersion: expected version 1, got {}",
        first.body
    );
    let again = views
        .create_view_version(&instance_id, &draft_id, json!({}))
        .await;
    assert_eq!(
        again.body["View"]["Version"].as_i64(),
        Some(1),
        "CreateViewVersion again: expected the highest version, got {}",
        again.body
    );
    let versioned = views
        .describe_view(&instance_id, &format!("{draft_id}:1"))
        .await;
    assert_eq!(
        versioned.body["View"]["Content"]["Template"].as_str(),
        Some(template("Published").as_str()),
        "expected version 1 to hold the content that was published, got {}",
        versioned.body
    );
}

#[tokio::test]
async fn a_view_is_created_once_per_name_and_once_per_client_token() {
    // "The views will have a unique name for each connect instance", and "the view is
    // idempotent if ClientToken is provided".
    let views = Views::new();
    let instance_id = views.instance("views-identity").await;
    let body = json!({"Name": "order-status", "Status": "PUBLISHED",
                      "Content": content(&template("Order"), &["Next"]),
                      "ClientToken": "a-client-token"});

    let first = views.create_view(&instance_id, body.clone()).await;
    assert_eq!(first.status, 200, "CreateView: got {}", first.body);
    let created_id = first.body["View"]["Id"].as_str().expect("Id").to_string();

    let repeated = views.create_view(&instance_id, body).await;
    assert_eq!(
        repeated.body["View"]["Id"].as_str(),
        Some(created_id.as_str()),
        "case a repeated create: expected the view the first call created, got {}",
        repeated.body
    );

    let duplicate = views
        .create_view(
            &instance_id,
            json!({"Name": "order-status", "Status": "PUBLISHED",
                   "Content": content(&template("Other"), &[])}),
        )
        .await;
    assert_eq!(
        (duplicate.status, duplicate.error_code.as_str()),
        (409, "DuplicateResourceException"),
        "case a second view of the same name: got {} {}",
        duplicate.status,
        duplicate.body
    );
    // The name is `@sensitive`, so the refusal states the error shape's own sentence and
    // quotes nothing the request carried.
    let message = duplicate.body["Message"].as_str().unwrap_or_default();
    assert!(
        !message.contains("order-status"),
        "case a second view of the same name: expected the name not to be quoted back, got \
         {message:?}"
    );

    // And a create that publishes a content nothing can render is refused on the parameter it
    // arrived in, with nothing stored for it.
    let empty = views
        .create_view(
            &instance_id,
            json!({"Name": "empty-view", "Status": "PUBLISHED", "Content": {}}),
        )
        .await;
    assert_eq!(
        (empty.status, empty.error_code.as_str()),
        (400, "InvalidParameterException"),
        "case publishing a content with no template: got {} {}",
        empty.status,
        empty.body
    );
}

#[tokio::test]
async fn a_show_view_block_shows_a_published_view_to_the_chats_customer() {
    let views = Views::new();
    let instance_id = views.instance("views-shown").await;

    // The view the flow shows, published so `$LATEST` names its content.
    let created = views
        .create_view(
            &instance_id,
            json!({"Name": "order-status", "Status": "PUBLISHED",
                   "Content": content(&template("Order status"), &["Next", "Back"])}),
        )
        .await;
    assert_eq!(created.status, 200, "CreateView: got {}", created.body);
    let view = created.body["View"].clone();
    let view_arn = view["Arn"].as_str().expect("Arn").to_string();

    // A flow whose one action shows that view, published so a started chat runs it.
    let flow_content = json!({
        "Version": "2019-10-30",
        "StartAction": "show",
        "Actions": [{
            "Identifier": "show",
            "Type": "ShowView",
            "Parameters": {"ViewResource": {"Id": view_arn}},
            "Transitions": {"Errors": [{"ErrorType": "NoMatchingError", "NextAction": "show"}]},
        }],
    })
    .to_string();
    let flow = views
        .connect(
            "PUT",
            &format!("/contact-flows/{instance_id}"),
            Some(json!({"Name": "show-the-view", "Type": "CONTACT_FLOW",
                        "Status": "PUBLISHED", "Content": flow_content})),
        )
        .await;
    assert_eq!(flow.status, 200, "CreateContactFlow: got {}", flow.body);
    let flow_id = flow.body["ContactFlowId"]
        .as_str()
        .unwrap_or_else(|| panic!("a create answers a ContactFlowId, got {}", flow.body))
        .to_string();

    // Two chats of that flow: each is shown the view, and each gets a token of its own.
    let shown = views.start_chat(&instance_id, &flow_id, "Customer Pat").await;
    let shown_connection = views.connection_token(&shown).await;
    let elsewhere = views.start_chat(&instance_id, &flow_id, "Customer Sam").await;
    let elsewhere_connection = views.connection_token(&elsewhere).await;

    let token = views
        .shown_view_token("the chat the view was shown in", &shown_connection)
        .await;
    let other_token = views
        .shown_view_token("another chat of the same flow", &elsewhere_connection)
        .await;
    assert_ne!(
        token, other_token,
        "expected each showing to carry a token of its own, got {token:?} twice"
    );

    // The token resolves, on its own chat's connection, to the view that was published.
    let resolved = views
        .participant_describe_view(&token, &shown_connection)
        .await;
    assert_eq!(
        resolved.status, 200,
        "DescribeView on the showing chat: got {} {}",
        resolved.status, resolved.body
    );
    for member in ["Id", "Arn", "Name"] {
        assert_eq!(
            resolved.body["View"][member].as_str(),
            view[member].as_str(),
            "expected the view's {member} as the control plane created it, got {}",
            resolved.body
        );
    }
    assert_eq!(
        resolved.body["View"]["Content"]["Template"].as_str(),
        Some(template("Order status").as_str()),
        "expected the published template, got {}",
        resolved.body
    );
    assert_eq!(
        resolved.body["View"]["Content"]["Actions"]
            .as_array()
            .map(|actions| actions.len()),
        Some(2),
        "expected the published actions, got {}",
        resolved.body
    );

    // And on ANOTHER chat's connection it resolves to nothing: a view token is a credential
    // for one participant of one chat.
    let crossed: Vec<(&str, &str, &str)> = vec![
        (
            "this chat's token on another chat's connection",
            &token,
            &elsewhere_connection,
        ),
        (
            "the other chat's token on this chat's connection",
            &other_token,
            &shown_connection,
        ),
    ];
    for (case, view_token, connection_token) in crossed {
        let refused = views
            .participant_describe_view(view_token, connection_token)
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {case:?}: expected the token to authorise nothing, got {} {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.body["message"].as_str(),
            Some(ACCESS_DENIED),
            "case {case:?}: expected the service's fixed refusal sentence, got {}",
            refused.body
        );
    }
}
