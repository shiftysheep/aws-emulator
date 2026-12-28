// SPDX-License-Identifier: CC0-1.0

//! WHICH of a mutating tagging call's two verdicts is taken FIRST, end to end over HTTP.
//!
//! The rule under test: the verdict on the `ResourceARN` comes before the verdict on the keys,
//! so a call naming a key in the reserved platform namespace against an ARN this service
//! cannot serve is answered with the ARN's own refusal — its status, its `Code` and its
//! sentence — and never with the reserved-key refusal, which would report a rule about the
//! keys for a resource the call could not have addressed in the first place. Both routes that
//! MUTATE a resource's pairs ask the two questions in that one order, so a client gets the
//! same answer for the same ARN whether it was writing a key or removing one.
//!
//! WHAT each verdict answers is pinned by the sibling suites — the reserved namespace over
//! every mutating route by [`crate::reserved_tag_keys`], and the ARN verdict over the three
//! tagging routes by [`crate::resource_tagging`]. This suite pins only their ORDER, which
//! neither can see: a call carrying BOTH defects is the only one whose answer says which
//! question was asked first. The harness and the refusal reducer are the sibling suite's, so
//! both drive the same request shapes.
//!
//! The table spans what the rule generalises over: the CLASS of unservable ARN (one of this
//! service's own resource type holding no meeting, one whose meeting `DeleteMeeting` ended,
//! and one of another vendor's resource entirely, which earn two different refusals), the
//! form of the reserved key (the bare namespace, a key under it, and the namespace in upper
//! case), and the direction of the mutation (the write and the removal).

use serde_json::Value;
use service_com_amazonaws_chimesdkmeetings_chimemeetingssdkservice::state;
use service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED;

use crate::capability_refusal_message::call;
use crate::reserved_tag_keys::{refusal_of, Emulator};

/// Reserved keys the rows below carry: the namespace on its own, a key under it, and the
/// namespace spelled in upper case, since what is reserved is the namespace rather than one
/// casing of it. Source: `service_common::chime_tags::RESERVED_TAG_KEY_PREFIX`.
const RESERVED_KEYS: &[&str] = &["aws:", "aws:owner", "AWS:cost-center"];

/// The value a reserved key is written with on the WRITE direction; the removal names the key
/// alone.
const WRITTEN_VALUE: &str = "platform";

/// One row: an ARN no mutating tagging call may address, and the refusal it earns.
struct UnservableArn {
    case: &'static str,
    arn: String,
    status: u16,
    code: &'static str,
    message: String,
}

/// RULE: the ARN's verdict precedes the keys' verdict on both mutating routes, so a call that
/// carries both defects answers the ARN's refusal.
#[tokio::test]
async fn the_arn_verdict_precedes_the_reserved_key_verdict_on_both_mutating_routes() {
    let emulator = Emulator::new();

    // An ARN of this service's own resource type whose id names no meeting ever minted, built
    // the one way this crate builds a meeting's ARN.
    let never_minted = state::meeting_arn("00000000-0000-4000-8000-000000000000", "us-east-1");
    // The ARN of a meeting this service held and `DeleteMeeting` ended.
    let ended_arn = emulator.meeting_arn("tok-ended", &[]).await;
    let ended_id = ended_arn
        .rsplit('/')
        .next()
        .expect("a meeting ARN carries its id")
        .to_string();
    let deleted = call(
        &emulator.router,
        "DELETE",
        &format!("/meetings/{ended_id}"),
        None,
    )
    .await;
    assert_eq!(
        deleted.status, 204,
        "DeleteMeeting: expected 204, got {} with {:?}",
        deleted.status, deleted.body
    );
    // An ARN of another vendor's resource entirely, which names nothing of this family.
    let foreign = "arn:aws:sqs:us-east-1:000000000000:queue/q1";

    let rows = vec![
        UnservableArn {
            case: "an ARN of this service's type naming no meeting",
            arn: never_minted,
            status: 400,
            code: state::BAD_REQUEST_CODE,
            message: state::INVALID_MEETING_ID_MESSAGE.to_string(),
        },
        UnservableArn {
            case: "the ARN of a meeting that has been deleted",
            arn: ended_arn,
            status: 400,
            code: state::BAD_REQUEST_CODE,
            message: state::INVALID_MEETING_ID_MESSAGE.to_string(),
        },
        UnservableArn {
            case: "an ARN of another vendor's resource",
            arn: foreign.to_string(),
            status: 404,
            code: "NotFound",
            message: format!("resource {foreign} does not exist"),
        },
    ];

    for row in &rows {
        for key in RESERVED_KEYS {
            let expected = (row.status, Some(row.code), Some(row.message.as_str()));
            let written = emulator.tag(&row.arn, &[(key, WRITTEN_VALUE)]).await;
            let removed = emulator.untag(&row.arn, &[key]).await;
            for (route, reply) in [("TagResource", &written), ("UntagResource", &removed)] {
                assert_eq!(
                    refusal_of(reply),
                    expected,
                    "case {:?} with {key:?} on {route}: expected the ARN's own refusal \
                     {expected:?}, got {:?} with {:?}",
                    row.case,
                    reply.status,
                    reply.body
                );
                assert_ne!(
                    reply.body.get("Message").and_then(Value::as_str),
                    Some(SYSTEM_TAG_MUTATION_REFUSED),
                    "case {:?} with {key:?} on {route}: the keys were judged before the ARN, so \
                     the call was answered with a rule about keys for a resource it could not \
                     address",
                    row.case
                );
            }
        }
    }

    // The control: against an ARN the routes DO serve, the very same keys earn the
    // reserved-namespace refusal — so the rows above answer the ARN's refusal because the ARN
    // is judged first, not because a reserved key goes unnoticed.
    let served_arn = emulator.meeting_arn("tok-served", &[]).await;
    for key in RESERVED_KEYS {
        let written = emulator.tag(&served_arn, &[(key, WRITTEN_VALUE)]).await;
        let removed = emulator.untag(&served_arn, &[key]).await;
        for (route, reply) in [("TagResource", &written), ("UntagResource", &removed)] {
            assert_eq!(
                refusal_of(reply),
                (
                    400,
                    Some(state::BAD_REQUEST_CODE),
                    Some(SYSTEM_TAG_MUTATION_REFUSED)
                ),
                "case a servable ARN with {key:?} on {route}: expected the reserved-namespace \
                 refusal, got {:?} with {:?}",
                reply.status,
                reply.body
            );
        }
    }
}
