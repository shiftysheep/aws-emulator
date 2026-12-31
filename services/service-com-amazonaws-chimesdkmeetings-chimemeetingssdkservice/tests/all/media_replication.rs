// SPDX-License-Identifier: CC0-1.0

//! MEDIA REPLICATION, end to end over HTTP: what a `PrimaryMeetingId` may name, and what
//! becomes of the replicas attached to a meeting when that meeting is deleted.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over restJson1
//! requests signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal return value.
//!
//! The rules under test, both following from the one fact
//! `CreateMeetingRequest$PrimaryMeetingId` documents ("When specified, replicates the media
//! from the primary meeting to the new meeting",
//! `smithy_query(query="doc",shape="CreateMeetingRequest",member="PrimaryMeetingId")`) — a
//! replica carries no media of its own:
//!
//! 1. a replica does not outlive the primary whose media it replicates, so deleting a meeting
//!    ends every meeting replicating it: each replica's `MeetingId` reads back as one this
//!    service holds no meeting under, while the deleted meeting's own id reads as the meeting
//!    that ended, and meetings replicating ANOTHER primary — and meetings replicating nothing
//!    — are untouched;
//! 2. a meeting that is itself a replica has no media of its own for a further meeting to
//!    replicate, so naming it as `PrimaryMeetingId` is refused with the modelled
//!    `BadRequestException` and nothing is persisted under that request's
//!    `ClientRequestToken`.
//!
//! The tables span what the rules generalise over: how many replicas one primary carries (one,
//! two, three), whether the primary and the replicas hold attendees, which reader of a removed
//! replica is asked (`GetMeeting`, `ListAttendees`, `CreateAttendee`, and a tagging call on its
//! ARN), which operation created the meeting named as the primary and which operation names it
//! (`CreateMeeting` and `CreateMeetingWithAttendees`, crossed), and whether the primary named
//! is a primary or a replica.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// A string member of the body, or `None` when the body carries none.
    fn text(&self, name: &str) -> Option<&str> {
        self.body.get(name).and_then(Value::as_str)
    }

    /// The `MeetingId` of the meeting this reply reports.
    fn meeting_id(&self) -> Option<&str> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingId"))
            .and_then(Value::as_str)
    }

    /// The `MeetingArn` of the meeting this reply reports.
    fn meeting_arn(&self) -> Option<&str> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingArn"))
            .and_then(Value::as_str)
    }

    /// The `PrimaryMeetingId` of the meeting this reply reports.
    fn primary_meeting_id(&self) -> Option<&str> {
        self.body
            .get("Meeting")
            .and_then(|meeting| meeting.get("PrimaryMeetingId"))
            .and_then(Value::as_str)
    }
}

/// An operation that mints a meeting, and the route it is reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Create {
    /// `POST /meetings`.
    Meeting,
    /// `POST /meetings?operation=create-attendees`, which carries its `@required`
    /// `Attendees` list.
    MeetingWithAttendees,
}

/// Both operations that take a `PrimaryMeetingId`.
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
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached
/// the way the production router reaches it.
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

    /// Create a meeting through `create`, optionally replicating `primary`'s media.
    async fn create_meeting(
        &self,
        create: Create,
        token: &str,
        external_meeting_id: &str,
        primary: Option<&str>,
    ) -> Reply {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": external_meeting_id,
        });
        if let Some(primary) = primary {
            request["PrimaryMeetingId"] = json!(primary);
        }
        if create == Create::MeetingWithAttendees {
            // The list is `@required` on this route, and its items may carry no capability
            // set: a replica's attendees' capabilities are not the replica's to set.
            request["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
        }
        self.call("POST", create.path(), Some(&request)).await
    }

    /// Create a meeting and answer its minted `MeetingId`.
    async fn new_meeting(
        &self,
        create: Create,
        token: &str,
        external_meeting_id: &str,
        primary: Option<&str>,
    ) -> String {
        let reply = self
            .create_meeting(create, token, external_meeting_id, primary)
            .await;
        assert_eq!(
            reply.status,
            200,
            "{} {token:?}: expected 200, got {} with {:?}",
            create.name(),
            reply.status,
            reply.body
        );
        reply
            .meeting_id()
            .unwrap_or_else(|| panic!("{} {token:?} returned no MeetingId", create.name()))
            .to_string()
    }

    async fn get_meeting(&self, meeting_id: &str) -> Reply {
        self.call("GET", &format!("/meetings/{meeting_id}"), None)
            .await
    }

    async fn list_attendees(&self, meeting_id: &str) -> Reply {
        self.call("GET", &format!("/meetings/{meeting_id}/attendees"), None)
            .await
    }

    async fn create_attendee(&self, meeting_id: &str, external_user_id: &str) -> Reply {
        self.call(
            "POST",
            &format!("/meetings/{meeting_id}/attendees"),
            Some(&json!({ "ExternalUserId": external_user_id })),
        )
        .await
    }

    async fn delete_meeting(&self, meeting_id: &str) -> Reply {
        self.call("DELETE", &format!("/meetings/{meeting_id}"), None)
            .await
    }

    async fn tag(&self, resource_arn: &str) -> Reply {
        self.call(
            "POST",
            "/tags?operation=tag-resource",
            Some(&json!({
                "ResourceARN": resource_arn,
                "Tags": [{ "Key": "env", "Value": "dev" }],
            })),
        )
        .await
    }

    /// The `MeetingArn` a meeting reports, read back through `GetMeeting`.
    async fn meeting_arn(&self, meeting_id: &str) -> String {
        let reply = self.get_meeting(meeting_id).await;
        reply
            .meeting_arn()
            .unwrap_or_else(|| panic!("GetMeeting {meeting_id:?} returned no MeetingArn"))
            .to_string()
    }
}

/// One row of the cascade table: how the primary and its replicas are populated.
#[derive(Debug, Clone, Copy)]
struct CascadeCase {
    case: &'static str,
    /// A short tag of the characters `ClientRequestToken` admits (modelled pattern
    /// `^[-_a-zA-Z0-9]*$`), keeping one row's tokens distinct from another's.
    slug: &'static str,
    /// Which operation creates the primary and its replicas.
    create: Create,
    /// How many meetings replicate the primary.
    replicas: usize,
    /// How many attendees each replica is given before the primary is deleted.
    attendees_per_replica: usize,
    /// How many attendees the primary itself is given.
    primary_attendees: usize,
}

/// Assert one reply is the modelled refusal for a `MeetingId` this service holds no meeting
/// under: 404 `NotFoundException`, worded by the one place this service words it
/// (`state::meeting_not_found`).
fn assert_absent_meeting(case: &str, reader: &str, meeting_id: &str, reply: &Reply) {
    let expected = state::meeting_not_found(meeting_id)
        .message
        .expect("the shared refusal carries a message");
    assert_eq!(
        (reply.status, reply.error_code.as_deref(), reply.text("Message")),
        (404, Some("NotFoundException"), Some(expected.as_str())),
        "case {case:?}: {reader} on {meeting_id:?} expected the modelled 404 \
         NotFoundException {expected:?}, got {} {:?} with {:?}",
        reply.status,
        reply.error_code,
        reply.body
    );
}

/// RULE 1: deleting a meeting ends every meeting replicating its media — each of those
/// replicas reads back as a `MeetingId` this service holds no meeting under, for every reader
/// of it — while the deleted meeting's own id reads as the meeting that ended and every
/// meeting replicating something else, or nothing, is left alone.
#[tokio::test]
async fn deleting_a_primary_ends_every_meeting_replicating_it() {
    let cases: [CascadeCase; 4] = [
        CascadeCase {
            case: "one replica, no attendees anywhere",
            slug: "one",
            create: Create::Meeting,
            replicas: 1,
            attendees_per_replica: 0,
            primary_attendees: 0,
        },
        CascadeCase {
            case: "two replicas, each with an attendee, primary with two",
            slug: "two",
            create: Create::Meeting,
            replicas: 2,
            attendees_per_replica: 1,
            primary_attendees: 2,
        },
        CascadeCase {
            case: "three replicas, two attendees each",
            slug: "three",
            create: Create::Meeting,
            replicas: 3,
            attendees_per_replica: 2,
            primary_attendees: 0,
        },
        CascadeCase {
            case: "replicas created by CreateMeetingWithAttendees",
            slug: "with-attendees",
            create: Create::MeetingWithAttendees,
            replicas: 2,
            attendees_per_replica: 1,
            primary_attendees: 1,
        },
    ];

    for CascadeCase {
        case,
        slug,
        create,
        replicas,
        attendees_per_replica,
        primary_attendees,
    } in cases
    {
        let emulator = Emulator::new();

        // The primary, the replicas attached to it, and the two meetings that must survive:
        // one replicating nothing, and one replicating a DIFFERENT primary.
        let primary = emulator
            .new_meeting(create, &format!("tok-primary-{slug}"), "ext-primary", None)
            .await;
        for index in 0..primary_attendees {
            let added = emulator
                .create_attendee(&primary, &format!("user-primary-{index}"))
                .await;
            assert_eq!(
                added.status, 200,
                "case {case:?}: CreateAttendee on the primary expected 200, got {} with {:?}",
                added.status, added.body
            );
        }

        let mut replica_ids = Vec::new();
        for index in 0..replicas {
            let replica = emulator
                .new_meeting(
                    create,
                    &format!("tok-replica-{slug}-{index}"),
                    &format!("ext-replica-{index}"),
                    Some(&primary),
                )
                .await;
            // The link is recorded at create time, which is what the delete below consults.
            let read = emulator.get_meeting(&replica).await;
            assert_eq!(
                (read.status, read.primary_meeting_id()),
                (200, Some(primary.as_str())),
                "case {case:?}: GetMeeting on replica {index} expected it to report the \
                 primary it was created with, got {} with {:?}",
                read.status,
                read.body
            );
            for seat in 0..attendees_per_replica {
                let added = emulator
                    .create_attendee(&replica, &format!("user-replica-{index}-{seat}"))
                    .await;
                assert_eq!(
                    added.status, 200,
                    "case {case:?}: CreateAttendee on replica {index} expected 200, got {} \
                     with {:?}",
                    added.status, added.body
                );
            }
            replica_ids.push(replica);
        }

        let bystander = emulator
            .new_meeting(create, &format!("tok-bystander-{slug}"), "ext-bystander", None)
            .await;
        let other_primary = emulator
            .new_meeting(create, &format!("tok-other-{slug}"), "ext-other", None)
            .await;
        let other_replica = emulator
            .new_meeting(
                create,
                &format!("tok-other-replica-{slug}"),
                "ext-other-replica",
                Some(&other_primary),
            )
            .await;

        // The ARN of the first replica, read while it still exists, so the tagging route can
        // be asked about it once it is gone.
        let replica_arn = emulator.meeting_arn(&replica_ids[0]).await;

        let deleted = emulator.delete_meeting(&primary).await;
        assert_eq!(
            (deleted.status, deleted.error_code.as_deref()),
            (204, None),
            "case {case:?}: DeleteMeeting on the primary expected the modelled 204, got {} \
             {:?} with {:?}",
            deleted.status,
            deleted.error_code,
            deleted.body
        );

        // Every replica is gone, for every reader of a `MeetingId`.
        for (index, replica) in replica_ids.iter().enumerate() {
            let readers: Vec<(&str, Reply)> = vec![
                ("GetMeeting", emulator.get_meeting(replica).await),
                ("ListAttendees", emulator.list_attendees(replica).await),
                (
                    "CreateAttendee",
                    emulator
                        .create_attendee(replica, &format!("user-after-{index}"))
                        .await,
                ),
            ];
            for (reader, reply) in readers {
                assert_absent_meeting(case, reader, replica, &reply);
            }
        }

        // And its ARN addresses no resource either, so the removal reached the state the
        // whole family reads rather than only this service's readers.
        let tagged = emulator.tag(&replica_arn).await;
        assert_eq!(
            (tagged.status, tagged.text("Message")),
            (400, Some(state::INVALID_MEETING_ID_MESSAGE)),
            "case {case:?}: TagResource on the ended replica's ARN expected the modelled 400 \
             {:?}, got {} with {:?}",
            state::INVALID_MEETING_ID_MESSAGE,
            tagged.status,
            tagged.body
        );

        // The meeting the call NAMED reports its own outcome: it ended.
        let ended = emulator.get_meeting(&primary).await;
        let ended_message = state::meeting_ended()
            .message
            .expect("the shared refusal carries a message");
        assert_eq!(
            (ended.status, ended.error_code.as_deref(), ended.text("Message")),
            (404, Some("NotFoundException"), Some(ended_message.as_str())),
            "case {case:?}: GetMeeting on the deleted primary expected the modelled 404 \
             {ended_message:?}, got {} {:?} with {:?}",
            ended.status,
            ended.error_code,
            ended.body
        );

        // Nothing else was ended: a meeting replicating nothing, a primary of its own, and a
        // replica of THAT primary all still answer.
        for (what, meeting_id) in [
            ("the meeting replicating nothing", &bystander),
            ("another primary", &other_primary),
            ("a replica of another primary", &other_replica),
        ] {
            let read = emulator.get_meeting(meeting_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: GetMeeting on {what} expected 200, got {} with {:?}",
                read.status, read.body
            );
        }
    }
}

/// The `ClientRequestToken` an ended replica was created with names no meeting afterwards:
/// reusing it creates a FRESH meeting rather than replaying the one the cascade removed.
#[tokio::test]
async fn an_ended_replicas_idempotency_token_names_no_meeting() {
    let emulator = Emulator::new();
    let primary = emulator
        .new_meeting(Create::Meeting, "tok-primary", "ext-primary", None)
        .await;
    let replica = emulator
        .new_meeting(
            Create::Meeting,
            "tok-replica",
            "ext-replica",
            Some(&primary),
        )
        .await;

    let deleted = emulator.delete_meeting(&primary).await;
    assert_eq!(
        deleted.status, 204,
        "DeleteMeeting on the primary expected 204, got {} with {:?}",
        deleted.status, deleted.body
    );

    let replayed = emulator
        .new_meeting(Create::Meeting, "tok-replica", "ext-replica-again", None)
        .await;
    assert_ne!(
        replayed, replica,
        "the token of an ended replica must name no meeting, got the removed replica back"
    );
    let read = emulator.get_meeting(&replayed).await;
    assert_eq!(
        read.status, 200,
        "GetMeeting on the meeting the reused token created expected 200, got {} with {:?}",
        read.status, read.body
    );
}

/// RULE 2: a meeting that is itself a replica cannot be named as `PrimaryMeetingId` — the
/// create is refused with the modelled `BadRequestException` and persists nothing under its
/// `ClientRequestToken`, while naming a genuine primary creates the replica.
///
/// Crossed over both operations that take the member, in both roles: the one that created the
/// meeting being named, and the one naming it.
#[tokio::test]
async fn a_replica_cannot_be_named_as_the_primary_meeting() {
    for created_by in CREATES {
        for naming in CREATES {
            let case = format!(
                "a replica created by {} named as primary by {}",
                created_by.name(),
                naming.name()
            );
            let emulator = Emulator::new();

            let primary = emulator
                .new_meeting(created_by, "tok-primary", "ext-primary", None)
                .await;
            // Naming a genuine primary is what the member is for: it is served.
            let replica = emulator
                .new_meeting(created_by, "tok-replica", "ext-replica", Some(&primary))
                .await;

            // Naming the REPLICA is refused, with the sentence this service words that
            // refusal with in the one place it states it.
            let refused = emulator
                .create_meeting(naming, "tok-chained", "ext-chained", Some(&replica))
                .await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code.as_deref(),
                    refused.text("Message")
                ),
                (
                    400,
                    Some("BadRequestException"),
                    Some(state::INVALID_PRIMARY_MEETING_MESSAGE)
                ),
                "case {case:?}: expected the modelled 400 BadRequestException {:?}, got {} \
                 {:?} with {:?}",
                state::INVALID_PRIMARY_MEETING_MESSAGE,
                refused.status,
                refused.error_code,
                refused.body
            );
            assert!(
                refused.meeting_id().is_none(),
                "case {case:?}: a refused create must mint no meeting, got {:?}",
                refused.body
            );

            // Nothing was persisted under the refused request's token: the same token with
            // the genuine primary creates the replica it asks for.
            let retried = emulator
                .create_meeting(naming, "tok-chained", "ext-chained", Some(&primary))
                .await;
            assert_eq!(
                retried.status,
                200,
                "case {case:?}: the refused token reused with the genuine primary expected \
                 200, got {} with {:?}",
                retried.status,
                retried.body
            );
            assert_eq!(
                retried.primary_meeting_id(),
                Some(primary.as_str()),
                "case {case:?}: the retried create must replicate the primary it named, got \
                 {:?}",
                retried.body
            );
        }
    }
}
