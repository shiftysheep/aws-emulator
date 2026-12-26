// SPDX-License-Identifier: CC0-1.0

//! WHICH key a schedule's encryption-context fence is read from: a write names its customer
//! managed key by one of the forms the modelled `KmsKeyArn` admits, and the cryptographic
//! operation the write performs is performed on the key that identifier RESOLVES to — end to
//! end over the wire through the real `MultiServiceRouter`, with Amazon SQS, IAM and KMS
//! mounted beside EventBridge Scheduler on ONE engine, so each key is minted with its own key
//! policy and each alias written by KMS's own handlers.
//!
//! RULE: `KmsKeyArn` is "the Amazon Resource Name (ARN) for the customer managed KMS key that
//! EventBridge Scheduler will use to encrypt and decrypt your data"
//! (`smithy_query(query="operation", operation="CreateSchedule")`), whose own pattern admits a
//! `key/` identifier and an `alias/` one (`^arn:aws[a-z-]*:kms:[a-z0-9\-]+:\d{12}:(key|alias)\
//! /[0-9a-zA-Z-_]*$`) — so the authority a write is decided by is the authority over the key
//! the identifier resolves to, read under an encryption context whose
//! [`SCHEDULE_ARN_CONTEXT_KEY`](service_com_amazonaws_scheduler_awschronosservice::state::SCHEDULE_ARN_CONTEXT_KEY)
//! entry is the schedule's own ARN. A key policy fencing that key to one schedule's context
//! therefore admits exactly the write naming THAT schedule and refuses a sibling of the same
//! key, whichever form the request named the key by, and the refusal names the identifier the
//! request stated
//! ([`kms_key_refusal`](service_com_amazonaws_scheduler_awschronosservice::state::kms_key_refusal)).
//!
//! What [`crate::context_fenced_key_admits_only_its_own_schedule`] tables is the FORM the fence
//! is written in; what [`crate::kms_key_resolution`] tables is whether the identifier resolves
//! to a key at all. This suite spans the remaining axis of the same rule — the form the write
//! names the key by, over a fence that is read from the key behind it — so the rows differ
//! along that form (the key's own ARN, an alias ARN for it), along WHICH of two sibling
//! schedules the fence names (so what decides a write is the schedule it addresses and not the
//! order the writes were made in), and along how wide the fence is drawn (around one schedule,
//! around every schedule of the account, which fences none of them out).
//!
//! Nothing here waits for an occurrence: every row states its one occurrence far enough ahead
//! that none falls due while the suite writes and reads it, because what these rows assert is
//! the write.

use serde_json::json;

use crate::context_fenced_key_admits_only_its_own_schedule::{
    assert_write, fenced_key_policy, given_key_with_policy, given_target_role, schedule_arn,
    schedule_arn_condition_key, schedule_body, DEFAULT_GROUP, WRITE_OCCURRENCE_IN,
};
use crate::kms_key_resolution::{emulator_with_kms, given_alias};
use crate::schedule_invocation::{given_queue, REGION};
use crate::wire_harness::account_id;

/// The FORM a write names its customer managed key by, both admitted by the modelled
/// `KmsKeyArn` pattern.
#[derive(Debug, Clone, Copy)]
enum Named {
    /// The key's own ARN, as `CreateKey` reported it.
    OwnArn,
    /// An alias ARN resolving to that same key.
    Alias,
}

/// How wide the key's fence is drawn, which is what decides each write made under it.
#[derive(Debug, Clone, Copy)]
enum Fence {
    /// One of the row's two schedules by position: the context value the policy admits is
    /// that schedule's own ARN.
    OneSchedule(usize),
    /// Every schedule of the account, which is the same fence widened until it excludes none.
    EveryScheduleOfTheAccount,
}

/// One row: how the write names the key, and what the key's fence then admits.
struct Row {
    case: &'static str,
    named: Named,
    fence: Fence,
}

const ROWS: &[Row] = &[
    Row {
        // The control: the form every other suite names a key by.
        case: "the key's own ARN, fenced to the first schedule",
        named: Named::OwnArn,
        fence: Fence::OneSchedule(0),
    },
    Row {
        case: "an alias ARN for that key, fenced to the first schedule",
        named: Named::Alias,
        fence: Fence::OneSchedule(0),
    },
    Row {
        // The same alias with the fence drawn around the OTHER schedule: the write made
        // first is the one refused, so what decides a write is the schedule it addresses.
        case: "an alias ARN for that key, fenced to the second schedule",
        named: Named::Alias,
        fence: Fence::OneSchedule(1),
    },
    Row {
        case: "an alias ARN for a key fenced around every schedule of the account",
        named: Named::Alias,
        fence: Fence::EveryScheduleOfTheAccount,
    },
];

/// The `Condition` the key's one `Deny` carries for a row, written against the schedule-ARN
/// encryption context the fence is drawn over.
fn condition(fence: Fence, names: &[String; 2]) -> serde_json::Value {
    match fence {
        Fence::OneSchedule(position) => json!({"StringNotEquals": {
            schedule_arn_condition_key(): schedule_arn(DEFAULT_GROUP, &names[position])
        }}),
        Fence::EveryScheduleOfTheAccount => json!({"StringNotLike": {
            schedule_arn_condition_key():
                format!("arn:aws:scheduler:*:{}:schedule/*/*", account_id())
        }}),
    }
}

/// Whether the row's fence admits the schedule at `position`.
fn admits(fence: Fence, position: usize) -> bool {
    match fence {
        Fence::OneSchedule(admitted) => admitted == position,
        Fence::EveryScheduleOfTheAccount => true,
    }
}

/// Every row: the fence a key policy draws over one schedule's encryption context decides each
/// write by the schedule that write names — admitting that schedule and refusing its sibling,
/// with nothing persisted for the refused one — whether the request named the key by its own
/// ARN or by an alias ARN resolving to it, and the refusal names the identifier the request
/// stated.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fence_is_read_from_the_key_the_written_identifier_resolves_to() {
    let emulator = emulator_with_kms(true);
    let (_, queue_arn) = given_queue(&emulator, "the suite", "alias-fence-target").await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let names = [
            format!("alias-fence-first-{index}"),
            format!("alias-fence-second-{index}"),
        ];
        // Each row mints its own key, fenced as that row states, so one row's writes never
        // decide another's.
        let key = given_key_with_policy(
            &emulator,
            case,
            &fenced_key_policy(condition(row.fence, &names)),
        )
        .await;
        // What the write STATES as its key: the key itself, or an alias standing for it.
        let stated = match row.named {
            Named::OwnArn => key.clone(),
            Named::Alias => {
                given_alias(
                    &emulator,
                    case,
                    REGION,
                    &format!("alias-fence-{index}"),
                    &key,
                )
                .await
            }
        };
        let role = given_target_role(
            &emulator,
            case,
            &format!("alias-fence-role-{index}"),
            &queue_arn,
            &stated,
        )
        .await;

        for (position, name) in names.iter().enumerate() {
            assert_write(
                &emulator,
                case,
                name,
                schedule_body(
                    DEFAULT_GROUP,
                    &queue_arn,
                    &role,
                    &stated,
                    WRITE_OCCURRENCE_IN,
                    "{}",
                ),
                &stated,
                admits(row.fence, position),
            )
            .await;
        }
    }
}
