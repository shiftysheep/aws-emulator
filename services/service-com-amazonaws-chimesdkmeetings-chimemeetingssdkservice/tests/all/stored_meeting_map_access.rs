// SPDX-License-Identifier: CC0-1.0

//! WHICH of this service's routes change the one stored-meeting map, and which only read it.
//!
//! Every meeting, the attendees nested under it and the transcription in force for it live in
//! a single map (`src/state.rs`), and each of the sixteen operations the model binds reaches
//! it. The RULE pinned here: a route the service answers from that map without changing it —
//! the three projections the model binds to `GET` and documents as getting or listing what is
//! stored (`GetMeeting`, `GetAttendee`, `ListAttendees`), the three generic tagging routes,
//! which read the map only to decide whether the `ResourceARN` addresses a meeting at all, and
//! a dialled media address — leaves the map byte for byte as the last writer left it, so a
//! caller after it sees exactly what the caller before it saw; and a route documented to
//! create, delete, update, start or stop something in a meeting does change it. The two sets
//! together are the census `src/state.rs` carries above the map, and this suite is what keeps
//! that census honest as handlers are added or changed.
//!
//! The table below spans the class the rule generalises over: all sixteen modelled operations
//! — every verb the model binds (`GET`, `POST`, `PUT`, `DELETE`), single-resource and batch
//! routes, the control plane and the tagging routes — plus the one non-modelled route this
//! service serves, a published media address dialled by a client.
//!
//! Each row compares the WHOLE map before and after its call, taken from the shared engine the
//! router hands the service, rather than one field a response happens to report: a write
//! anywhere in the map — another meeting's record, an attendee's capability set, the
//! transcription, which no operation of this model reports at all — is a write a later caller
//! can see. The tags a resource carries live in the family's shared ARN-keyed directory
//! instead, so each row states what it does to that directory too, which is what distinguishes
//! the tagging routes (they write tags, never the map) from the routes that write neither.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::state::service_state;
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use service_common::chime_tags::ChimeTagDirectory;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name this
/// service publishes, as the sibling suites in this binary state it. The signature itself is
/// never checked here, since the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The host every request of this suite is addressed to.
const ENDPOINT_HOST: &str = "meetings-chime.us-east-1.amazonaws.com";

/// The tag the fixture's meeting is created with, so the untag row has a key to remove and the
/// delete row has one to drop.
const FIXTURE_TAG_KEY: &str = "pinned-by-the-fixture";

/// The key the tag row writes, which the untag row then removes.
const ROW_TAG_KEY: &str = "written-by-the-tag-row";

/// The status an ordinary request to an address dialled as a WebSocket session is answered
/// with (RFC 7231 426 Upgrade Required) — the media plane's answer to a client that reaches a
/// published address without asking to switch protocols.
const UPGRADE_REQUIRED: u16 = 426;

/// The status a handshake presenting no join token of one of the meeting's attendees is
/// answered with: the one this service's `ForbiddenException` carries.
const NOT_AUTHENTICATED: u16 = 403;

/// The status a dialled address whose `MeetingId` this store holds no meeting under is
/// answered with.
const NO_SUCH_MEETING: u16 = 404;

/// The RFC 6455 fields a client opening a WebSocket session sends. The key is any 16
/// base64-encoded bytes; this one is fixed so the case is reproducible.
const HANDSHAKE_FIELDS: [(&str, &str); 4] = [
    ("connection", "Upgrade"),
    ("upgrade", "websocket"),
    ("sec-websocket-version", "13"),
    ("sec-websocket-key", "AAAAAAAAAAAAAAAAAAAAAA=="),
];

/// A well-formed `GuidString` (the modelled pattern
/// `^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$`) that names no meeting of a fresh
/// store, for the case that dials an address of a meeting this emulator does not hold.
const ABSENT_MEETING_ID: &str = "7f3b1c2d-4e5f-4a6b-8c9d-0e1f2a3b4c5d";

/// The emulator under test: ONE shared engine with this service mounted on it, reached the way
/// the production router reaches it. The engine is kept so a row can read the map itself,
/// rather than a projection of it.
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

    /// One request on the wire path, signed for this service's signing name or — as a client
    /// handed a published media address is, having no credential to sign with — unsigned, and
    /// carrying whatever extra fields that client sends (a WebSocket handshake's, for one).
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        signed: bool,
        fields: &[(&str, &str)],
    ) -> (u16, Value) {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{ENDPOINT_HOST}{path}"))
            .header("host", ENDPOINT_HOST)
            .header("content-type", "application/json");
        if signed {
            builder = builder.header("authorization", SIGNED_FOR_CHIME);
        }
        for (name, value) in fields {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        // A media address answers plain text rather than this service's restJson1 envelope, so
        // a body that is not JSON reads as no JSON body at all.
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// A signed control-plane call, which every modelled row makes.
    async fn operation(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        self.call(method, path, body, true, &[]).await
    }

    /// The WHOLE stored-meeting map as the shared engine holds it, rendered so two snapshots
    /// of it compare field for field: every meeting id against the debug rendering of the
    /// record stored under it, which carries the meeting, the attendees nested in it, the
    /// transcription in force and the request members the `Meeting` shape has no member for.
    fn meeting_map(&self) -> BTreeMap<String, String> {
        let state =
            service_state(&*self.engine).expect("this service's own store on the shared engine");
        let store = state.lock();
        store
            .meetings
            .iter()
            .map(|(meeting_id, stored)| (meeting_id.clone(), format!("{stored:?}")))
            .collect()
    }

    /// The pairs the family's shared ARN-keyed directory holds under `resource_arn`: the state
    /// the tagging routes write, which is NOT the map above.
    fn stored_tags(&self, resource_arn: &str) -> Vec<(String, String)> {
        self.engine
            .state::<ChimeTagDirectory>()
            .lock()
            .tags_of(resource_arn)
    }

    /// Create an attendee through the wire path and answer its minted `AttendeeId`.
    async fn create_attendee(&self, meeting_id: &str, external_user_id: &str) -> String {
        let (status, body) = self
            .operation(
                "POST",
                &format!("/meetings/{meeting_id}/attendees"),
                Some(&json!({ "ExternalUserId": external_user_id })),
            )
            .await;
        assert_eq!(
            status, 200,
            "the fixture's CreateAttendee({external_user_id}) expected 200, got {status} \
             with {body:?}"
        );
        body["Attendee"]["AttendeeId"]
            .as_str()
            .unwrap_or_else(|| panic!("a created attendee reports its AttendeeId: {body:?}"))
            .to_string()
    }
}

/// The store every row runs against: one meeting carrying a tag, two attendees inside it and a
/// transcription in force, so every row below has the resource its operation addresses and a
/// writer row has something to change.
struct Fixture {
    emulator: Emulator,
    meeting_id: String,
    meeting_arn: String,
    /// The attendee the single-attendee routes address.
    attendee_id: String,
    /// A second attendee, which the batch update EXCLUDES.
    other_attendee_id: String,
    /// The path of the signaling address this meeting's `MediaPlacement` published, which is
    /// the address a client dials — read off the create's own answer rather than written here.
    signaling_path: String,
}

async fn fixture() -> Fixture {
    let emulator = Emulator::new();
    let (status, body) = emulator
        .operation(
            "POST",
            "/meetings",
            Some(&json!({
                "ClientRequestToken": "fixture-meeting",
                "MediaRegion": "us-east-1",
                "ExternalMeetingId": "fixture-meeting",
                "Tags": [{ "Key": FIXTURE_TAG_KEY, "Value": "value" }],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "the fixture's CreateMeeting expected 200, got {status} with {body:?}"
    );
    let meeting = &body["Meeting"];
    let meeting_id = meeting["MeetingId"]
        .as_str()
        .unwrap_or_else(|| panic!("a created meeting reports its MeetingId: {meeting:?}"))
        .to_string();
    let meeting_arn = meeting["MeetingArn"]
        .as_str()
        .unwrap_or_else(|| panic!("a created meeting reports its MeetingArn: {meeting:?}"))
        .to_string();
    let signaling_path = announced_path(
        meeting["MediaPlacement"]["SignalingUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("a created meeting publishes a SignalingUrl: {meeting:?}")),
    );

    let attendee_id = emulator.create_attendee(&meeting_id, "fixture-user-1").await;
    let other_attendee_id = emulator.create_attendee(&meeting_id, "fixture-user-2").await;

    // A transcription already in force, so the row that STOPS one has one to clear.
    let (status, body) = emulator
        .operation(
            "POST",
            &format!("/meetings/{meeting_id}/transcription?operation=start"),
            Some(&json!({
                "TranscriptionConfiguration": {
                    "EngineTranscribeSettings": { "LanguageCode": "en-US" },
                },
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "the fixture's StartMeetingTranscription expected 200, got {status} with {body:?}"
    );

    Fixture {
        emulator,
        meeting_id,
        meeting_arn,
        attendee_id,
        other_attendee_id,
        signaling_path,
    }
}

/// The path under the authority of an announced `wss://` address: what a client dialling that
/// address puts in its request target.
fn announced_path(announced: &str) -> String {
    let authority_and_path = announced
        .strip_prefix("wss://")
        .unwrap_or_else(|| panic!("a session endpoint is announced as a wss:// URL: {announced:?}"));
    let path = authority_and_path
        .find('/')
        .map(|at| &authority_and_path[at..])
        .unwrap_or_else(|| panic!("an announced session address carries a path: {announced:?}"));
    path.to_string()
}

/// Percent-encode a query value, through the ONE encoder this test binary shares.
fn encode(value: &str) -> String {
    crate::resource_tagging::encode(value)
}

/// One route, and what it is recorded as doing to the two stores.
struct Row {
    /// The operation, as the model names it, or the route when it is not a modelled operation.
    route: &'static str,
    method: &'static str,
    path: String,
    body: Option<Value>,
    /// Whether the call carries this service's credential scope: a client dialling a published
    /// media address carries none.
    signed: bool,
    /// The status the model declares for a SERVED call of this route.
    expected_status: u16,
    /// Whether this route WRITES the stored-meeting map.
    writes_the_map: bool,
    /// Whether it writes the fixture meeting's tags in the shared ARN-keyed directory.
    writes_the_tags: bool,
}

/// Every route of this service against the fixture's meeting, in an order that leaves each row
/// the resource it addresses: the routes that write nothing first, then the writers, with the
/// two deletes last.
fn rows(fixture: &Fixture) -> Vec<Row> {
    let Fixture {
        meeting_id,
        meeting_arn,
        attendee_id,
        other_attendee_id,
        signaling_path,
        ..
    } = fixture;

    vec![
        Row {
            route: "GetMeeting",
            method: "GET",
            path: format!("/meetings/{meeting_id}"),
            body: None,
            signed: true,
            expected_status: 200,
            writes_the_map: false,
            writes_the_tags: false,
        },
        Row {
            route: "GetAttendee",
            method: "GET",
            path: format!("/meetings/{meeting_id}/attendees/{attendee_id}"),
            body: None,
            signed: true,
            expected_status: 200,
            writes_the_map: false,
            writes_the_tags: false,
        },
        Row {
            route: "ListAttendees",
            method: "GET",
            path: format!("/meetings/{meeting_id}/attendees?max-results=100"),
            body: None,
            signed: true,
            expected_status: 200,
            writes_the_map: false,
            writes_the_tags: false,
        },
        Row {
            route: "ListTagsForResource",
            method: "GET",
            path: format!("/tags?arn={}", encode(meeting_arn)),
            body: None,
            signed: true,
            expected_status: 200,
            writes_the_map: false,
            writes_the_tags: false,
        },
        Row {
            route: "a dialled media address (the media plane)",
            method: "GET",
            path: signaling_path.clone(),
            body: None,
            signed: false,
            expected_status: UPGRADE_REQUIRED,
            writes_the_map: false,
            writes_the_tags: false,
        },
        Row {
            route: "TagResource",
            method: "POST",
            path: "/tags?operation=tag-resource".to_string(),
            body: Some(json!({
                "ResourceARN": meeting_arn,
                "Tags": [{ "Key": ROW_TAG_KEY, "Value": "value" }],
            })),
            signed: true,
            expected_status: 204,
            writes_the_map: false,
            writes_the_tags: true,
        },
        Row {
            route: "UntagResource",
            method: "POST",
            path: "/tags?operation=untag-resource".to_string(),
            body: Some(json!({
                "ResourceARN": meeting_arn,
                "TagKeys": [ROW_TAG_KEY],
            })),
            signed: true,
            expected_status: 204,
            writes_the_map: false,
            writes_the_tags: true,
        },
        Row {
            route: "CreateMeeting",
            method: "POST",
            path: "/meetings".to_string(),
            body: Some(json!({
                "ClientRequestToken": "row-create-meeting",
                "MediaRegion": "us-west-2",
                "ExternalMeetingId": "row-create-meeting",
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "CreateMeetingWithAttendees",
            method: "POST",
            path: "/meetings?operation=create-attendees".to_string(),
            body: Some(json!({
                "ClientRequestToken": "row-create-meeting-with-attendees",
                "MediaRegion": "eu-central-1",
                "ExternalMeetingId": "row-create-with-attendees",
                "Attendees": [{ "ExternalUserId": "row-user-1" }],
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "CreateAttendee",
            method: "POST",
            path: format!("/meetings/{meeting_id}/attendees"),
            body: Some(json!({ "ExternalUserId": "row-create-attendee" })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "BatchCreateAttendee",
            method: "POST",
            path: format!("/meetings/{meeting_id}/attendees?operation=batch-create"),
            body: Some(json!({
                "Attendees": [
                    { "ExternalUserId": "row-batch-user-1" },
                    { "ExternalUserId": "row-batch-user-2" },
                ],
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "UpdateAttendeeCapabilities",
            method: "PUT",
            path: format!("/meetings/{meeting_id}/attendees/{attendee_id}/capabilities"),
            // A set this meeting admits and no attendee of it holds: a meeting carrying no
            // `MeetingFeatures` defaults every axis to `SendReceive`.
            body: Some(json!({
                "Capabilities": { "Audio": "Send", "Video": "None", "Content": "None" },
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "BatchUpdateAttendeeCapabilitiesExcept",
            method: "PUT",
            path: format!(
                "/meetings/{meeting_id}/attendees/capabilities?operation=batch-update-except"
            ),
            body: Some(json!({
                "ExcludedAttendeeIds": [{ "AttendeeId": other_attendee_id }],
                "Capabilities": { "Audio": "Receive", "Video": "None", "Content": "None" },
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "StartMeetingTranscription",
            method: "POST",
            path: format!("/meetings/{meeting_id}/transcription?operation=start"),
            // A configuration other than the one the fixture put in force, so accepting it
            // changes the record rather than rewriting the same bytes.
            body: Some(json!({
                "TranscriptionConfiguration": {
                    "EngineTranscribeSettings": { "LanguageCode": "es-US" },
                },
            })),
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "StopMeetingTranscription",
            method: "POST",
            path: format!("/meetings/{meeting_id}/transcription?operation=stop"),
            body: None,
            signed: true,
            expected_status: 200,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "DeleteAttendee",
            method: "DELETE",
            path: format!("/meetings/{meeting_id}/attendees/{attendee_id}"),
            body: None,
            signed: true,
            expected_status: 204,
            writes_the_map: true,
            writes_the_tags: false,
        },
        Row {
            route: "DeleteMeeting",
            method: "DELETE",
            path: format!("/meetings/{meeting_id}"),
            body: None,
            signed: true,
            // The meeting's tags live exactly as long as the meeting, so ending it drops them
            // from the shared directory too.
            expected_status: 204,
            writes_the_map: true,
            writes_the_tags: true,
        },
    ]
}

/// RULE: a route this service answers from the stored-meeting map without changing it leaves
/// that map exactly as the last writer left it; a route documented to create, delete, update,
/// start or stop something in a meeting changes it. The tags a resource carries are the
/// separate ARN-keyed directory's, which is what the three tagging routes write.
#[tokio::test]
async fn every_route_touches_the_stored_meeting_map_as_the_state_module_records() {
    let fixture = fixture().await;

    for row in rows(&fixture) {
        let map_before = fixture.emulator.meeting_map();
        let tags_before = fixture.emulator.stored_tags(&fixture.meeting_arn);

        let (status, body) = fixture
            .emulator
            .call(row.method, &row.path, row.body.as_ref(), row.signed, &[])
            .await;
        assert_eq!(
            status, row.expected_status,
            "case {:?}: expected HTTP {}, got {status} with {body:?}",
            row.route, row.expected_status
        );

        let map_after = fixture.emulator.meeting_map();
        let tags_after = fixture.emulator.stored_tags(&fixture.meeting_arn);

        if row.writes_the_map {
            assert_ne!(
                map_before, map_after,
                "case {:?}: this route writes the stored-meeting map, but the map is unchanged \
                 at {map_after:?}",
                row.route
            );
        } else {
            assert_eq!(
                map_before, map_after,
                "case {:?}: this route only reads the stored-meeting map, but it left {map_after:?} \
                 where the caller before it saw {map_before:?}",
                row.route
            );
        }

        if row.writes_the_tags {
            assert_ne!(
                tags_before, tags_after,
                "case {:?}: this route writes the resource's tags, but they are unchanged at \
                 {tags_after:?}",
                row.route
            );
        } else {
            assert_eq!(
                tags_before, tags_after,
                "case {:?}: this route writes no tags, but it left {tags_after:?} where the \
                 caller before it saw {tags_before:?}",
                row.route
            );
        }
    }
}

/// One dialled media address: the address, what the dialling client presents, and the status
/// the plane answers it with.
struct DialledCase {
    case: &'static str,
    path: String,
    /// The handshake fields the client sends, or none for an ordinary request.
    fields: &'static [(&'static str, &'static str)],
    expected_status: u16,
}

/// RULE, on the one route of this service that is not a modelled operation: serving a dialled
/// media address RESOLVES the address against the stored-meeting map — which is why the census
/// lists the media plane among the map's readers — and writes nothing, whichever of its answers
/// the dialling client earns.
///
/// The cases span what the plane decides from that map: a meeting it holds and one it does not,
/// and a handshake beside an ordinary request. The answers differ per case, which is what shows
/// the map was READ; the map is identical after every one of them.
#[tokio::test]
async fn dialling_a_published_media_address_reads_the_map_and_writes_nothing() {
    let fixture = fixture().await;

    // The published path with the fixture's meeting replaced by an id this store holds nothing
    // under, so one case dials an address of a meeting that does not exist.
    let absent_path = fixture
        .signaling_path
        .replace(&fixture.meeting_id, ABSENT_MEETING_ID);
    assert_ne!(
        absent_path, fixture.signaling_path,
        "case \"setup\": the dialled path must carry the MeetingId, got {:?}",
        fixture.signaling_path
    );

    let cases: Vec<DialledCase> = vec![
        DialledCase {
            case: "an ordinary request to an address dialled as a session",
            path: fixture.signaling_path.clone(),
            fields: &[],
            expected_status: UPGRADE_REQUIRED,
        },
        DialledCase {
            case: "a handshake for a meeting this store holds, presenting no join token",
            path: fixture.signaling_path.clone(),
            fields: &HANDSHAKE_FIELDS,
            expected_status: NOT_AUTHENTICATED,
        },
        DialledCase {
            case: "a handshake for a meeting this store does not hold",
            path: absent_path,
            fields: &HANDSHAKE_FIELDS,
            expected_status: NO_SUCH_MEETING,
        },
    ];

    for DialledCase {
        case,
        path,
        fields,
        expected_status,
    } in cases
    {
        let map_before = fixture.emulator.meeting_map();
        // A client handed a published media address holds no credential to sign with.
        let (status, body) = fixture
            .emulator
            .call("GET", &path, None, false, fields)
            .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with {body:?}"
        );
        let map_after = fixture.emulator.meeting_map();
        assert_eq!(
            map_before, map_after,
            "case {case:?}: dialling a published address left {map_after:?} where the caller \
             before it saw {map_before:?}"
        );
    }
}

/// RULE, from the other side: repeating a route that only reads the map answers the same thing
/// however many times it is called, and a write that happens in between is the ONLY thing that
/// changes the answer.
#[tokio::test]
async fn repeating_a_read_answers_what_the_first_call_answered() {
    let fixture = fixture().await;
    let meeting_id = &fixture.meeting_id;
    let attendee_id = &fixture.attendee_id;

    let reads: Vec<(&str, String)> = vec![
        ("GetMeeting", format!("/meetings/{meeting_id}")),
        (
            "GetAttendee",
            format!("/meetings/{meeting_id}/attendees/{attendee_id}"),
        ),
        (
            "ListAttendees",
            format!("/meetings/{meeting_id}/attendees?max-results=100"),
        ),
        (
            "ListTagsForResource",
            format!("/tags?arn={}", encode(&fixture.meeting_arn)),
        ),
    ];

    for (route, path) in &reads {
        let (first_status, first_body) = fixture.emulator.operation("GET", path, None).await;
        let (second_status, second_body) = fixture.emulator.operation("GET", path, None).await;
        let (third_status, third_body) = fixture.emulator.operation("GET", path, None).await;
        assert_eq!(
            (first_status, &first_body),
            (second_status, &second_body),
            "case {route:?}: the second call answered {second_status} {second_body:?} where the \
             first answered {first_status} {first_body:?}"
        );
        assert_eq!(
            (first_status, &first_body),
            (third_status, &third_body),
            "case {route:?}: the third call answered {third_status} {third_body:?} where the \
             first answered {first_status} {first_body:?}"
        );
    }

    // And the one thing that does change what a read answers: a write between two of them.
    let (status, body) = fixture
        .emulator
        .operation(
            "POST",
            &format!("/meetings/{meeting_id}/attendees"),
            Some(&json!({ "ExternalUserId": "user-added-between-two-reads" })),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateAttendee between the reads expected 200, got {status} with {body:?}"
    );
    let (listed_status, listed_body) = fixture
        .emulator
        .operation(
            "GET",
            &format!("/meetings/{meeting_id}/attendees?max-results=100"),
            None,
        )
        .await;
    assert_eq!(
        listed_status, 200,
        "case \"ListAttendees after a create\": expected 200, got {listed_status} \
         with {listed_body:?}"
    );
    let listed = listed_body["Attendees"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        listed, 3,
        "case \"ListAttendees after a create\": expected the two the fixture created plus the \
         one added between the reads, got {listed} in {listed_body:?}"
    );
}
