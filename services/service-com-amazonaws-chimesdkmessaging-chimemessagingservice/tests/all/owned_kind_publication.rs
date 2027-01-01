// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about the resource KINDS it mints, for the member that serves a
//! tagging call it cannot read this store for.
//!
//! The Amazon Chime SDK family binds the same three generic tagging routes (`GET /tags?arn=…`,
//! `POST /tags?operation=tag-resource`, `POST /tags?operation=untag-resource`) in five of its six
//! models, and a tagging request names no service: for the two writes the resource ARN travels in
//! the request BODY. So whichever member a client's request reached serves the call for every
//! member's resource, and that member cannot read the owning member's store.
//!
//! RULE pinned here: the member that MINTS a resource kind states that kind in the family's shared
//! ARN-keyed directory as it is mounted, and publishes every ARN of it this store HOLDS as a live
//! one, so an ARN of such a kind that names no resource the owner holds earns the owner's own
//! refusal — class, `Code` and sentence — from whichever member serves the call, rather than being
//! taken at its word and reported as a live, untagged resource. A kind belongs to ONE member, so
//! this service publishes only the kinds it mints and says nothing about a sibling's.
//!
//! The record is read here through the directory every family member shares, which is exactly what
//! a serving sibling reads, and every published refusal is compared field by field with what this
//! service's own three tagging routes answer for the same ARN — so a row cannot pass on a record
//! carrying a refusal this service does not serve.
//!
//! The rows span what the rule generalises over: which kind of this service the ARN names (a
//! channel, a channel FLOW), why the owner holds nothing under it (nothing of the kind was ever
//! created, another resource of the kind exists but not this one, the id is one this service never
//! minted, the Region or the account is another one, the path carries no id at all), whether the
//! resource was created under a caller-chosen id or one this service minted, and whether the kind
//! belongs to this service at all.
//!
//! The publication is also the DURABLE half of that answer: the per-ARN record a delete writes is
//! bounded, so the last case here drives that record past its ceiling and pins that the kind's
//! publication goes on refusing a deleted ARN while an ARN this service still holds stays served.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_tags::{Withdrawal, WithdrawnClass, MAX_WITHDRAWN_RESOURCES};
use smithy_server_runtime::MultiServiceRouter;

// The restJson1 label/query encoder this binary's other suites already state: one copy for the
// whole test target, so two suites cannot encode an ARN differently.
use super::channel_messaging::encode;

/// The `AppInstanceArn` every resource below is created under.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// The `x-amz-chime-bearer` identity every request is made as.
const BEARER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice";
/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern, for the channel flows
/// the rows create.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact";

/// The emulator under test, plus the ENGINE it was mounted on.
///
/// The engine is kept because the record this suite is about is in no response of this service: it
/// lives in the family's shared directory, which is where the member serving a tagging call reads
/// it from. Reaching it through this service's own accessor is reaching the one directory every
/// member shares.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        // ONE shared engine, exactly as `router/src/lib.rs` builds it.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        // The app instance these cases address exists, because an operation addressed in an app
        // instance's scope is answered only against the app instance the family holds.
        crate::channel_messaging::publish_app_instance(&engine, APP_INSTANCE);
        // The identity [`BEARER`] names EXISTS: a create records its caller as the channel's
        // creator and as its first participant, so the bearer is registered the way Chime SDK
        // Identity registers an identity it creates
        // ([`crate::channel_membership::publish_identities`]).
        crate::channel_membership::publish_identities(&engine, &[BEARER]);
        let mut router = MultiServiceRouter::new();
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let bytes = match body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize the request")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://messaging-chime.us-east-1.amazonaws.com{uri}"))
            .header("host", "messaging-chime.us-east-1.amazonaws.com")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("content-type", "application/json")
            .header("x-amz-chime-bearer", BEARER)
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// `CreateChannel`, with `ChannelId` when the row names one, answering the minted ARN.
    async fn create_channel(
        &self,
        case: &str,
        name: &str,
        token: &str,
        channel_id: Option<&str>,
    ) -> String {
        let mut request = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": name,
            "ClientRequestToken": token,
        });
        if let Some(channel_id) = channel_id {
            request["ChannelId"] = json!(channel_id);
        }
        let (status, body) = self.call("POST", "/channels", Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateChannel to answer 201, got {status} {body:?}"
        );
        arn_member(case, &body, "ChannelArn")
    }

    /// `CreateChannelFlow` with one processor, answering the minted ARN.
    async fn create_channel_flow(&self, case: &str, name: &str, token: &str) -> String {
        let request = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": name,
            "ClientRequestToken": token,
            "Processors": [{
                "Name": "p1",
                "Configuration": { "Lambda": {
                    "ResourceArn": PROCESSOR_LAMBDA,
                    "InvocationType": "ASYNC",
                } },
                "ExecutionOrder": 1,
                "FallbackAction": "CONTINUE",
            }],
        });
        let (status, body) = self.call("POST", "/channel-flows", Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateChannelFlow to answer 201, got {status} {body:?}"
        );
        arn_member(case, &body, "ChannelFlowArn")
    }

    /// The three tagging routes of this service, each answered for `resource_arn`.
    async fn tagging_answers(&self, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
        let listed = self
            .call("GET", &format!("/tags?arn={}", encode(resource_arn)), None)
            .await;
        let tagged = self
            .call(
                "POST",
                "/tags?operation=tag-resource",
                Some(&json!({
                    "ResourceARN": resource_arn,
                    "Tags": [{ "Key": "env", "Value": "dev" }],
                })),
            )
            .await;
        let untagged = self
            .call(
                "POST",
                "/tags?operation=untag-resource",
                Some(&json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
            )
            .await;
        vec![
            ("ListTagsForResource", listed.0, listed.1),
            ("TagResource", tagged.0, tagged.1),
            ("UntagResource", untagged.0, untagged.1),
        ]
    }

    /// What the family's shared directory answers for `resource_arn` — the record the member
    /// serving a tagging call renders — or `None` when no member says the ARN names nothing.
    fn published_refusal(&self, resource_arn: &str) -> Option<Withdrawal> {
        directory(&self.engine).lock().withdrawn_refusal(resource_arn)
    }
}

/// The family's shared tag directory on this engine, through the accessor every member of the
/// family reaches it by.
fn directory(
    engine: &engine::InMemoryEngine,
) -> engine::ServiceState<service_common::chime_tags::ChimeTagDirectory> {
    service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::chime_tags(engine)
        .expect("the shared Chime tag directory is reachable on this engine")
}

fn arn_member(case: &str, body: &Value, name: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {body:?}"))
        .to_string()
}

fn string_member(body: &Value, name: &str) -> Option<String> {
    body.get(name).and_then(Value::as_str).map(str::to_string)
}

/// Assert that the directory answers `resource_arn` with the very refusal this service's own three
/// tagging routes serve for it — the whole record, class included.
async fn published_matches_what_this_service_serves(emulator: &Emulator, case: &str, arn: &str) {
    let answers = emulator.tagging_answers(arn).await;
    for (operation, status, body) in &answers {
        assert_eq!(
            (*status, string_member(body, "Code").as_deref()),
            (400, Some("NotFound")),
            "case {case:?} ({operation}): expected this service's own refusal for an ARN it holds \
             no resource under, got {status} {body:?}"
        );
        assert_eq!(
            string_member(body, "Message"),
            Some(format!("resource {arn} does not exist")),
            "case {case:?} ({operation}): expected the refusal to name the ARN it is about, got \
             {body:?}"
        );
    }
    let served = &answers[0].2;
    assert_eq!(
        emulator.published_refusal(arn),
        Some(Withdrawal {
            class: WithdrawnClass::InvalidRequest,
            code: string_member(served, "Code").unwrap_or_default(),
            message: string_member(served, "Message").unwrap_or_default(),
        }),
        "case {case:?}: expected the shared directory to answer {arn} with this service's own \
         refusal, carrying the class of the 400 shape it serves"
    );
}

/// One row: an ARN of a kind this service MINTS that it holds no resource under.
struct Absent {
    case: &'static str,
    /// The ARN the row is about, as the member serving a tagging call would name it.
    arn: String,
}

/// RULE: before this service has created anything, every ARN of a kind it mints is already
/// answered with its own refusal — the kind is stated as the service is mounted, so a client that
/// created nothing is not told a never-created channel is a live, untagged resource.
#[tokio::test]
async fn an_arn_of_an_owned_kind_is_refused_before_any_resource_of_it_exists() {
    let rows = [
        Absent {
            case: "a channel nothing was ever created under",
            arn: format!("{APP_INSTANCE}/channel/never-made"),
        },
        Absent {
            case: "a channel flow nothing was ever created under",
            arn: format!("{APP_INSTANCE}/channel-flow/never-made"),
        },
        Absent {
            case: "a channel of an app instance this service holds nothing for",
            arn: "arn:aws:chime:us-east-1:111122223333:app-instance/other/channel/c1".to_string(),
        },
        Absent {
            case: "a channel in another Region",
            arn: "arn:aws:chime:eu-west-1:111122223333:app-instance/ai1/channel/c1".to_string(),
        },
        Absent {
            case: "a channel flow in another account",
            arn: "arn:aws:chime:us-east-1:000000000000:app-instance/ai1/channel-flow/f1"
                .to_string(),
        },
        Absent {
            case: "a channel path carrying no id at all",
            arn: format!("{APP_INSTANCE}/channel"),
        },
    ];

    for Absent { case, arn } in rows {
        let emulator = Emulator::new();
        published_matches_what_this_service_serves(&emulator, case, &arn).await;
    }
}

/// RULE (the live half): the ARNs this service HOLDS are published as live, so a tagging call
/// naming one is SERVED — by this service and by whichever member reads the same directory —
/// while every other ARN of the same kind stays refused; and the delete takes the publication back.
#[tokio::test]
async fn a_held_resource_is_published_live_and_refused_again_once_it_is_gone() {
    /// Which resource the row creates, and under which id.
    enum Row {
        /// A channel under the `ChannelId` the caller chose, `None` for one this service mints.
        Channel(Option<&'static str>),
        /// A channel flow, whose id this service always mints.
        ChannelFlow,
    }

    let rows = [
        (
            "a channel under a caller-chosen id",
            "p1",
            Row::Channel(Some("chosen-p1")),
        ),
        (
            "a channel under an id this service minted",
            "p2",
            Row::Channel(None),
        ),
        ("a channel flow", "p3", Row::ChannelFlow),
    ];

    for (case, id, row) in rows {
        let emulator = Emulator::new();
        let (arn, delete_path, sibling_of_the_same_kind) = match row {
            Row::Channel(channel_id) => {
                let arn = emulator
                    .create_channel(case, &format!("c-{id}"), &format!("tok-{id}"), channel_id)
                    .await;
                (
                    arn.clone(),
                    format!("/channels/{}", encode(&arn)),
                    format!("{APP_INSTANCE}/channel/no-such-{id}"),
                )
            }
            Row::ChannelFlow => {
                let arn = emulator
                    .create_channel_flow(case, &format!("f-{id}"), &format!("tok-{id}"))
                    .await;
                (
                    arn.clone(),
                    format!("/channel-flows/{}", encode(&arn)),
                    format!("{APP_INSTANCE}/channel-flow/no-such-{id}"),
                )
            }
        };

        // The ARN this service holds a resource under is answered by nothing in the directory, so
        // every member serving a tagging call serves it.
        assert_eq!(
            emulator.published_refusal(&arn),
            None,
            "case {case:?}: expected the create to publish {arn} as a live resource of its kind"
        );
        for (operation, status, body) in emulator.tagging_answers(&arn).await {
            let expected = if operation == "ListTagsForResource" {
                200
            } else {
                204
            };
            assert_eq!(
                status, expected,
                "case {case:?} ({operation} on the live resource): expected it served with \
                 {expected}, got {status} {body:?}"
            );
        }

        // A resource of the kind existing is what used to make the kind speak at all: another ARN
        // of that same kind is refused while this one is live.
        published_matches_what_this_service_serves(&emulator, case, &sibling_of_the_same_kind)
            .await;

        let (status, body) = emulator.call("DELETE", &delete_path, None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete of {arn} to answer 204, got {status} {body:?}"
        );
        published_matches_what_this_service_serves(&emulator, case, &arn).await;
    }
}

/// RULE (the boundary): a KIND belongs to ONE member, so this service publishes only the kinds it
/// mints — an ARN of a sibling's kind is left to that sibling to speak for, and the publication of
/// this service's kinds answers nothing about it.
#[tokio::test]
async fn an_arn_of_a_kind_this_service_does_not_mint_is_left_to_its_owner() {
    let emulator = Emulator::new();
    // Each is a kind another member of the family mints: the app instance itself and its two
    // identity children belong to Chime SDK Identity, and the pipeline types and the meeting to
    // the media-pipelines and meetings members.
    let siblings = [
        ("an app instance", APP_INSTANCE.to_string()),
        ("an app instance user", format!("{APP_INSTANCE}/user/alice")),
        ("an app instance bot", format!("{APP_INSTANCE}/bot/helper")),
        (
            "a media pipeline",
            "arn:aws:chime:us-east-1:111122223333:media-pipeline/mp1".to_string(),
        ),
        (
            "a meeting",
            "arn:aws:chime:us-east-1:111122223333:meeting/m1".to_string(),
        ),
    ];

    // One channel exists, so this service's own kind is published with a live resource in it —
    // which must still say nothing about any of the ARNs above.
    emulator
        .create_channel("the boundary", "c-boundary", "tok-boundary", Some("b1"))
        .await;

    for (case, arn) in siblings {
        assert_eq!(
            emulator.published_refusal(&arn),
            None,
            "case {case:?}: expected this service to publish nothing about {arn}, a kind it does \
             not mint"
        );
    }
}

/// RULE (the durable half): the per-ARN record a delete writes is BOUNDED, so once it has been
/// forgotten the publication of the ARN's KIND is what goes on answering that the ARN names no
/// resource — a deleted channel or channel flow never reads as a live, untagged one again, and an
/// ARN this service still holds stays served through the same pressure.
#[tokio::test]
async fn a_deleted_arn_stays_refused_once_its_per_arn_record_is_forgotten() {
    let emulator = Emulator::new();
    // The rows span the two kinds this service mints and both ways one of them gets its id: a
    // channel under a caller-chosen `ChannelId`, a channel under an id this service minted, and a
    // channel flow, whose id this service always mints.
    const CHOSEN: &str = "a channel under a caller-chosen id";
    const MINTED: &str = "a channel under an id this service minted";
    const FLOW: &str = "a channel flow";
    const HELD: &str = "a channel that is never deleted";

    let channel = emulator
        .create_channel(CHOSEN, "c-e1", "tok-e1", Some("chosen-e1"))
        .await;
    let minted = emulator.create_channel(MINTED, "c-e2", "tok-e2", None).await;
    let flow = emulator.create_channel_flow(FLOW, "f-e3", "tok-e3").await;
    // The control: a channel this service goes on HOLDING, which the same pressure must leave
    // served.
    let live = emulator
        .create_channel(HELD, "c-e4", "tok-e4", Some("live-e4"))
        .await;

    let gone = [
        (CHOSEN, &channel, format!("/channels/{}", encode(&channel))),
        (MINTED, &minted, format!("/channels/{}", encode(&minted))),
        (FLOW, &flow, format!("/channel-flows/{}", encode(&flow))),
    ];
    for (case, arn, path) in &gone {
        let (status, body) = emulator.call("DELETE", path, None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete of {arn} to answer 204, got {status} {body:?}"
        );
    }

    // Push the family's bounded per-ARN record past its ceiling, with ARNs of a kind this service
    // does not mint so nothing it published is touched: every record the three deletes above wrote
    // is then forgotten, which is the state the publication of the kind has to answer from.
    {
        let shared = directory(&emulator.engine);
        let mut shared = shared.lock();
        for index in 0..=MAX_WITHDRAWN_RESOURCES {
            shared.withdraw(
                &format!("arn:aws:chime:us-east-1:111122223333:app-instance/evicted-{index}"),
                Withdrawal::new(WithdrawnClass::NotFound, "NotFound", "gone"),
            );
        }
    }

    for (case, arn, _) in &gone {
        assert!(
            directory(&emulator.engine)
                .lock()
                .withdrawn_at_or_under(arn)
                .is_empty(),
            "case {case:?}: expected the per-ARN record of {arn} to have been forgotten, so the \
             refusal below can only come from the publication of its kind"
        );
        published_matches_what_this_service_serves(&emulator, case, arn).await;
    }

    assert_eq!(
        emulator.published_refusal(&live),
        None,
        "case {HELD:?}: expected {live} to stay published as a live resource of its kind"
    );
    for (operation, status, body) in emulator.tagging_answers(&live).await {
        let expected = if operation == "ListTagsForResource" {
            200
        } else {
            204
        };
        assert_eq!(
            status, expected,
            "case {HELD:?} ({operation} on the channel this service still holds): expected it \
             served with {expected}, got {status} {body:?}"
        );
    }
}
