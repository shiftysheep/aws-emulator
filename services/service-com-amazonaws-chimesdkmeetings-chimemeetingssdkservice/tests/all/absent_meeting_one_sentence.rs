// SPDX-License-Identifier: CC0-1.0

//! The census of WHICH calls refuse an absent meeting, as a test instead of a comment.
//!
//! The rule under test: a call this service serves that must resolve a `MeetingId` before it
//! can be served reports an id naming no meeting here through the store's ONE sentence for
//! that situation — whichever resource the call is about, whether it reads or writes, whether
//! it names one attendee or a list of them, and on the published media address a client dials
//! as well. An id that never named a meeting is reported as that id being absent (`Meeting
//! <MeetingId> not found`); a meeting that EXISTED and was deleted is reported as having
//! ended. Both come from the one place the store words them
//! (`ComAmazonawsChimesdkmeetingsChimemeetingssdkserviceState::meeting_absent`).
//!
//! Why as a test: that scope used to be written down as lists of handler names beside the
//! payloads, and a list beside the code is a second record of a fact the code already states —
//! it drifts behind it the moment another call site is added, and two such lists of the same
//! fact disagreed. The condition is what stays true, so what checks it is a sweep over every
//! operation the condition selects rather than prose naming some of them.
//!
//! The table spans the class the rule generalises over: WHICH operation resolves the meeting
//! (every route of this service whose request carries a `MeetingId` it must resolve — the
//! meeting reader, the attendee lister, the single and batch attendee creates, the single and
//! batch capability writers, the attendee reader and deleter, and both transcription
//! controls), WHICH surface it arrives on (the restJson1 control plane and the media address
//! the control plane publishes), and HOW the id came to name no meeting (never created, in
//! three forms of the modelled `GuidString`, or minted by this service and then deleted).
//!
//! `DeleteMeeting` carries a `MeetingId` too and is the one call the rule does not select: it
//! states an outcome that already holds, so it answers its modelled 204 (pinned here, and in
//! full by `tests/all/delete_meeting_idempotence.rs`).

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name this
/// service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the router picks
/// the claiming service; the signature itself is never checked here, since the harness turns
/// request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// Well-formed `GuidString`s (modelled pattern
/// `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`, from
/// `smithy_query(query="operation",operation="GetMeeting,StartMeetingTranscription",
/// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`)
/// that name no meeting of this store: the pattern's character class in lower-case hex,
/// upper-case hex and a form alternating its extremes.
const ABSENT_MEETING_IDS: &[(&str, &str)] = &[
    ("lower-case hex", "3ab9f0c1-7d2e-4f50-9a6b-1c2d3e4f5061"),
    ("upper-case hex", "3AB9F0C1-7D2E-4F50-9A6B-1C2D3E4F5061"),
    ("alternating extremes", "0f0f0f0f-f0f0-4f0f-8f0f-0f0f0f0f0f0f"),
];

/// The RFC 6455 fields a client opening a WebSocket session on a published media address
/// sends. A handshake is what a session on one of those addresses IS, and it is what reaches
/// the plane for a meeting this store does not hold (an ordinary request to an address of a
/// meeting it never published is nobody's). The key is any 16 base64-encoded bytes; this one
/// is fixed so the case is reproducible.
const HANDSHAKE_FIELDS: [(&str, &str); 4] = [
    ("connection", "Upgrade"),
    ("upgrade", "websocket"),
    ("sec-websocket-version", "13"),
    ("sec-websocket-key", "AAAAAAAAAAAAAAAAAAAAAA=="),
];

/// An `AttendeeId` the attendee routes carry, naming no attendee of any meeting: what those
/// rows are refused for is the MEETING their path names, which is resolved first.
const ABSENT_ATTENDEE_ID: &str = "5e4d3c2b-1a09-4f8e-8d7c-6b5a49382716";

/// The operations the rule selects, as the crate's `OPERATIONS.md` routes list them: every
/// route whose request carries a `MeetingId` the call must resolve, apart from the deleter.
/// Named here so a sweep that stopped driving one of them fails as that, rather than as one
/// row fewer.
const MEETING_ID_OPERATIONS: &[&str] = &[
    "GetMeeting",
    "ListAttendees",
    "CreateAttendee",
    "BatchCreateAttendee",
    "GetAttendee",
    "DeleteAttendee",
    "UpdateAttendeeCapabilities",
    "BatchUpdateAttendeeCapabilitiesExcept",
    "StartMeetingTranscription",
    "StopMeetingTranscription",
];

/// How a meeting that existed and has since been deleted is reported.
const ENDED_MESSAGE: &str = "The meeting has ended";

/// How an id that never named a meeting here is reported: the kind of resource asked for and
/// the id the REQUEST supplied for it.
fn absent_meeting_message(meeting_id: &str) -> String {
    format!("Meeting <{meeting_id}> not found")
}

/// A capability set every meeting created with the documented default `MeetingFeatures`
/// admits (content reception needs video reception, and neither maximum resolution is `None`
/// by default), so a capability row is refused for the meeting its path names rather than for
/// the set it carries.
fn admissible_capabilities() -> Value {
    json!({ "Audio": "SendReceive", "Video": "Receive", "Content": "Receive" })
}

/// A `TranscriptionConfiguration` this service accepts (exactly one engine's settings, as the
/// shape documents), so a start row is refused for the meeting and not for its body.
fn admissible_transcription() -> Value {
    json!({ "EngineTranscribeSettings": { "LanguageCode": "en-US" } })
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    fn text(&self, member: &str) -> Option<String> {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// One answer from the media plane, which renders plain text rather than this service's
/// restJson1 envelope.
#[derive(Debug)]
struct Dialed {
    status: u16,
    body: String,
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the way
/// the production router reaches it.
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
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://meetings-chime.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGNED_FOR_CHIME)
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let header_code = response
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
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the body's
        // `__type` so a missing header never reads as "no error code".
        let error_code = header_code.or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string())
        });
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// Dial a published media address the way a client handed that URL does: over the same
    /// authority and path, with no AWS signature — a client of a published media endpoint has
    /// no credential to sign with.
    async fn dial(&self, url: &str) -> Dialed {
        let mut builder = http::Request::builder().method("GET").uri(url);
        for (name, value) in HANDSHAKE_FIELDS {
            builder = builder.header(name, value);
        }
        let request = builder
            .body(bytes::Bytes::new())
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = String::from_utf8_lossy(&response.into_body()).to_string();
        Dialed { status, body }
    }

    /// Create a meeting and return its `Meeting` as the service reported it.
    async fn new_meeting(&self, token: &str) -> Value {
        let reply = self
            .call(
                "POST",
                "/meetings",
                Some(&json!({
                    "ClientRequestToken": token,
                    "MediaRegion": "us-east-1",
                    "ExternalMeetingId": format!("ext-{token}"),
                })),
            )
            .await;
        assert_eq!(
            reply.status, 200,
            "case {token:?}: CreateMeeting expected 200, got {} with {:?}",
            reply.status, reply.body
        );
        reply
            .body
            .get("Meeting")
            .cloned()
            .unwrap_or_else(|| panic!("case {token:?}: CreateMeeting returned no Meeting"))
    }

    async fn new_meeting_id(&self, token: &str) -> String {
        string_member(token, &self.new_meeting(token).await, "MeetingId")
    }

    /// Every operation the rule selects, each called with the `MeetingId` given.
    async fn meeting_calls(&self, meeting_id: &str) -> Vec<(&'static str, Reply)> {
        vec![
            (
                "GetMeeting",
                self.call("GET", &format!("/meetings/{meeting_id}"), None)
                    .await,
            ),
            (
                "ListAttendees",
                self.call("GET", &format!("/meetings/{meeting_id}/attendees"), None)
                    .await,
            ),
            (
                "CreateAttendee",
                self.call(
                    "POST",
                    &format!("/meetings/{meeting_id}/attendees"),
                    Some(&json!({ "ExternalUserId": "user-of-an-absent-meeting" })),
                )
                .await,
            ),
            (
                "BatchCreateAttendee",
                self.call(
                    "POST",
                    &format!("/meetings/{meeting_id}/attendees?operation=batch-create"),
                    Some(&json!({
                        "Attendees": [{ "ExternalUserId": "user-of-an-absent-meeting" }],
                    })),
                )
                .await,
            ),
            (
                "GetAttendee",
                self.call(
                    "GET",
                    &format!("/meetings/{meeting_id}/attendees/{ABSENT_ATTENDEE_ID}"),
                    None,
                )
                .await,
            ),
            (
                "DeleteAttendee",
                self.call(
                    "DELETE",
                    &format!("/meetings/{meeting_id}/attendees/{ABSENT_ATTENDEE_ID}"),
                    None,
                )
                .await,
            ),
            (
                "UpdateAttendeeCapabilities",
                self.call(
                    "PUT",
                    &format!("/meetings/{meeting_id}/attendees/{ABSENT_ATTENDEE_ID}/capabilities"),
                    Some(&json!({ "Capabilities": admissible_capabilities() })),
                )
                .await,
            ),
            (
                "BatchUpdateAttendeeCapabilitiesExcept",
                self.call(
                    "PUT",
                    &format!(
                        "/meetings/{meeting_id}/attendees/capabilities?operation=batch-update-except"
                    ),
                    Some(&json!({
                        "ExcludedAttendeeIds": [{ "AttendeeId": ABSENT_ATTENDEE_ID }],
                        "Capabilities": admissible_capabilities(),
                    })),
                )
                .await,
            ),
            (
                "StartMeetingTranscription",
                self.call(
                    "POST",
                    &format!("/meetings/{meeting_id}/transcription?operation=start"),
                    Some(&json!({ "TranscriptionConfiguration": admissible_transcription() })),
                )
                .await,
            ),
            (
                "StopMeetingTranscription",
                self.call(
                    "POST",
                    &format!("/meetings/{meeting_id}/transcription?operation=stop"),
                    None,
                )
                .await,
            ),
        ]
    }
}

/// One string member of a reported resource.
fn string_member(case: &str, value: &Value, member: &str) -> String {
    value
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {value:?}"))
        .to_string()
}

/// Assert one refusal is the modelled 404 `NotFoundException` carrying `expected`.
fn assert_not_found(case: &str, reply: &Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code.as_deref()),
        (404, Some("NotFoundException")),
        "case {case:?}: expected the modelled 404 NotFoundException, got {} {:?} with {:?}",
        reply.status,
        reply.error_code,
        reply.body
    );
    assert_eq!(
        reply.text("Code").as_deref(),
        Some("NotFound"),
        "case {case:?}: expected Code NotFound, got {:?}",
        reply.text("Code")
    );
    assert_eq!(
        reply.text("Message").as_deref(),
        Some(expected),
        "case {case:?}: expected Message {expected:?}, got {:?}",
        reply.text("Message")
    );
}

/// The published media address a client is invited to open a session on, with the meeting id
/// in its path replaced by the one the row dials.
fn signaling_address(case: &str, meeting: &Value, meeting_id: &str, dialed_id: &str) -> String {
    let placement = meeting
        .get("MediaPlacement")
        .unwrap_or_else(|| panic!("case {case:?}: a created meeting reports its MediaPlacement"));
    let announced = string_member(case, placement, "SignalingUrl");
    let over_https = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| {
            panic!("case {case:?}: a session endpoint is announced as a wss:// URL, got {announced:?}")
        })
        .to_string();
    assert!(
        over_https.contains(meeting_id),
        "case {case:?}: the published address must carry the meeting's id, got {announced:?}"
    );
    format!("https://{}", over_https.replace(meeting_id, dialed_id))
}

/// RULE: every call that must resolve a `MeetingId` before it can be served reports an absent
/// meeting with the store's one sentence for the situation the request met — the same sentence
/// whichever operation refused, and on the published media address too.
#[tokio::test]
async fn every_call_that_resolves_a_meeting_words_an_absent_one_the_same() {
    let emulator = Emulator::new();

    // A meeting that DOES exist, so no row's refusal can be a store-wide failure, and whose
    // published media address the media-plane rows are dialled through.
    let present = emulator.new_meeting("tok-present").await;
    let present_id = string_member("tok-present", &present, "MeetingId");

    // (case, the absent MeetingId, the sentence that situation is reported with) — ids that
    // never named a meeting, plus one minted by this service and then deleted.
    let mut rows: Vec<(String, String, String)> = ABSENT_MEETING_IDS
        .iter()
        .map(|(case, id)| {
            (
                format!("never created, {case}"),
                (*id).to_string(),
                absent_meeting_message(id),
            )
        })
        .collect();
    let deleted = emulator.new_meeting_id("tok-deleted").await;
    let gone = emulator
        .call("DELETE", &format!("/meetings/{deleted}"), None)
        .await;
    assert_eq!(
        gone.status, 204,
        "DeleteMeeting on a meeting that exists: expected 204, got {} with {:?}",
        gone.status, gone.body
    );
    rows.push((
        "minted by the service, then deleted".to_string(),
        deleted,
        ENDED_MESSAGE.to_string(),
    ));

    for (case, meeting_id, expected) in &rows {
        let refusals = emulator.meeting_calls(meeting_id).await;
        let driven: Vec<&str> = refusals.iter().map(|(operation, _)| *operation).collect();
        assert_eq!(
            driven, MEETING_ID_OPERATIONS,
            "case {case:?}: the sweep must drive every operation the rule selects, drove {driven:?}"
        );

        let mut worded: BTreeSet<String> = BTreeSet::new();
        for (operation, reply) in &refusals {
            assert_not_found(&format!("{operation} on a meeting {case}"), reply, expected);
            worded.insert(reply.text("Message").unwrap_or_default());
        }
        assert_eq!(
            worded.len(),
            1,
            "case {case:?}: the operations must word one refusal one way, got {worded:?}"
        );

        // The same id on the media address the control plane published: the sentence is the
        // store's, rendered as the plain text a dialling client reads.
        let dialed = emulator
            .dial(&signaling_address(case, &present, &present_id, meeting_id))
            .await;
        assert_eq!(
            dialed.status, 404,
            "case {case:?}: dialling the media address of an absent meeting expected 404, \
             got {} with {:?}",
            dialed.status, dialed.body
        );
        assert_eq!(
            dialed.body.trim_end(),
            expected,
            "case {case:?}: expected the media plane to report {expected:?}, got {:?}",
            dialed.body
        );

        // The one call carrying a `MeetingId` the rule does not select: a delete of a meeting
        // that is already gone states an outcome that already holds.
        let deleted_again = emulator
            .call("DELETE", &format!("/meetings/{meeting_id}"), None)
            .await;
        assert_eq!(
            (deleted_again.status, deleted_again.error_code.as_deref()),
            (204, None),
            "case {case:?}: DeleteMeeting on an absent meeting expected 204 with no error, \
             got {} {:?} with {:?}",
            deleted_again.status,
            deleted_again.error_code,
            deleted_again.body
        );
    }

    // The two situations are reported DIFFERENTLY — an id that never named a meeting is not
    // reported as a meeting that ended, and the reverse.
    let sentences: BTreeSet<&str> = rows.iter().map(|(_, _, message)| message.as_str()).collect();
    assert!(
        sentences.len() == ABSENT_MEETING_IDS.len() + 1,
        "the table must report each absent id by itself and the ended meeting by its outcome, \
         got {sentences:?}"
    );

    // The meeting that exists is still served, so every refusal above is about the id its row
    // named and nothing else.
    let intact = emulator
        .call("GET", &format!("/meetings/{present_id}"), None)
        .await;
    assert_eq!(
        intact.status, 200,
        "GetMeeting on the meeting that exists: expected 200, got {} with {:?}",
        intact.status, intact.body
    );
    let listed = emulator
        .call("GET", &format!("/meetings/{present_id}/attendees"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "ListAttendees on the meeting that exists: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
}
