// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHICH address the `MediaPlacement` of a MINTED meeting is
//! announced on.
//!
//! Each case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `chime` signing name — so what is asserted is what an AWS SDK
//! client would see, not an internal return value.
//!
//! The rule under test: every member of a meeting's `MediaPlacement` is an address on the
//! `host[:port]` of the ONE endpoint this emulator serves its whole surface at — the
//! deployment's own published base — so it is a function of that base and the `MeetingId`
//! alone and of nothing the request that projects the meeting carried. A meeting therefore
//! reports one set of endpoints however it is reached: the create that minted it, a replay
//! of that create and every later read all announce the same addresses, whatever `Host`
//! each of those requests was addressed by.
//!
//! What `meeting_projection.rs` pins is the FORM of each member and that one reader is told
//! the same set as the next; what is pinned here is that the MINT itself — the one place
//! both creates build the stored record, which stores no `MediaPlacement` at all — is held
//! to the same address, by driving the create, its replay and the reads of one meeting
//! through DIFFERENT hosts in one row.
//!
//! The table spans what the rule generalises over: the base this emulator is served at
//! (none at all, a loopback address with a port, an IPv6 literal with a port, a name with a
//! port), which of the two operations that mint a meeting was used, and the host the create
//! itself was addressed by (a loopback address, one of AWS's own hostnames, an IPv6
//! literal, none at all) — none of which any announced address depends on.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names the `chime` signing name
/// this service publishes (`OPERATIONS.md`, `## Wire protocol`). The scope is how the
/// router picks the claiming service; the signature itself is never checked here, since
/// the harness turns request authentication off.
const SIGNED_FOR_CHIME: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDTESTCHIME/20260101/us-east-1/chime/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// Every member of the modelled `MediaPlacement` shape, each of which carries an address
/// (`smithy_query(query="shape",shape="MediaPlacement",
/// model_path="services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json")`).
const MEDIA_PLACEMENT_MEMBERS: &[&str] = &[
    "AudioHostUrl",
    "AudioFallbackUrl",
    "SignalingUrl",
    "TurnControlUrl",
    "ScreenDataUrl",
    "ScreenSharingUrl",
    "ScreenViewingUrl",
    "EventIngestionUrl",
];

/// The hosts the three requests of one row are addressed by, in order: the create, the
/// replay of that create, and the reads. They differ from each other and from the base the
/// emulator is served at, so a member composed on any one of them would break the row.
const READ_HOSTS: &[Option<&str>] = &[
    Some("127.0.0.1:9297"),
    Some("meetings-chime.eu-west-1.amazonaws.com"),
    Some("[::1]:9443"),
    None,
];

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

/// The emulator under test: ONE shared engine with this service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    /// Served at `base` — the base URL `OperationContext::endpoint` reports — or, for
    /// `None`, on no port at all, which is the harness default.
    fn served_at(base: Option<&str>) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        if let Some(base) = base {
            router.set_url_base(
                smithy_server_runtime::EndpointUrl::parse(base)
                    .expect("the test endpoint base is a bare https URL"),
            );
        }
        Self { router }
    }

    /// Dispatch one request from a client that ADDRESSED `host`; `None` for a client that
    /// names no host of its own, where the request URI carries this service's published
    /// endpoint — which is what an SDK sends.
    async fn call_as(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        host: Option<&str>,
    ) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://meetings-chime.us-east-1.amazonaws.com{path}"))
            .header("authorization", SIGNED_FOR_CHIME)
            .header("content-type", "application/json");
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }
}

/// Which of the two operations that mint a meeting a row goes through, and the route it is
/// reached at (`OPERATIONS.md`).
#[derive(Debug, Clone, Copy)]
enum Minter {
    CreateMeeting,
    CreateMeetingWithAttendees,
}

impl Minter {
    fn route(self) -> &'static str {
        match self {
            Self::CreateMeeting => "/meetings",
            Self::CreateMeetingWithAttendees => "/meetings?operation=create-attendees",
        }
    }

    /// The create request body, which differs only in the `Attendees` list
    /// `CreateMeetingWithAttendees` requires.
    fn request(self, token: &str, external_meeting_id: &str) -> Value {
        let mut request = json!({
            "ClientRequestToken": token,
            "MediaRegion": "ap-southeast-2",
            "ExternalMeetingId": external_meeting_id,
        });
        if matches!(self, Self::CreateMeetingWithAttendees) {
            request["Attendees"] = json!([{ "ExternalUserId": "user-announced-address" }]);
        }
        request
    }
}

/// One row: the base this emulator is served at, the `host[:port]` every announced address
/// must then name, which operation minted the meeting, and the host the CREATE itself was
/// addressed by.
#[derive(Debug)]
struct Case {
    name: &'static str,
    /// The base `OperationContext::endpoint` reports, or `None` for an emulator served on
    /// no port at all.
    served_at: Option<&'static str>,
    /// The authority every member must name: the `host[:port]` of `served_at`, and
    /// `smithy_server_runtime::UNSERVED_URL_BASE`'s own host for an unserved emulator.
    authority: &'static str,
    minter: Minter,
    /// The host the create was addressed by, or `None` for an SDK client that names only
    /// this service's published endpoint on the request URI.
    created_by_host: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "an unserved emulator, minted by a client on the loopback address",
            served_at: None,
            authority: "emulator.invalid",
            minter: Minter::CreateMeeting,
            created_by_host: Some("127.0.0.1:40305"),
        },
        Case {
            name: "an unserved emulator, minted with attendees by an SDK client",
            served_at: None,
            authority: "emulator.invalid",
            minter: Minter::CreateMeetingWithAttendees,
            created_by_host: None,
        },
        Case {
            name: "served on a loopback port, minted by a client that resolves AWS's hosts",
            served_at: Some("https://127.0.0.1:40305"),
            authority: "127.0.0.1:40305",
            minter: Minter::CreateMeeting,
            created_by_host: Some("meetings-chime.us-east-1.amazonaws.com"),
        },
        Case {
            name: "served on a loopback port, minted with attendees by a client on localhost",
            served_at: Some("https://127.0.0.1:40305"),
            authority: "127.0.0.1:40305",
            minter: Minter::CreateMeetingWithAttendees,
            created_by_host: Some("localhost:9297"),
        },
        Case {
            name: "served on an IPv6 port, minted by a client on another IPv6 literal",
            served_at: Some("https://[::1]:9443"),
            authority: "[::1]:9443",
            minter: Minter::CreateMeeting,
            created_by_host: Some("[fe80::1]:9443"),
        },
        Case {
            name: "served at a name, minted with attendees by a client on the loopback",
            served_at: Some("https://emulator.test:8443"),
            authority: "emulator.test:8443",
            minter: Minter::CreateMeetingWithAttendees,
            created_by_host: Some("127.0.0.1:8443"),
        },
    ]
}

fn string_member(record: &Value, member: &str) -> String {
    record
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("member `{member}` is not a string in {record:?}"))
        .to_string()
}

/// The `host[:port]` an announced member names: the value itself for the bare `host:port`
/// member, and everything between the scheme and the path or query for a URL. IPv6
/// literals keep their brackets, which is how both a URL and a bare authority carry one.
fn announced_authority_of(case: &str, member: &str, value: &str) -> String {
    let after_scheme = match value.split_once("://") {
        Some((_, rest)) => rest,
        None => value,
    };
    let authority = after_scheme
        .split_once(['/', '?'])
        .map_or(after_scheme, |(authority, _)| authority);
    assert!(
        !authority.is_empty(),
        "case {case:?}: expected {member} to name an address, got {value:?}"
    );
    authority.to_string()
}

/// Every member of `placement` names `authority`, which is the one address this emulator
/// serves its whole surface at.
fn assert_announced_on(case: &str, placement: &Value, authority: &str) {
    for member in MEDIA_PLACEMENT_MEMBERS {
        let value = string_member(placement, member);
        let announced = announced_authority_of(case, member, &value);
        assert_eq!(
            announced, authority,
            "case {case:?}: expected {member} to name the one endpoint this emulator serves \
             its whole surface at ({authority:?}), got authority {announced:?} in {value:?}"
        );
    }
}

/// The rule: a minted meeting's `MediaPlacement` is composed on this emulator's one
/// published endpoint base, so the create, a replay of that create and every read of the
/// meeting announce the same addresses however each of those requests was addressed.
#[tokio::test]
async fn a_minted_meetings_endpoints_are_the_deployments_address_for_every_request() {
    for (index, case) in cases().into_iter().enumerate() {
        let Case {
            name,
            served_at,
            authority,
            minter,
            created_by_host,
        } = case;
        let emulator = Emulator::served_at(served_at);
        let token = format!("tok-announced-address-{index}");
        let request = minter.request(&token, &format!("ext-announced-address-{index}"));

        // The MINT, addressed by a host of the create's own.
        let created = emulator
            .call_as("POST", minter.route(), Some(&request), created_by_host)
            .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: expected the create to answer HTTP 200, got {} with {:?}",
            created.status, created.body
        );
        let meeting = created.body["Meeting"].clone();
        let meeting_id = string_member(&meeting, "MeetingId");
        let announced = meeting["MediaPlacement"].clone();
        assert!(
            announced.is_object(),
            "case {name:?}: expected the create to announce a MediaPlacement, got {meeting:?}"
        );
        assert_announced_on(&format!("{name} (the create)"), &announced, authority);

        // The same create REPLAYED, and the meeting READ, each addressed by a different
        // host: every one of them is told the addresses the create announced.
        for host in READ_HOSTS {
            let replay_case = format!("{name} (replayed, addressed by {host:?})");
            let replayed = emulator
                .call_as("POST", minter.route(), Some(&request), *host)
                .await;
            assert_eq!(
                replayed.status, 200,
                "case {replay_case:?}: expected HTTP 200, got {} with {:?}",
                replayed.status, replayed.body
            );
            let replayed_placement = replayed.body["Meeting"]["MediaPlacement"].clone();
            assert_announced_on(&replay_case, &replayed_placement, authority);
            assert_eq!(
                replayed_placement, announced,
                "case {replay_case:?}: expected the endpoints the create announced, got \
                 {replayed_placement:?}"
            );

            let read_case = format!("{name} (read, addressed by {host:?})");
            let read = emulator
                .call_as("GET", &format!("/meetings/{meeting_id}"), None, *host)
                .await;
            assert_eq!(
                read.status, 200,
                "case {read_case:?}: expected HTTP 200, got {} with {:?}",
                read.status, read.body
            );
            let read_placement = read.body["Meeting"]["MediaPlacement"].clone();
            assert_announced_on(&read_case, &read_placement, authority);
            assert_eq!(
                read_placement, announced,
                "case {read_case:?}: expected the endpoints the create announced, got \
                 {read_placement:?}"
            );
        }
    }
}
