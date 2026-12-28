// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about the resource type it owns, as a sibling family member
//! serving a tagging call reads it.
//!
//! The RULE pinned here: the member that owns a resource type publishes that type in the
//! family's shared ARN-keyed directory AS IT IS MOUNTED, together with the refusal it itself
//! serves for an ARN of that type naming none of the resources it holds, and publishes from
//! each create that mints one that resource's ARN as a LIVE resource of the type. The family's
//! three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) are bound by five of its members and served by
//! whichever member a request reached, and that member cannot read this service's store: the
//! publication is the only record that tells it an ARN of this type names nothing — so without
//! it, an ARN this service refuses is taken at its word by a sibling and a meeting nothing ever
//! created is reported as a live, untagged resource. One ARN therefore has to earn ONE verdict
//! whichever member serves the call.
//!
//! The assertions are made on both sides of that one verdict for the same ARN: the directory
//! record a SIBLING reads, and the answer this service's own three tagging routes give over
//! HTTP.
//!
//! The table spans what the rule generalises over: how an ARN of the meeting type fails to
//! name a live meeting (an id nothing ever minted, a live meeting's id under another Region,
//! under another account, under another partition, after the other id separator, with no id at
//! all, and a meeting that existed and was deleted), which create minted the meeting the live
//! ARN belongs to (`CreateMeeting` and `CreateMeetingWithAttendees`), and whether this service
//! has ever held a meeting at all — a service freshly mounted, which has minted nothing, owns
//! the resource type exactly as one that has.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::state::{
    BAD_REQUEST_CODE, INVALID_MEETING_ID_MESSAGE,
};
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::EmulatedService;
use service_common::chime_tags::{ChimeTagDirectory, WithdrawnClass};
use smithy_server_runtime::MultiServiceRouter;

use crate::capability_refusal_message::call;
use crate::resource_tagging::encode;

/// This service mounted on one engine, with that engine kept so a test can read the family's
/// shared directory exactly as the sibling member serving a tagging call reads it.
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

    /// Create a meeting through one of the two operations that mint one and answer its
    /// `(MeetingId, MeetingArn)`.
    async fn meeting(&self, case: &str, with_attendees: bool) -> (String, String) {
        let mut request = json!({
            "ClientRequestToken": format!("tok-{case}"),
            "MediaRegion": "us-east-1",
            "ExternalMeetingId": format!("ext-{case}"),
            "Tags": [{ "Key": "env", "Value": "dev" }],
        });
        let path = if with_attendees {
            request["Attendees"] = json!([{ "ExternalUserId": "user-1" }]);
            "/meetings?operation=create-attendees"
        } else {
            "/meetings"
        };
        let reply = call(&self.router, "POST", path, Some(&request)).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected the create to answer 200, got {} with {:?}",
            reply.status, reply.body
        );
        let meeting = reply.body["Meeting"].clone();
        let id = meeting["MeetingId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingId in {meeting:?}"))
            .to_string();
        let arn = meeting["MeetingArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no MeetingArn in {meeting:?}"))
            .to_string();
        (id, arn)
    }

    /// What a SIBLING member serving a tagging call for `resource_arn` reads out of the
    /// family's shared directory: the owner's refusal, or `None` when no owner says the ARN
    /// names nothing.
    fn published_refusal(&self, resource_arn: &str) -> Option<(WithdrawnClass, String, String)> {
        self.engine
            .state::<ChimeTagDirectory>()
            .lock()
            .withdrawn_refusal(resource_arn)
            .map(|withdrawal| {
                (
                    withdrawal.class,
                    withdrawal.code.clone(),
                    withdrawal.message.clone(),
                )
            })
    }

    /// What each of this service's own three tagging routes answers for `resource_arn`, as
    /// `(route, status, body)`.
    async fn tagging_routes(&self, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
        let routes: Vec<(&'static str, &'static str, String, Option<Value>)> = vec![
            (
                "ListTagsForResource",
                "GET",
                format!("/tags?arn={}", encode(resource_arn)),
                None,
            ),
            (
                "TagResource",
                "POST",
                "/tags?operation=tag-resource".to_string(),
                Some(json!({
                    "ResourceARN": resource_arn,
                    "Tags": [{ "Key": "env", "Value": "dev" }],
                })),
            ),
            (
                "UntagResource",
                "POST",
                "/tags?operation=untag-resource".to_string(),
                Some(json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
            ),
        ];
        let mut answers = Vec::with_capacity(routes.len());
        for (route, method, path, body) in routes {
            let reply = call(&self.router, method, &path, body.as_ref()).await;
            answers.push((route, reply.status, reply.body));
        }
        answers
    }
}

/// Assert that `resource_arn` earns the owner's refusal on BOTH sides of the one verdict: the
/// record a sibling reads from the shared directory, and this service's own tagging routes.
async fn assert_refused_everywhere(emulator: &Emulator, case: &str, resource_arn: &str) {
    assert_eq!(
        emulator.published_refusal(resource_arn),
        Some((
            WithdrawnClass::InvalidRequest,
            BAD_REQUEST_CODE.to_string(),
            INVALID_MEETING_ID_MESSAGE.to_string(),
        )),
        "case {case:?} ({resource_arn}): a sibling serving the tagging call reads no refusal \
         for an ARN of this service's resource type that names no meeting it holds, so it \
         would report a meeting nothing holds as a live, untagged resource; got {:?}",
        emulator.published_refusal(resource_arn)
    );
    for (route, status, body) in emulator.tagging_routes(resource_arn).await {
        assert_eq!(
            (status, body["Code"].as_str(), body["Message"].as_str()),
            (
                400,
                Some(BAD_REQUEST_CODE),
                Some(INVALID_MEETING_ID_MESSAGE)
            ),
            "case {case:?} ({route} on {resource_arn}): expected this service's own refusal to \
             be the one it published, got {status} {body:?}"
        );
    }
}

/// One row: which create minted the live meeting whose ARN the absent ones are derived from.
struct Case {
    case: &'static str,
    with_attendees: bool,
}

#[tokio::test]
async fn an_arn_naming_no_live_meeting_earns_this_services_refusal_from_the_shared_directory() {
    let rows = [
        Case {
            case: "create-meeting",
            with_attendees: false,
        },
        Case {
            case: "create-meeting-with-attendees",
            with_attendees: true,
        },
    ];

    for Case {
        case,
        with_attendees,
    } in rows
    {
        let emulator = Emulator::new();
        let (meeting_id, arn) = emulator.meeting(case, with_attendees).await;

        // The live meeting's OWN ARN is published as live, so neither a sibling nor this
        // service refuses it: every refusal below is about the ARN and not about the type
        // being published at all.
        assert_eq!(
            emulator.published_refusal(&arn),
            None,
            "case {case:?} ({arn}): expected the live meeting's own ARN to carry no refusal, \
             got {:?}",
            emulator.published_refusal(&arn)
        );
        for (route, status, body) in emulator.tagging_routes(&arn).await {
            assert!(
                status < 300,
                "case {case:?} ({route} on the live meeting's ARN): expected it served, got \
                 {status} {body:?}"
            );
        }

        // Values of this service's resource type that name no live meeting: the live id under
        // another Region or account, the same id after the other id separator the workspace's
        // ARN parse accepts, and an id in the modelled `GuidString` form nothing ever minted.
        for (label, absent) in [
            (
                "the live id under another Region",
                format!("arn:aws:chime:ap-northeast-1:000000000000:meeting/{meeting_id}"),
            ),
            (
                "the live id under another account",
                format!("arn:aws:chime:us-east-1:111122223333:meeting/{meeting_id}"),
            ),
            (
                "the live id after the colon separator",
                format!("arn:aws:chime:us-east-1:000000000000:meeting:{meeting_id}"),
            ),
            (
                "an id nothing ever minted",
                "arn:aws:chime:us-east-1:000000000000:meeting/\
                 00000000-0000-4000-8000-000000000000"
                    .to_string(),
            ),
        ] {
            assert_refused_everywhere(&emulator, label, &absent).await;
        }

        // And the meeting that DID exist earns the same one verdict once it is deleted, so the
        // publication's two halves — minted and released — agree with each other.
        let deleted = call(
            &emulator.router,
            "DELETE",
            &format!("/meetings/{meeting_id}"),
            None,
        )
        .await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: expected DeleteMeeting to answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );
        assert_refused_everywhere(&emulator, "a meeting that was deleted", &arn).await;
    }
}

/// An id in the modelled `GuidString` form (`smithy_query(query="shape",shape="GuidString")` —
/// `@pattern("^[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}$")`) that this service never
/// minted: the form a client's own absent `MeetingId` arrives in.
const UNMINTED_GUID: &str = "7b1f2e4a-3c5d-4e6f-8a90-1b2c3d4e5f60";

#[tokio::test]
async fn an_arn_of_the_meeting_type_earns_this_services_refusal_before_any_meeting_exists() {
    // A service freshly mounted, with NO meeting ever created: which resource type this service
    // mints is a fact about the service, so an ARN of that type naming no meeting has to earn
    // this service's refusal from the first call onwards rather than from the first create
    // onwards.
    let emulator = Emulator::new();

    // The forms an ARN of this service's resource type takes while naming no meeting it holds.
    // Every field an ARN carries beside the type is varied, because an id that is not this
    // emulator's, a Region, an account or a partition that is not its own and either spelling of
    // the resource field all name no meeting of this store.
    for (case, absent) in [
        (
            "an id nothing ever minted",
            format!("arn:aws:chime:us-east-1:000000000000:meeting/{UNMINTED_GUID}"),
        ),
        (
            "that id under another Region",
            format!("arn:aws:chime:eu-central-1:000000000000:meeting/{UNMINTED_GUID}"),
        ),
        (
            "that id under another account",
            format!("arn:aws:chime:us-east-1:111122223333:meeting/{UNMINTED_GUID}"),
        ),
        (
            "that id under another partition",
            format!("arn:aws-cn:chime:cn-north-1:000000000000:meeting/{UNMINTED_GUID}"),
        ),
        (
            "that id after the colon separator",
            format!("arn:aws:chime:us-east-1:000000000000:meeting:{UNMINTED_GUID}"),
        ),
        (
            "an id in no modelled form",
            "arn:aws:chime:us-east-1:000000000000:meeting/not-a-guid".to_string(),
        ),
        (
            "the resource type with no id at all",
            "arn:aws:chime:us-east-1:000000000000:meeting".to_string(),
        ),
    ] {
        assert_refused_everywhere(&emulator, case, &absent).await;
    }

    // And a meeting created AFTERWARDS is served, so the publication made at mount refuses an
    // absent ARN of the type rather than the type itself.
    let (_, arn) = emulator.meeting("after-the-probes", false).await;
    assert_eq!(
        emulator.published_refusal(&arn),
        None,
        "({arn}): expected a meeting created after the absent ARNs were probed to carry no \
         refusal, got {:?}",
        emulator.published_refusal(&arn)
    );
    for (route, status, body) in emulator.tagging_routes(&arn).await {
        assert!(
            status < 300,
            "({route} on the live meeting's ARN): expected it served, got {status} {body:?}"
        );
    }
}
