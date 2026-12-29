// SPDX-License-Identifier: CC0-1.0

//! The channel replace rollout over ONE input, driven the way a client rolls out
//! an encoder-settings or channel-class change: create, be refused for the input
//! the live channel holds, delete that channel, watch the input come free, and
//! send the refused request again.
//!
//! RULE: a channel write applies the input-exclusivity rule to the inputs the
//! channels this account CURRENTLY holds attach — a channel whose delete has
//! been accepted attaches none — and every reporting read brings the store up to
//! the calling instant, so each leg of the sequence is answered out of the state
//! the call before it left behind, whatever else the write has to resolve first.
//! `Input$AttachedChannels` is "A list of channel IDs that that input is attached
//! to (currently an input can only be attached to one channel)", and
//! `CreateChannel` (`smithy_query(query="operation", operation="CreateChannel")`:
//! POST /prod/channels, success code 201, modelled `ConflictException` httpError
//! 409) answers the double booking with that conflict and stores nothing for it.
//!
//! What this suite adds to the other two that pin the sequence
//! ([`crate::input_attachment_lifecycle`], which is the suite about the refusal's
//! status, code and wording, and [`crate::channel_delete_idempotence`], which is
//! the suite about what the delete leaves in the listing) is the ONE
//! configuration neither of them drives: every create of the sequence names a
//! role that IAM itself holds, so each leg resolves that role against this
//! account's IAM — an in-process call into another service, made before the
//! exclusivity rule is applied — and then goes on to be answered from the
//! attachment state the leg before it left. A client rolling a channel out names
//! the role the channel runs as on every attempt, refused and accepted alike, so
//! that is the shape the sequence has to converge in.
//!
//! The rows differ along what the rule generalises over: whether the creates
//! resolve a role against IAM at all, the `ChannelClass` the request names (with
//! one per-encoder `Settings` entry per pipeline of that class) and the class the
//! service defaults to when the request names none, how far the holder's accepted
//! delete has been carried when the rest of the sequence runs (the transient
//! `DELETING` step and the terminal `DELETED` state), and whether the refused
//! body and the repeat of it carry the same `@idempotencyToken` `RequestId` — the
//! way a client that retries one prepared body does.
//!
//! Every call is driven the way a client drives it, through the crate's shared
//! wire harness, on a router carrying this service and IAM on one engine
//! ([`crate::request_validation_refusals::medialive_with_iam`]). Nothing here
//! sleeps for a span or asserts on elapsed time: each wait is a poll on the
//! CONDITION with a deadline generous enough that a loaded host cannot fail it.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::{
    input_already_attached_message, CHANNEL_SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::described_once_in;
use crate::request_validation_refusals::{medialive_with_iam, role_trusting};
use crate::support::{attachable_input, channel_encoder_settings};
use crate::wire::{call, error_code, error_message};

/// The channel states this suite names (`smithy_query(query="shape",
/// shape="ChannelState")`).
const IDLE: &str = "IDLE";
const DELETING: &str = "DELETING";
const DELETED: &str = "DELETED";

/// One row of the rollout table.
#[derive(Debug, Clone, Copy)]
struct Rollout {
    /// The case label every assertion of the row carries.
    case: &'static str,
    /// The name IAM holds the role every create of this row runs as under, or
    /// `None` for the row whose requests name no role — the control that says
    /// the sequence is the same whether or not a role is resolved.
    role_name: Option<&'static str>,
    /// The `ChannelClass` the creates name, or `None` to leave the member out
    /// and take the class the service applies to a request that names none.
    channel_class: Option<&'static str>,
    /// How many destinations the creates declare, each carrying one per-encoder
    /// `Settings` entry per pipeline of the effective class.
    destinations: usize,
    /// The `@idempotencyToken` `RequestId` the refused create and the repeat of
    /// it both pin, or `None` to leave it to the harness, which fills a fresh
    /// one per call the way an SDK does.
    pinned_request_id: Option<&'static str>,
    /// Whether the holder is polled into the terminal `DELETED` before the rest
    /// of the sequence runs. With `false` the rest of it is driven inside the
    /// transient `DELETING` window, which is what asks whether the release is
    /// owed by the ACCEPTANCE of the delete rather than by the clock.
    settle_the_holder: bool,
}

impl Rollout {
    /// The class this row's channels actually have: the one its requests name,
    /// or the class the service applies to a request that names none.
    fn effective_class(&self) -> &'static str {
        self.channel_class.unwrap_or("STANDARD")
    }
}

/// How many encoding pipelines a channel class gives a channel
/// (`smithy_query(query="shape", shape="ChannelClass")`: "A standard channel has
/// two encoding pipelines and a single pipeline channel only has one").
fn pipelines_of(class: &str) -> usize {
    match class {
        "SINGLE_PIPELINE" => 1,
        "STANDARD" => 2,
        other => panic!("no such ChannelClass: {other:?}"),
    }
}

/// One per-encoder `Settings` entry per pipeline of `class`, which is what a
/// channel write requires of every destination that declares the member.
fn per_pipeline_settings(class: &str) -> Value {
    Value::Array(
        (0..pipelines_of(class))
            .map(|pipeline| json!({ "url": format!("s3://bucket/pipeline-{pipeline}") }))
            .collect(),
    )
}

/// The `CreateChannel` body one row sends under `name`, attaching `input_id` and
/// running as `role_arn` where the row names a role.
fn channel_body(
    row: &Rollout,
    name: &str,
    input_id: &str,
    role_arn: Option<&str>,
    request_id: Option<&str>,
) -> Value {
    let mut body = json!({
        "name": name,
        "encoderSettings": channel_encoder_settings(),
        "inputAttachments": [{ "inputAttachmentName": "feed", "inputId": input_id }],
    });
    if let Some(class) = row.channel_class {
        body["channelClass"] = json!(class);
    }
    if row.destinations > 0 {
        body["destinations"] = Value::Array(
            (0..row.destinations)
                .map(|slot| {
                    json!({
                        "id": format!("out-{slot}"),
                        "settings": per_pipeline_settings(row.effective_class()),
                    })
                })
                .collect(),
        );
    }
    if let Some(role_arn) = role_arn {
        body["roleArn"] = json!(role_arn);
    }
    if let Some(request_id) = request_id {
        body["requestId"] = json!(request_id);
    }
    body
}

/// `CreateChannel` with `body`, answering the status and the response.
async fn create_channel(router: &MultiServiceRouter, body: Value) -> (u16, Value) {
    call(router, "POST", "/prod/channels", Some(body)).await
}

/// `DescribeInput` on `id`, which must answer 200.
async fn describe_input(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, described) = call(router, "GET", &format!("/prod/inputs/{id}"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeInput({id}): expected 200, got {status}: {described}"
    );
    described
}

/// The names `ListChannels` reports for this account's channels.
async fn listed_channel_names(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "GET", "/prod/channels", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListChannels: expected 200, got {status}: {body}"
    );
    body["channels"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|channel| channel["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// RULE: every leg of the replace rollout over one input is answered out of the
/// state the call before it left behind — the refusal names the input the
/// request carried and stores nothing, the accepted delete releases the input,
/// and the body that was refused is then accepted unchanged — and it is answered
/// that way on a create that resolves its role against IAM first, just as on one
/// that names no role.
#[tokio::test]
async fn the_replace_rollout_over_one_input_converges_on_a_resolved_role() {
    let table: [Rollout; 4] = [
        Rollout {
            case: "single pipeline on a role IAM holds, once the delete settled",
            role_name: Some("medialive-rollout-single"),
            channel_class: Some("SINGLE_PIPELINE"),
            destinations: 1,
            pinned_request_id: None,
            settle_the_holder: true,
        },
        Rollout {
            case: "standard class on a role IAM holds, inside the DELETING window",
            role_name: Some("medialive-rollout-standard"),
            channel_class: Some("STANDARD"),
            destinations: 1,
            pinned_request_id: Some("rollout-token"),
            settle_the_holder: false,
        },
        Rollout {
            case: "the class the service defaults to, one pinned token, role resolved",
            role_name: Some("medialive-rollout-default"),
            channel_class: None,
            destinations: 0,
            pinned_request_id: Some("rollout-token"),
            settle_the_holder: true,
        },
        Rollout {
            case: "no role named at all, inside the DELETING window",
            role_name: None,
            channel_class: Some("SINGLE_PIPELINE"),
            destinations: 2,
            pinned_request_id: None,
            settle_the_holder: false,
        },
    ];

    for row in table {
        let case = row.case;
        let (router, iam) = medialive_with_iam();
        // The role the channels of this row run as, created through IAM's own
        // `CreateRole` with a trust policy that admits this service, so what the
        // create resolves is the document IAM persisted.
        let role_arn = match row.role_name {
            Some(name) => Some(role_trusting(&iam, name, CHANNEL_SERVICE_PRINCIPAL).await),
            None => None,
        };
        let input_id = attachable_input(&router, "rollout-feed").await;

        // Leg one: the holder takes the input and settles out of the state its
        // create started it in. Its own `RequestId` is left to the harness: a
        // create reusing the pinned token below would be a RETRY of it rather
        // than a second channel on its input.
        let (status, holder) = create_channel(
            &router,
            channel_body(&row, "holder", &input_id, role_arn.as_deref(), None),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateChannel \"holder\": expected 201, got {status}: {holder}"
        );
        let holder_id = holder["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        described_once_in(&router, case, &holder_id, IDLE).await;

        // Leg two: the second create on the held input is refused with the
        // modelled conflict naming that input, and creates nothing.
        let body = channel_body(
            &row,
            "replacement",
            &input_id,
            role_arn.as_deref(),
            row.pinned_request_id,
        );
        let (status, refusal) = create_channel(&router, body.clone()).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the create on the held input to be refused with 409, got \
             {status}: {refusal}"
        );
        assert_eq!(
            error_code(status, &refusal),
            "ConflictException",
            "case {case:?}: expected the modelled ConflictException, got {refusal}"
        );
        assert_eq!(
            error_message(&refusal),
            input_already_attached_message(&input_id),
            "case {case:?}: expected the message {:?}, got {:?}",
            input_already_attached_message(&input_id),
            error_message(&refusal)
        );
        let listed = listed_channel_names(&router, case).await;
        assert!(
            !listed.iter().any(|name| name == "replacement"),
            "case {case:?}: expected the refused name to be absent from ListChannels, got \
             {listed:?}"
        );
        let still_held = describe_input(&router, case, &input_id).await;
        assert_eq!(
            still_held["attachedChannels"],
            json!([holder_id]),
            "case {case:?}: expected the refused create to leave the input with its holder, got \
             {:?}",
            still_held["attachedChannels"]
        );

        // Leg three: the holder's delete is ACCEPTED, which is what releases the
        // input.
        let (status, deleting) =
            call(&router, "DELETE", &format!("/prod/channels/{holder_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteChannel: expected 200, got {status}: {deleting}"
        );
        assert_eq!(
            deleting["state"],
            json!(DELETING),
            "case {case:?}: expected the accepted delete to answer {DELETING}, got {:?}",
            deleting["state"]
        );
        if row.settle_the_holder {
            described_once_in(&router, case, &holder_id, DELETED).await;
        }

        // Leg four: the input is free on the very next read — no poll, because
        // the acceptance above is what owed the release.
        let released = describe_input(&router, case, &input_id).await;
        assert_eq!(
            released["attachedChannels"],
            json!([]),
            "case {case:?}: expected the accepted delete to release the input at once, got {:?}",
            released["attachedChannels"]
        );

        // Leg five: the body refused in leg two is accepted unchanged, and the
        // channel it creates is one of its own that settles.
        let (status, recreated) = create_channel(&router, body).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the refused body to be accepted once the input was freed, \
             got {status}: {recreated}"
        );
        let recreated_id = recreated["channel"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_ne!(
            recreated_id, holder_id,
            "case {case:?}: expected the repeat to create a channel of its own, got the holder \
             {holder_id} back: {recreated}"
        );
        let settled = described_once_in(&router, case, &recreated_id, IDLE).await;
        // It is the channel the request described, read back out of the settled
        // record: the class it asked for, the role it runs as, and one egress
        // endpoint per pipeline of that class.
        assert_eq!(
            settled["channelClass"],
            json!(row.effective_class()),
            "case {case:?}: expected the recreated channel in class {:?}, got {:?}",
            row.effective_class(),
            settled["channelClass"]
        );
        assert_eq!(
            settled["roleArn"].as_str(),
            role_arn.as_deref(),
            "case {case:?}: expected the recreated channel to run as {role_arn:?}, got {:?}",
            settled["roleArn"]
        );
        assert_eq!(
            settled["egressEndpoints"].as_array().map(Vec::len),
            Some(pipelines_of(row.effective_class())),
            "case {case:?}: expected one egress endpoint per pipeline of {:?}, got {:?}",
            row.effective_class(),
            settled["egressEndpoints"]
        );
        // And the input it attaches is held by it alone.
        let reattached = describe_input(&router, case, &input_id).await;
        assert_eq!(
            reattached["attachedChannels"],
            json!([recreated_id]),
            "case {case:?}: expected the input to be held by the recreated channel, got {:?}",
            reattached["attachedChannels"]
        );
    }
}
