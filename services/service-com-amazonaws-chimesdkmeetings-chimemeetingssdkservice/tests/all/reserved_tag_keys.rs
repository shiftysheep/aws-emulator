// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of WHICH tag keys a caller of this service may mutate.
//!
//! The rule under test: a tag key in the namespace the platform reserves for the tags it sets
//! itself is not a caller's to write or remove, whichever route carries it — so every
//! operation of this service that mutates a resource's tag pairs refuses such a request as a
//! WHOLE with the modelled `BadRequestException` (HTTP 400, `Code` `BadRequest`) before
//! anything is minted or written, and leaves the resource with exactly the tags it already
//! had. A meeting's tags are ONE directory whichever route wrote them: the `Tags` a create
//! carries land in the very directory `TagResource`, `UntagResource` and
//! `ListTagsForResource` read, so the same key under the same ARN cannot be admitted at one
//! route and refused at another.
//!
//! The tables span what the rule generalises over: the ROUTE that carries the key (both
//! creates, which write their `Tags` at create time, plus the tagging write and the tagging
//! removal), the FORM of the key (the reserved namespace on its own, a key under it, a
//! sub-namespace under it, and the namespace spelled in upper and mixed case, since what is
//! reserved is the namespace rather than one casing of it), and whether the reserved key
//! travels ALONE or beside an ordinary key the call would otherwise have applied. The
//! near-miss table spans the keys that merely resemble the namespace — the letters without
//! the separator, the separator replaced, the namespace further along the key — which are
//! ordinary keys a caller writes, reads back and removes.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::{state, EmulatedService};
use service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED;
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::{call, Reply};
use crate::resource_tagging::encode;

/// Keys in the namespace the platform reserves for its own tags.
///
/// Source: `service_common::chime_tags::RESERVED_TAG_KEY_PREFIX` ("the tag-key PREFIX reserved
/// for the tags the platform itself sets on a resource, which no end user writes or removes"),
/// matched without regard to ASCII case — the rows spell it lower, upper and mixed case, on
/// its own, with a key under it and with a sub-namespace under it. Every row is a value the
/// modelled `TagKey` admits (`smithy_query(query="shape",shape="TagKey")`: length 1..128 over
/// `^[a-zA-Z+-=._:/]+$`, whose `+-=` range covers `:`), so each one reaches a handler.
const RESERVED_KEYS: &[(&str, &str)] = &[
    ("the reserved namespace on its own", "aws:"),
    ("a key under the reserved namespace", "aws:owner"),
    (
        "a sub-namespace under the reserved namespace",
        "aws:cloudformation:stack-name",
    ),
    ("the reserved namespace in upper case", "AWS:cost-center"),
    ("the reserved namespace in mixed case", "Aws:Owner"),
];

/// Keys that merely RESEMBLE the reserved namespace and are therefore a caller's own: the
/// namespace is where a key BEGINS and is the letters followed by that separator, so the
/// letters alone, another separator after them and the namespace further along the key are all
/// ordinary keys. Same source as [`RESERVED_KEYS`], read the other way round.
const NEAR_MISS_KEYS: &[(&str, &str)] = &[
    ("the namespace's letters without its separator", "awsowner"),
    ("the namespace's letters with another separator", "aws-owner"),
    ("the namespace's letters alone", "aws"),
    ("the reserved namespace further along the key", "team:aws:owner"),
];

/// An ordinary key/value pair a meeting is created with, so a refused call has something it
/// must have left untouched.
const CREATE_TIME_PAIR: (&str, &str) = ("env", "dev");

/// An ordinary pair a refused WRITE carries beside the reserved key: a tagging call is
/// all-or-nothing, so this one must not be applied either.
const COMPANION_PAIR: (&str, &str) = ("team", "platform");

/// A route of this service that mutates a resource's tag pairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `POST /meetings`, writing its `Tags` under the meeting it mints.
    CreateMeeting,
    /// `POST /meetings?operation=create-attendees`, which writes the same `Tags` the same way.
    CreateMeetingWithAttendees,
    /// `POST /tags?operation=tag-resource`.
    TagResource,
    /// `POST /tags?operation=untag-resource`.
    UntagResource,
}

/// Every route the one rule has to govern.
const ROUTES: [Route; 4] = [
    Route::CreateMeeting,
    Route::CreateMeetingWithAttendees,
    Route::TagResource,
    Route::UntagResource,
];

impl Route {
    fn name(self) -> &'static str {
        match self {
            Route::CreateMeeting => "CreateMeeting",
            Route::CreateMeetingWithAttendees => "CreateMeetingWithAttendees",
            Route::TagResource => "TagResource",
            Route::UntagResource => "UntagResource",
        }
    }

    /// Whether the route MINTS the resource it tags, which is what says where a refusal has
    /// to leave no trace: in the meeting store, or in the tags of a meeting already there.
    fn mints_the_resource(self) -> bool {
        matches!(
            self,
            Route::CreateMeeting | Route::CreateMeetingWithAttendees
        )
    }

    /// The status a SERVED call of this route answers, as its model declares it
    /// (`OPERATIONS.md`: the creates answer 200, the two tagging writes 204).
    fn served_status(self) -> u16 {
        match self {
            Route::CreateMeeting | Route::CreateMeetingWithAttendees => 200,
            Route::TagResource | Route::UntagResource => 204,
        }
    }
}

/// The emulator under test: ONE shared engine with this service mounted on it, plus the engine
/// itself so a test can read back how many meetings a refused create left behind.
///
/// `pub(crate)` so the sibling suite that pins the ORDER of a mutating call's two verdicts
/// drives the same request shapes rather than keeping a second copy of them.
pub(crate) struct Emulator {
    pub(crate) router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one create through `route`, carrying `tags` as its `Tags` list.
    async fn create(&self, route: Route, token: &str, tags: &[(&str, &str)]) -> Reply {
        let mut body = json!({
            "ClientRequestToken": token,
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{token}"),
        });
        if !tags.is_empty() {
            body["Tags"] = wire_tags(tags);
        }
        let path = match route {
            Route::CreateMeetingWithAttendees => {
                body["Attendees"] = json!([{ "ExternalUserId": format!("user-{token}") }]);
                "/meetings?operation=create-attendees"
            }
            _ => "/meetings",
        };
        call(&self.router, "POST", path, Some(&body)).await
    }

    /// Create a meeting carrying `tags` and answer its `MeetingArn`.
    pub(crate) async fn meeting_arn(&self, token: &str, tags: &[(&str, &str)]) -> String {
        let reply = self.create(Route::CreateMeeting, token, tags).await;
        assert_eq!(
            reply.status, 200,
            "CreateMeeting {token:?}: expected 200, got {} with {:?}",
            reply.status, reply.body
        );
        reply
            .body
            .get("Meeting")
            .and_then(|meeting| meeting.get("MeetingArn"))
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("CreateMeeting {token:?} returned no MeetingArn"))
            .to_string()
    }

    pub(crate) async fn tag(&self, arn: &str, pairs: &[(&str, &str)]) -> Reply {
        call(
            &self.router,
            "POST",
            "/tags?operation=tag-resource",
            Some(&json!({ "ResourceARN": arn, "Tags": wire_tags(pairs) })),
        )
        .await
    }

    pub(crate) async fn untag(&self, arn: &str, keys: &[&str]) -> Reply {
        call(
            &self.router,
            "POST",
            "/tags?operation=untag-resource",
            Some(&json!({ "ResourceARN": arn, "TagKeys": keys })),
        )
        .await
    }

    /// The tags `ListTagsForResource` reports for `arn`, which is what a later caller sees.
    async fn listed_tags(&self, arn: &str) -> BTreeMap<String, String> {
        let reply = call(
            &self.router,
            "GET",
            &format!("/tags?arn={}", encode(arn)),
            None,
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "ListTagsForResource({arn}): expected 200, got {} with {:?}",
            reply.status, reply.body
        );
        reply
            .body
            .get("Tags")
            .and_then(Value::as_array)
            .map(|entries| {
                entries
                    .iter()
                    .filter_map(|tag| {
                        Some((
                            tag.get("Key")?.as_str()?.to_string(),
                            tag.get("Value")?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// How many meetings the store holds.
    fn held(&self) -> usize {
        let service = state::service_state(&*self.engine).expect("this service's store");
        let held = service.lock().meetings.len();
        held
    }
}

fn wire_tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

fn expected_map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// What a refused call answered, reduced to what a client branches on.
pub(crate) fn refusal_of(reply: &Reply) -> (u16, Option<&str>, Option<&str>) {
    (
        reply.status,
        reply.body.get("Code").and_then(Value::as_str),
        reply.body.get("Message").and_then(Value::as_str),
    )
}

/// RULE: a key in the reserved namespace is refused, with one status, one `Code` and one
/// sentence, by every route of this service that writes or removes a caller's tag pairs — and
/// the refused call leaves the resource exactly as it was, the ordinary key sent beside the
/// reserved one included.
#[tokio::test]
async fn a_reserved_tag_key_is_refused_by_every_route_that_mutates_a_meetings_tags() {
    for &(form, key) in RESERVED_KEYS {
        for route in ROUTES {
            let case = format!("{form} through {}", route.name());
            let emulator = Emulator::new();

            // The routes that address an existing resource need one, carrying an ordinary
            // create-time pair a refusal must leave untouched.
            let arn = if route.mints_the_resource() {
                None
            } else {
                Some(emulator.meeting_arn("tok-existing", &[CREATE_TIME_PAIR]).await)
            };
            let held_before = emulator.held();

            // The reserved key travels BESIDE an ordinary pair the call would otherwise have
            // applied: a tagging call is all-or-nothing, so neither may land.
            let reply = match route {
                Route::CreateMeeting | Route::CreateMeetingWithAttendees => {
                    emulator
                        .create(route, "tok-reserved", &[(key, "platform"), COMPANION_PAIR])
                        .await
                }
                Route::TagResource => {
                    emulator
                        .tag(
                            arn.as_deref().expect("a meeting to tag"),
                            &[(key, "platform"), COMPANION_PAIR],
                        )
                        .await
                }
                Route::UntagResource => {
                    emulator
                        .untag(
                            arn.as_deref().expect("a meeting to untag"),
                            &[key, CREATE_TIME_PAIR.0],
                        )
                        .await
                }
            };

            assert_eq!(
                refusal_of(&reply),
                (
                    400,
                    Some(state::BAD_REQUEST_CODE),
                    Some(SYSTEM_TAG_MUTATION_REFUSED)
                ),
                "case {case:?}: expected 400 {:?} {SYSTEM_TAG_MUTATION_REFUSED:?}, got {:?} with \
                 {:?}",
                state::BAD_REQUEST_CODE,
                reply.status,
                reply.body
            );

            // Nothing the refused call carried reached either store: a refused create mints no
            // meeting at all, and a refused tagging call leaves the meeting's tags as the
            // create left them.
            assert_eq!(
                emulator.held(),
                held_before,
                "case {case:?}: a refused call must mint no meeting, but the store went from \
                 {held_before} to {} meetings",
                emulator.held()
            );
            if let Some(arn) = arn.as_deref() {
                let listed = emulator.listed_tags(arn).await;
                assert_eq!(
                    listed,
                    expected_map(&[CREATE_TIME_PAIR]),
                    "case {case:?}: a refused call must leave the tags as they were, expected \
                     {:?}, got {listed:?}",
                    expected_map(&[CREATE_TIME_PAIR])
                );
            }
        }
    }
}

/// RULE: the namespace is reserved where a key BEGINS and is its letters followed by its
/// separator, so a key that merely resembles it is a caller's own — written at create time or
/// through the tagging write, reported by the listing, and removed by the tagging removal.
#[tokio::test]
async fn a_key_that_only_resembles_the_reserved_namespace_is_the_callers_own() {
    for &(form, key) in NEAR_MISS_KEYS {
        for route in ROUTES {
            let case = format!("{form} through {}", route.name());
            let emulator = Emulator::new();

            match route {
                Route::CreateMeeting | Route::CreateMeetingWithAttendees => {
                    let reply = emulator.create(route, "tok-near", &[(key, "dev")]).await;
                    assert_eq!(
                        reply.status,
                        route.served_status(),
                        "case {case:?}: expected {}, got {} with {:?}",
                        route.served_status(),
                        reply.status,
                        reply.body
                    );
                    let arn = reply
                        .body
                        .get("Meeting")
                        .and_then(|meeting| meeting.get("MeetingArn"))
                        .and_then(Value::as_str)
                        .unwrap_or_else(|| panic!("case {case:?}: the create returned no ARN"));
                    let listed = emulator.listed_tags(arn).await;
                    assert_eq!(
                        listed,
                        expected_map(&[(key, "dev")]),
                        "case {case:?}: expected the create-time pair to be reported, expected \
                         {:?}, got {listed:?}",
                        expected_map(&[(key, "dev")])
                    );
                }
                Route::TagResource => {
                    let arn = emulator.meeting_arn("tok-near", &[CREATE_TIME_PAIR]).await;
                    let reply = emulator.tag(&arn, &[(key, "dev")]).await;
                    assert_eq!(
                        reply.status,
                        route.served_status(),
                        "case {case:?}: expected {}, got {} with {:?}",
                        route.served_status(),
                        reply.status,
                        reply.body
                    );
                    let listed = emulator.listed_tags(&arn).await;
                    assert_eq!(
                        listed,
                        expected_map(&[CREATE_TIME_PAIR, (key, "dev")]),
                        "case {case:?}: expected the written pair beside the create-time one, \
                         expected {:?}, got {listed:?}",
                        expected_map(&[CREATE_TIME_PAIR, (key, "dev")])
                    );
                }
                Route::UntagResource => {
                    let arn = emulator
                        .meeting_arn("tok-near", &[CREATE_TIME_PAIR, (key, "dev")])
                        .await;
                    let reply = emulator.untag(&arn, &[key]).await;
                    assert_eq!(
                        reply.status,
                        route.served_status(),
                        "case {case:?}: expected {}, got {} with {:?}",
                        route.served_status(),
                        reply.status,
                        reply.body
                    );
                    let listed = emulator.listed_tags(&arn).await;
                    assert_eq!(
                        listed,
                        expected_map(&[CREATE_TIME_PAIR]),
                        "case {case:?}: expected only the key named to be removed, expected {:?}, \
                         got {listed:?}",
                        expected_map(&[CREATE_TIME_PAIR])
                    );
                }
            }
        }
    }
}

/// RULE: one key under one ARN earns ONE answer, whichever route carried it — the create-time
/// `Tags` of a meeting are held to the very rule the tagging write applies to the same key
/// against the ARN that create would have minted.
#[tokio::test]
async fn the_create_time_tag_rule_is_the_one_the_tagging_write_applies() {
    let emulator = Emulator::new();
    // A meeting whose ARN the tagging write can name, created with no tags of its own.
    let arn = emulator.meeting_arn("tok-one-answer", &[]).await;

    for (row, &(form, key)) in RESERVED_KEYS.iter().enumerate() {
        let through_create = emulator
            .create(
                Route::CreateMeeting,
                &format!("tok-create-{row}"),
                &[(key, "platform")],
            )
            .await;
        let through_tagging = emulator.tag(&arn, &[(key, "platform")]).await;
        assert_eq!(
            refusal_of(&through_create),
            refusal_of(&through_tagging),
            "case {form:?} ({key:?}): the create and the tagging write must answer one refusal, \
             got {:?} from the create and {:?} from the tagging write",
            through_create.body,
            through_tagging.body
        );
        // And the key reached neither: the meeting carries no tags at all.
        let listed = emulator.listed_tags(&arn).await;
        assert!(
            listed.is_empty(),
            "case {form:?} ({key:?}): expected the meeting to carry no tags, got {listed:?}"
        );
    }
}
