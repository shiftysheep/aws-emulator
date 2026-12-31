// SPDX-License-Identifier: CC0-1.0

//! WHICH attribute a request carrying several faulty `Attributes` entries is refused for, driven
//! over the wire (`POST /` with `X-Amz-Target: AmazonSQS.<OperationName>`) through the shared
//! harness in [`super::support`].
//!
//! THE RULE, stated over the classes a fault can fall in: a map carrying several faulty entries is
//! refused for one of them by the CLASS of the fault, never by the order the request wrote its
//! keys in. A value the attribute's published value SET does not hold is answered ahead of every
//! other entry; then, on a WRITE, text no value of the attribute's form could be read in; then a
//! value read and found ABOVE the largest that attribute takes, standing in one band with a NAME
//! the call does not have for the queue it addresses, the two settled between the attribute names
//! themselves; then, on a CREATE, that unreadable text, which a create judges after the value it
//! could read; then a value read and found BELOW the smallest that attribute takes; and last the
//! one change no queue admits. Within one class the attribute the model lists first is answered.
//!
//! These rows drive the whole of that order with EXACT answers, and each row is paired with a
//! sibling carrying the same classes on other attributes with other values, so the rows span the
//! classes rather than the maps one recording happened to carry.
//! [`super::attribute_refusal_precedence`] drives the same rule over pairs in both key orders.

use super::support::{
    create_ok, create_queue_in_order, emulator, error_code, fifo_attributes, message_of,
    set_attributes_in_order,
};

/// One row: the call, the `Attributes` entries in the order the row writes them, and the refusal
/// the rule says that map draws — the code and the whole sentence.
struct Row {
    case: &'static str,
    on_create: bool,
    entries: &'static [(&'static str, &'static str)],
    code: &'static str,
    message: &'static str,
}

/// The rows, two to a class pairing: the first of each pair is a map this service's recordings
/// pin, the second the same classes on other attributes and other values.
///
/// Source of the bounds each faulty value breaks: the `Attributes` documentation of
/// `CreateQueue`/`SetQueueAttributes` — "An integer from 0 to 43,200" (`VisibilityTimeout`), "An
/// integer from 1,024 bytes ... to 1,048,576 bytes" (`MaximumMessageSize`), "An integer from 60
/// seconds ... to 1,209,600 seconds" (`MessageRetentionPeriod`), "An integer from 0 to 20
/// (seconds)" (`ReceiveMessageWaitTimeSeconds`), "An integer from 0 to 900 seconds"
/// (`DelaySeconds`), "An integer representing seconds, between 60 seconds ... and 86,400 seconds"
/// (`KmsDataKeyReusePeriodSeconds`), and the two flags, which take `true` and `false`.
const ROWS: &[Row] = &[
    // A create: the value above the largest its attribute takes is answered ahead of the
    // unreadable flag and the below-minimum size, and before the unrecognised key, which sorts
    // after it.
    Row {
        case: "create: above-maximum number, unreadable flag, unrecognised key sorting after it",
        on_create: true,
        entries: &[
            ("FifoQueue", "true"),
            ("MaximumMessageSize", "1023"),
            ("VisibilityTimeout", "43201"),
            ("Zeta", "x"),
            ("SqsManagedSseEnabled", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    Row {
        case: "create: the same classes on other attributes",
        on_create: true,
        entries: &[
            ("FifoQueue", "true"),
            ("MessageRetentionPeriod", "59"),
            ("ReceiveMessageWaitTimeSeconds", "21"),
            ("Zulu", "x"),
            ("ContentBasedDeduplication", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ReceiveMessageWaitTimeSeconds.",
    },
    // A create: the unrecognised key sorts BEFORE the above-maximum number, so the band is
    // answered for the key — the name class, not the value class.
    Row {
        case: "create: unrecognised key sorting before the above-maximum number",
        on_create: true,
        entries: &[
            ("VisibilityTimeout", "43201"),
            ("Alpha", "x"),
            ("Policy", "not-json"),
            ("KmsDataKeyReusePeriodSeconds", "59"),
        ],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: the same classes on other attributes",
        on_create: true,
        entries: &[
            ("DelaySeconds", "901"),
            ("Ant", "x"),
            ("RedrivePolicy", "not-json"),
        ],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Ant.",
    },
    // A write: an unrecognised key is answered ahead of a value below the smallest its attribute
    // takes, whatever the two names are.
    Row {
        case: "write: unrecognised key beside a below-minimum number",
        on_create: false,
        entries: &[("MessageRetentionPeriod", "59"), ("Alpha", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "write: the same classes, the key sorting after the attribute",
        on_create: false,
        entries: &[("MaximumMessageSize", "1023"), ("Zulu", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Zulu.",
    },
    // A write: text it could not read at all is answered ahead of the numbers it read, above and
    // below their bounds alike.
    Row {
        case: "write: unreadable flag beside numbers above and below their bounds",
        on_create: false,
        entries: &[
            ("MessageRetentionPeriod", "59"),
            ("DelaySeconds", "901"),
            ("SqsManagedSseEnabled", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter SqsManagedSseEnabled.",
    },
    Row {
        case: "write: the same classes on other attributes",
        on_create: false,
        entries: &[
            ("MaximumMessageSize", "1023"),
            ("ReceiveMessageWaitTimeSeconds", "21"),
            ("ContentBasedDeduplication", "maybe"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter ContentBasedDeduplication.",
    },
    // Two documents neither of which reads: one class, so the attribute the model lists first is
    // answered — the queue policy ahead of the two redrive documents, and the redrive policy
    // ahead of the redrive permission document.
    Row {
        case: "write: an unreadable queue policy beside an unreadable permission document",
        on_create: false,
        entries: &[("RedriveAllowPolicy", "not-json"), ("Policy", "not-json")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter Policy.",
    },
    Row {
        case: "write: the two redrive documents, neither of which reads",
        on_create: false,
        entries: &[
            ("RedriveAllowPolicy", "not-json"),
            ("RedrivePolicy", "not-json"),
        ],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter RedrivePolicy. Reason: Redrive policy is not a \
                  valid JSON map.",
    },
    // The band is settled between the names AS WRITTEN, so a key spelled in lower case comes
    // after every attribute name and the band is answered for the attribute.
    Row {
        case: "create: lower-case key beside an above-maximum number",
        on_create: true,
        entries: &[("alpha", "x"), ("VisibilityTimeout", "43201")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
    // Two keys the call does not have: the one the request wrote FIRST is the one held, and the
    // band is settled with it — so these two rows, one map in both orders, answer differently.
    Row {
        case: "create: two unrecognised keys, the first sorting before the band attribute",
        on_create: true,
        entries: &[("Alpha", "x"), ("VisibilityTimeout", "43201"), ("Zeta", "x")],
        code: "InvalidAttributeName",
        message: "Unknown Attribute Alpha.",
    },
    Row {
        case: "create: the same map with the keys the other way round",
        on_create: true,
        entries: &[("Zeta", "x"), ("VisibilityTimeout", "43201"), ("Alpha", "x")],
        code: "InvalidAttributeValue",
        message: "Invalid value for the parameter VisibilityTimeout.",
    },
];

/// RULE: each map is refused for the attribute its classes name, with that attribute's own code
/// and sentence.
#[tokio::test]
async fn a_faulty_map_is_refused_for_the_attribute_its_classes_name() {
    for (index, row) in ROWS.iter().enumerate() {
        let router = emulator();
        // A queue the create designates as FIFO needs the name a FIFO queue carries; a create
        // that designates none builds a standard queue. The write rows address a FIFO queue,
        // which carries every attribute they name.
        let designates_fifo = row.entries.iter().any(|(name, _)| *name == "FifoQueue");
        let name = match row.on_create && !designates_fifo {
            true => format!("classes-{index}"),
            false => format!("classes-{index}.fifo"),
        };
        let (status, parsed) = match row.on_create {
            true => create_queue_in_order(&router, &name, row.entries).await,
            false => {
                let url = create_ok(&router, &name, &fifo_attributes(&[])).await;
                set_attributes_in_order(&router, &url, row.entries).await
            }
        };
        assert_eq!(
            (status, error_code(&parsed).as_str(), message_of(&parsed)),
            (400, row.code, row.message.to_string()),
            "case {}: expected {} / {}, got {status} with {parsed}",
            row.case,
            row.code,
            row.message
        );
    }
}
