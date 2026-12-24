// SPDX-License-Identifier: CC0-1.0

//! The ONE request-level refusal sequence both creates read before anything is resolved,
//! minted or stored.
//!
//! The rule under test: which facts a create reads about its own REQUEST, and in which
//! order, is one statement for the two operations that create a meeting
//! (`state::meeting_create_refusal`) — the documented rules on `ExternalMeetingId`, then the
//! closed list of Regions documented on `MediaRegion`, then the co-requirement documented on
//! the top value of each maximum-resolution axis of `MeetingFeatures`. A request breaking
//! more than one is therefore answered about the FIRST of them, with the same status, the
//! same modelled `BadRequestException` and the same sentence whichever of `CreateMeeting`
//! and `CreateMeetingWithAttendees` it was sent through, and a refused request leaves the
//! store exactly as it was.
//!
//! Nothing a client sees changes with the sequence being stated once: these cases pin the
//! answers, so the two creates cannot drift apart by gaining a rule, losing one or swapping
//! two of them.
//!
//! The table spans what the sequence generalises over: which of the three rules a request
//! breaks (each on its own), which COMBINATION of them it breaks at once (so the order the
//! sequence reads them in is pinned, not just the set), the two ways the external identifier
//! rules refuse a value (an out-of-pattern character and the reserved prefix, the latter in
//! the casing the documentation calls case-insensitive), a Region outside the documented
//! list and one spelled in a casing the list does not name, each maximum-resolution axis at
//! its top value, and requests that break nothing — crossed with both creates.
//!
//! The refusal each row expects is NOT read from the sequence under test: it is composed
//! here from the three individual shared rules, in the order the request's own members are
//! documented, so a sequence that reordered or dropped one of them fails these cases.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::ops::types::{
    AttendeeFeatures, ContentFeatures, MeetingFeaturesConfiguration, VideoFeatures,
};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// An operation that mints a meeting, and the route it is reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Create {
    /// `POST /meetings`.
    Meeting,
    /// `POST /meetings?operation=create-attendees`, which carries its `@required`
    /// `Attendees` list.
    MeetingWithAttendees,
}

/// Both creates the one sequence has to govern.
const CREATES: [Create; 2] = [Create::Meeting, Create::MeetingWithAttendees];

impl Create {
    fn name(self) -> &'static str {
        match self {
            Create::Meeting => "CreateMeeting",
            Create::MeetingWithAttendees => "CreateMeetingWithAttendees",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Create::Meeting => "/meetings",
            Create::MeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }

    /// A short tag, used to keep the `ClientRequestToken`s of the two creates distinct
    /// within one row.
    fn slug(self) -> &'static str {
        match self {
            Create::Meeting => "m",
            Create::MeetingWithAttendees => "mwa",
        }
    }
}

/// One row's request members, as the two creates share them.
#[derive(Debug, Clone)]
struct Request {
    external_meeting_id: &'static str,
    media_region: &'static str,
    /// `MeetingFeatures` as the shared rules take them, or `None` when the row names none.
    /// The request body is rendered FROM this value ([`features_body`]), so what the rules
    /// are asked about and what the wire carries cannot disagree.
    features: Option<MeetingFeaturesConfiguration>,
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// A named member of the body, as a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The `MeetingId` of the `Meeting` a reply carries, when it carries one.
    fn meeting_id(&self) -> Option<String> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// What one route answered a row with, reduced to the three things a client branches on and
/// named by the route that gave it, so a disagreement between the two creates reads as which
/// of them answered what.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Answer {
    route: &'static str,
    status: u16,
    error_code: Option<String>,
    message: Option<String>,
}

impl Answer {
    /// The answer WITHOUT the route that gave it, which is what the two creates must agree
    /// on.
    fn answered(&self) -> (u16, Option<&str>, Option<&str>) {
        (
            self.status,
            self.error_code.as_deref(),
            self.message.as_deref(),
        )
    }
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it. The engine is kept beside the router so a case can
/// read back how many meetings a refused create left behind.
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
            .map(|wire| wire.rsplit('#').next().unwrap_or(wire).to_string());
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        // restJson1 carries the wire error code in `x-amzn-errortype`; fall back to the
        // body's `__type` so a missing header never reads as "no error code".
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

    /// Send one create carrying `request`, through `create`.
    async fn create(&self, create: Create, token: &str, request: &Request) -> Reply {
        let mut body = json!({
            "ClientRequestToken": token,
            "MediaRegion": request.media_region,
            "ExternalMeetingId": request.external_meeting_id,
        });
        if let Some(features) = request.features.as_ref() {
            body["MeetingFeatures"] = features_body(features);
        }
        if create == Create::MeetingWithAttendees {
            body["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
        }
        self.call("POST", create.path(), Some(&body)).await
    }

    /// Read a meeting back the way a later caller does.
    async fn get_meeting(&self, meeting_id: &str) -> Reply {
        self.call("GET", &format!("/meetings/{meeting_id}"), None)
            .await
    }

    /// How many meetings the store holds.
    fn held(&self) -> usize {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let held = service.lock().meetings.len();
        held
    }
}

/// A row's `MeetingFeatures` as the request body carries them
/// (`smithy_query(query="shape",shape="MeetingFeaturesConfiguration")`: the `Video`,
/// `Content` and `Attendee` members these rows name).
fn features_body(features: &MeetingFeaturesConfiguration) -> Value {
    let mut config = Map::new();
    if let Some(video) = features.video.as_ref() {
        config.insert(
            "Video".to_string(),
            json!({ "MaxResolution": video.max_resolution }),
        );
    }
    if let Some(content) = features.content.as_ref() {
        config.insert(
            "Content".to_string(),
            json!({ "MaxResolution": content.max_resolution }),
        );
    }
    if let Some(attendee) = features.attendee.as_ref() {
        config.insert(
            "Attendee".to_string(),
            json!({ "MaxCount": attendee.max_count }),
        );
    }
    Value::Object(config)
}

/// The sentence a row's request earns, composed HERE from the three individual shared rules
/// in the order the request's own members are documented — the external identifier, then the
/// Region, then the features — rather than read from the sequence under test, so a sequence
/// that reordered or dropped one of them fails the rows below.
fn expected_message(request: &Request) -> Option<String> {
    state::external_identifier_refusal(
        state::EXTERNAL_MEETING_ID_MEMBER,
        request.external_meeting_id,
    )
    .or_else(|| state::media_region_refusal(state::MEDIA_REGION_MEMBER, request.media_region))
    .or_else(|| state::attendee_max_count_refusal(request.features.as_ref()))
    .and_then(|payload| payload.message)
}

/// `MeetingFeatures` asking for the top resolution of the video axis, with no attendee count
/// beside it.
fn top_video_resolution() -> MeetingFeaturesConfiguration {
    MeetingFeaturesConfiguration {
        video: Some(VideoFeatures {
            max_resolution: Some("FHD".to_string()),
        }),
        ..MeetingFeaturesConfiguration::default()
    }
}

/// `MeetingFeatures` asking for the top resolution of the content axis, with no attendee
/// count beside it.
fn top_content_resolution() -> MeetingFeaturesConfiguration {
    MeetingFeaturesConfiguration {
        content: Some(ContentFeatures {
            max_resolution: Some("UHD".to_string()),
        }),
        ..MeetingFeaturesConfiguration::default()
    }
}

/// The rows: every way one request can break the sequence, every combination that breaks
/// more than one of its rules at once, and requests that break none.
///
/// The values of the two members come from the documentation each rule is stated on: the
/// admitted character class and the reserved prefix of `ExternalMeetingId`, the closed list
/// of Regions of `MediaRegion` (`state::AVAILABLE_MEDIA_REGIONS`), and the top value of each
/// maximum-resolution axis (`FHD` for `Video`, `UHD` for `Content`).
fn rows() -> Vec<(&'static str, Request)> {
    let fhd = top_video_resolution();
    let uhd = top_content_resolution();
    let good_region = "us-east-1";
    let bad_region = "mars-central-1";
    // A Region name the documented list spells in lower case only.
    let miscased_region = "US-EAST-1";
    let good_id = "meeting-one";
    // `~` is outside the documented character class.
    let out_of_pattern_id = "meeting~one";
    let reserved_id = "aws:meeting-one";
    // "Case insensitive.", so the reserved namespace is not entered by recasing it.
    let miscased_reserved_id = "AwS:meeting-one";

    vec![
        (
            "nothing broken",
            Request {
                external_meeting_id: good_id,
                media_region: good_region,
                features: None,
            },
        ),
        (
            "nothing broken, a top resolution beside its count",
            Request {
                external_meeting_id: good_id,
                media_region: good_region,
                features: Some(MeetingFeaturesConfiguration {
                    attendee: Some(AttendeeFeatures { max_count: Some(7) }),
                    ..top_video_resolution()
                }),
            },
        ),
        (
            "an out-of-pattern external identifier",
            Request {
                external_meeting_id: out_of_pattern_id,
                media_region: good_region,
                features: None,
            },
        ),
        (
            "a reserved external identifier",
            Request {
                external_meeting_id: reserved_id,
                media_region: good_region,
                features: None,
            },
        ),
        (
            "a reserved external identifier in another casing",
            Request {
                external_meeting_id: miscased_reserved_id,
                media_region: good_region,
                features: None,
            },
        ),
        (
            "a Region outside the documented list",
            Request {
                external_meeting_id: good_id,
                media_region: bad_region,
                features: None,
            },
        ),
        (
            "a Region in a casing the documented list does not name",
            Request {
                external_meeting_id: good_id,
                media_region: miscased_region,
                features: None,
            },
        ),
        (
            "the top video resolution without the count",
            Request {
                external_meeting_id: good_id,
                media_region: good_region,
                features: Some(fhd.clone()),
            },
        ),
        (
            "the top content resolution without the count",
            Request {
                external_meeting_id: good_id,
                media_region: good_region,
                features: Some(uhd.clone()),
            },
        ),
        (
            "an out-of-pattern identifier and a Region outside the list",
            Request {
                external_meeting_id: out_of_pattern_id,
                media_region: bad_region,
                features: None,
            },
        ),
        (
            "a reserved identifier and the top video resolution without the count",
            Request {
                external_meeting_id: reserved_id,
                media_region: good_region,
                features: Some(fhd.clone()),
            },
        ),
        (
            "a Region outside the list and the top content resolution without the count",
            Request {
                external_meeting_id: good_id,
                media_region: bad_region,
                features: Some(uhd.clone()),
            },
        ),
        (
            "all three broken at once",
            Request {
                external_meeting_id: out_of_pattern_id,
                media_region: bad_region,
                features: Some(fhd),
            },
        ),
    ]
}

/// RULE: a create reads three facts about its REQUEST, in one order, before anything is
/// resolved, minted or stored — so each of the two creates answers every request with the
/// modelled `BadRequestException` (HTTP 400) and the sentence of the FIRST rule it breaks,
/// stores nothing when it refuses, and mints a readable meeting when it breaks none.
#[tokio::test]
async fn both_creates_read_the_one_request_refusal_sequence() {
    let emulator = Emulator::new();
    let mut refused_rows = 0usize;
    let mut served_rows = 0usize;

    for (index, (case, request)) in rows().into_iter().enumerate() {
        let expected = expected_message(&request);
        for create in CREATES {
            let name = create.name();
            let held_before = emulator.held();
            let token = format!("tok-{index}-{}", create.slug());
            let reply = emulator.create(create, &token, &request).await;

            match expected.as_deref() {
                Some(message) => {
                    refused_rows += 1;
                    assert_eq!(
                        (
                            reply.status,
                            reply.error_code.as_deref(),
                            reply.text("Message").as_deref()
                        ),
                        (400, Some("BadRequestException"), Some(message)),
                        "case {case:?} ({name}): expected the modelled 400 for the first rule \
                         broken, got {} {:?} with {:?}",
                        reply.status,
                        reply.error_code,
                        reply.body
                    );
                    assert!(
                        reply.meeting_id().is_none(),
                        "case {case:?} ({name}): a refused create must announce no meeting, \
                         got {:?}",
                        reply.body
                    );
                    assert_eq!(
                        emulator.held(),
                        held_before,
                        "case {case:?} ({name}): a refused create must store nothing, the \
                         store held {held_before} meetings before it"
                    );
                }
                None => {
                    served_rows += 1;
                    assert_eq!(
                        (reply.status, reply.error_code.as_deref()),
                        (200, None),
                        "case {case:?} ({name}): expected 200, got {} {:?} with {:?}",
                        reply.status,
                        reply.error_code,
                        reply.body
                    );
                    let meeting_id = reply.meeting_id().unwrap_or_else(|| {
                        panic!("case {case:?} ({name}): no Meeting.MeetingId in {:?}", reply.body)
                    });
                    let read = emulator.get_meeting(&meeting_id).await;
                    assert_eq!(
                        read.status, 200,
                        "case {case:?} ({name}): GetMeeting expected 200, got {} with {:?}",
                        read.status, read.body
                    );
                }
            }
        }
    }

    assert!(
        refused_rows > 0 && served_rows > 0,
        "the table must both refuse and serve requests, got {refused_rows} refused and \
         {served_rows} served"
    );
}

/// RULE (one request, one answer): the two creates read the SAME sequence, so for every row
/// — including the ones that break more than one of its rules — the status, the modelled
/// error class and the sentence they answer with are byte for byte the same.
#[tokio::test]
async fn the_two_creates_answer_every_request_alike() {
    let emulator = Emulator::new();

    for (index, (case, request)) in rows().into_iter().enumerate() {
        let mut answers: Vec<Answer> = Vec::new();
        for create in CREATES {
            let token = format!("tok-alike-{index}-{}", create.slug());
            let reply = emulator.create(create, &token, &request).await;
            answers.push(Answer {
                route: create.name(),
                status: reply.status,
                error_code: reply.error_code.clone(),
                message: reply.text("Message"),
            });
        }

        let first = answers[0].clone();
        let second = answers[1].clone();
        assert_eq!(
            first.answered(),
            second.answered(),
            "case {case:?}: expected {} and {} to answer alike, got {first:?} against \
             {second:?}",
            first.route,
            second.route
        );
    }
}
