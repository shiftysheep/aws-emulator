// SPDX-License-Identifier: CC0-1.0

//! What a request carrying ONE faulty attribute among many sound ones is refused for, driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared
//! harness in [`super::support`].
//!
//! THE RULE: which of a map's faults a request is refused for is settled by the CLASS of each
//! fault ([`super::attribute_fault_class_order`] drives the whole of that order), so a map
//! carrying exactly ONE faulty entry is refused for THAT entry — the sound entries it came with
//! change nothing about what is wrong with it. A caller that supplies one bad value among ten
//! good ones is therefore always told which value to fix, and the queue is left exactly as it
//! was.
//!
//! The rows span what the rule generalises over: the faulty entry written first, in the middle
//! and last among the sound ones; maps from two to eleven entries; both calls that take an
//! attribute map; and a fault of each class — a name the call does not have, text no value of
//! the attribute's form could be read in, a number outside a published range, and a value
//! outside a published value set.

use super::support::{
    all_attributes, create_ok, create_queue_in_order, emulator, error_code, fifo_attributes,
    message_of, set_attributes_in_order,
};

/// The attribute entries a row surrounds its faulty one with: values every one of these
/// attributes takes, so none of them is a second fault.
///
/// Source: the `Attributes` documentation of `CreateQueue`/`SetQueueAttributes` — "An integer
/// from 0 to 900 seconds" (`DelaySeconds`), "An integer from 1,024 bytes ... to 1,048,576 bytes"
/// (`MaximumMessageSize`), "An integer from 60 seconds ... to 1,209,600 seconds"
/// (`MessageRetentionPeriod`), "An integer from 0 to 20 (seconds)"
/// (`ReceiveMessageWaitTimeSeconds`), "An integer from 0 to 43,200" (`VisibilityTimeout`), and
/// the two FIFO flags.
const SOUND_ENTRIES: &[(&str, &str)] = &[
    ("DelaySeconds", "10"),
    ("MaximumMessageSize", "2048"),
    ("MessageRetentionPeriod", "600"),
    ("ReceiveMessageWaitTimeSeconds", "5"),
    ("VisibilityTimeout", "90"),
    ("ContentBasedDeduplication", "true"),
    ("DeduplicationScope", "messageGroup"),
    ("FifoThroughputLimit", "perMessageGroupId"),
    ("SqsManagedSseEnabled", "true"),
    ("KmsDataKeyReusePeriodSeconds", "300"),
];

/// One faulty entry and the refusal it draws on its own: the code the answer carries and the
/// whole sentence it states.
struct Faulty {
    name: &'static str,
    value: &'static str,
    code: &'static str,
    message: &'static str,
}

/// A fault of each class a map can carry, with the refusal each draws alone.
const FAULTS: &[Faulty] = &[
    Faulty {
        name: "Bogus",
        value: "x",
        code: "InvalidAttributeName",
        message: "Unknown Attribute Bogus.",
    },
    Faulty {
        name: "ContentBasedDeduplication",
        value: "yes",
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ContentBasedDeduplication.",
    },
    Faulty {
        name: "VisibilityTimeout",
        value: "43201",
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    Faulty {
        name: "DeduplicationScope",
        value: "nowhere",
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter DeduplicationScope. Reason: not a supported \
                  value.",
    },
];

/// RULE: one faulty entry among sound ones is answered for itself, wherever it was written and
/// however many entries came with it, and the queue it addressed is unchanged.
#[tokio::test]
async fn one_faulty_entry_among_sound_ones_is_answered_for_itself() {
    let router = emulator();
    let url = create_ok(&router, "lone-fault.fifo", &fifo_attributes(&[])).await;
    let before = all_attributes(&router, &url).await;

    for faulty in FAULTS {
        // The sound entries this row surrounds the faulty one with: the faulty attribute itself
        // is never among them, so the map carries exactly one fault.
        let sound: Vec<(&str, &str)> = SOUND_ENTRIES
            .iter()
            .copied()
            .filter(|(name, _)| *name != faulty.name)
            .collect();
        for sound_count in [1usize, 4, sound.len()] {
            for place in [0usize, sound_count / 2, sound_count] {
                let mut entries: Vec<(&str, &str)> = sound[..sound_count].to_vec();
                entries.insert(place, (faulty.name, faulty.value));
                let case = format!(
                    "{} entries, the fault at {place}, {}={}",
                    entries.len(),
                    faulty.name,
                    faulty.value
                );

                let (status, parsed) = set_attributes_in_order(&router, &url, &entries).await;
                assert_eq!(
                    (status, error_code(&parsed).as_str(), message_of(&parsed)),
                    (400, faulty.code, faulty.message.to_string()),
                    "case SetQueueAttributes {case}: expected the lone fault to be answered, got \
                     {status} with {parsed}"
                );
                assert_eq!(
                    all_attributes(&router, &url).await,
                    before,
                    "case SetQueueAttributes {case}: a refused write must change nothing about \
                     the queue"
                );

                let mut created = vec![("FifoQueue", "true")];
                created.extend(entries.iter().copied());
                let (status, parsed) = create_queue_in_order(
                    &router,
                    &format!("lone-{}-{sound_count}-{place}.fifo", faulty.name),
                    &created,
                )
                .await;
                assert_eq!(
                    (status, error_code(&parsed).as_str(), message_of(&parsed)),
                    (400, faulty.code, faulty.message.to_string()),
                    "case CreateQueue {case}: expected the lone fault to be answered, got \
                     {status} with {parsed}"
                );
            }
        }
    }
}
