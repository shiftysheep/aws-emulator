// SPDX-License-Identifier: CC0-1.0

//! How many conditions a write of the Amazon SimpleDB 2009-04-15 API may be held to.
//!
//! RULE: a conditional write of that API (`PutAttributes`, `DeleteAttributes`) is held to
//! AT MOST ONE `Expected` condition — a call naming a second attribute to hold the write
//! to is refused `400 MultipleExpectedNames`, "Only one Expected.Name can be specified",
//! the code and sentence that API's error list publishes for it — and the refusal comes
//! before any condition is judged and before anything is written, so the item is left
//! exactly as it was.
//!
//! Each row below drives that rule through the real wire path, and the rows differ along
//! what the rule generalises over: the action on each side of the condition reader, the
//! FORM each condition takes (an expected value, an expected absence), the indexes
//! carrying them (adjacent, non-contiguous), how MANY there are (one, two, far more than
//! one call could ever write attributes), and whether the extra condition would itself
//! have held, failed, or been malformed.

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::MAX_SUBMITTED_ATTRIBUTES;

use crate::domain_export_lifecycle::emulator;
use crate::simpledb_query_api::{create_domain, get_attributes, put_attribute, query, text_of};

/// The domain every row below works on.
const DOMAIN: &str = "one-condition-domain";

/// The pairs every row's item is seeded with before its call.
const SEED: [(&str, &str); 2] = [("colour", "blue"), ("size", "large")];

/// What the API must answer a row's call with.
enum Answer {
    /// The call is served, and afterwards the item holds exactly these pairs.
    Served(Vec<(&'static str, &'static str)>),
    /// The call is refused for naming a second condition, and the item still holds the
    /// pairs it was seeded with.
    RefusedAsASecondCondition,
}

/// One row: the clause it observes, the action it drives, the `Expected` parameters it
/// carries beyond the action's own, and what must come back.
struct Row {
    case: &'static str,
    action: &'static str,
    conditions: Vec<(String, String)>,
    answer: Answer,
}

/// One condition in the value form: the attribute has to hold exactly `value`.
fn holds_value(index: u32, name: &str, value: &str) -> Vec<(String, String)> {
    vec![
        (format!("Expected.{index}.Name"), name.to_string()),
        (format!("Expected.{index}.Value"), value.to_string()),
    ]
}

/// One condition in the absence form: the item must not hold the attribute at all.
fn is_absent(index: u32, name: &str) -> Vec<(String, String)> {
    vec![
        (format!("Expected.{index}.Name"), name.to_string()),
        (format!("Expected.{index}.Exists"), "false".to_string()),
    ]
}

/// The parameters of several conditions, in the order the request sends them.
fn both(first: Vec<(String, String)>, second: Vec<(String, String)>) -> Vec<(String, String)> {
    first.into_iter().chain(second).collect()
}

/// What the item holds after a served `PutAttributes` row: the seed plus the pair every
/// row of this file writes.
fn seed_plus_written() -> Vec<(&'static str, &'static str)> {
    vec![("colour", "blue"), ("size", "large"), ("weight", "heavy")]
}

#[tokio::test]
async fn a_write_is_held_to_at_most_one_expected_condition() {
    let router = emulator();
    create_domain(&router, DOMAIN).await;

    // Far more conditions than one call could ever carry attribute pairs, every one of
    // them a condition that holds on its own.
    let many: Vec<(String, String)> = (0..=MAX_SUBMITTED_ATTRIBUTES as u32)
        .flat_map(|index| holds_value(index, "colour", "blue"))
        .collect();

    let rows: Vec<Row> = vec![
        Row {
            case: "a write carrying no condition at all",
            action: "PutAttributes",
            conditions: vec![],
            answer: Answer::Served(seed_plus_written()),
        },
        Row {
            case: "one condition in the value form",
            action: "PutAttributes",
            conditions: holds_value(0, "colour", "blue"),
            answer: Answer::Served(seed_plus_written()),
        },
        Row {
            case: "one condition in the value form under a high index",
            action: "PutAttributes",
            conditions: holds_value(97, "colour", "blue"),
            answer: Answer::Served(seed_plus_written()),
        },
        Row {
            case: "one condition in the absence form",
            action: "PutAttributes",
            conditions: is_absent(0, "weight"),
            answer: Answer::Served(seed_plus_written()),
        },
        Row {
            case: "one condition whose Name is sent twice under its own index: the first \
                   occurrence decides, so the call still carries one condition",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name".to_string(), "colour".to_string()),
                ("Expected.0.Name".to_string(), "size".to_string()),
                ("Expected.0.Value".to_string(), "blue".to_string()),
            ],
            answer: Answer::Served(seed_plus_written()),
        },
        Row {
            case: "two conditions in the value form, both of which hold",
            action: "PutAttributes",
            conditions: both(
                holds_value(0, "colour", "blue"),
                holds_value(1, "size", "large"),
            ),
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "two conditions at non-contiguous indexes, the second of which would not \
                   have held",
            action: "PutAttributes",
            conditions: both(
                holds_value(2, "colour", "blue"),
                holds_value(10, "size", "small"),
            ),
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "two conditions in different forms",
            action: "PutAttributes",
            conditions: both(holds_value(0, "colour", "blue"), is_absent(1, "weight")),
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "two conditions both in the absence form",
            action: "PutAttributes",
            conditions: both(is_absent(0, "weight"), is_absent(1, "shape")),
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "two conditions whose second is itself malformed: a second condition is \
                   refused for being a second one",
            action: "PutAttributes",
            conditions: both(
                holds_value(0, "colour", "blue"),
                both(holds_value(1, "size", "large"), is_absent(1, "size")),
            ),
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "more conditions than one call could carry attribute pairs",
            action: "PutAttributes",
            conditions: many,
            answer: Answer::RefusedAsASecondCondition,
        },
        Row {
            case: "a delete held to one condition",
            action: "DeleteAttributes",
            conditions: holds_value(0, "colour", "blue"),
            answer: Answer::Served(vec![("colour", "blue")]),
        },
        Row {
            case: "a delete held to two conditions",
            action: "DeleteAttributes",
            conditions: both(
                holds_value(0, "colour", "blue"),
                holds_value(1, "size", "large"),
            ),
            answer: Answer::RefusedAsASecondCondition,
        },
    ];

    for (position, row) in rows.iter().enumerate() {
        let item = format!("item-{position}");
        for (name, value) in SEED {
            put_attribute(&router, DOMAIN, &item, name, value, false).await;
        }

        // `PutAttributes` writes one pair; `DeleteAttributes` deletes one of the seeded
        // attributes — so a served row is observable in what the item holds afterwards.
        let mut parameters: Vec<(&str, &str)> = vec![
            ("Action", row.action),
            ("Version", API_VERSION),
            ("DomainName", DOMAIN),
            ("ItemName", item.as_str()),
        ];
        if row.action == "PutAttributes" {
            parameters.push(("Attribute.0.Name", "weight"));
            parameters.push(("Attribute.0.Value", "heavy"));
        } else {
            parameters.push(("Attribute.0.Name", "size"));
        }
        parameters.extend(
            row.conditions
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );

        let (status, body) = query(&router, &parameters).await;
        let case = row.case;
        let held = get_attributes(&router, DOMAIN, &item).await;
        let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect()
        };

        match &row.answer {
            Answer::Served(expected) => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                assert_eq!(
                    held,
                    owned(expected),
                    "case {case}: expected the item to hold {expected:?} afterwards, got \
                     {held:?}"
                );
            }
            Answer::RefusedAsASecondCondition => {
                let code = text_of(&body, "Code").unwrap_or_default();
                let message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (
                        400,
                        "MultipleExpectedNames",
                        "Only one Expected.Name can be specified"
                    ),
                    "case {case}: expected (400, MultipleExpectedNames, \"Only one \
                     Expected.Name can be specified\"), got ({status}, {code}, {message:?})"
                );
                assert_eq!(
                    held,
                    owned(&SEED),
                    "case {case}: a refused write must leave the item as it was, expected \
                     {SEED:?}, got {held:?}"
                );
            }
        }
    }
}
