// SPDX-License-Identifier: CC0-1.0

//! A dataset column is judged by its DECLARATION, never by what it is called.
//!
//! The part of the ingestion suite that drives a metadata record against the columns of its
//! dataset's schema: a column named like an event keyword or like another record kind's
//! identifier is judged by the two schema rules like any other, and the one column a record
//! states outside its properties map is exempt from the required-value rule alone.

use super::*;

/// The reserved event keywords a metadata record of `kind` carries NO member for: the six
/// keywords `Event$properties` / `ActionInteraction$properties` list
/// ([`RESERVED_PROPERTY_KEYS`], which cites the model doc), minus the ONE that names this
/// record's own identifier member ([`MetadataKind::record_id_member`]), which the service
/// does fill from the record itself and which
/// [`the_record_identifier_column_is_the_only_exempt_column`] covers.
///
/// It is one keyword per kind, not the three identifier members together: `userId` is a
/// keyword an item or action record carries no member for, because only a user record has
/// a `userId`.
pub(super) fn keywords_a_metadata_record_carries_no_member_for(kind: MetadataKind) -> Vec<&'static str> {
    RESERVED_PROPERTY_KEYS
        .into_iter()
        .filter(|keyword| *keyword != kind.record_id_member())
        .collect()
}

/// What the rule requires for one column declaration and one record, stated without the
/// column's name so a row can be run for any column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ColumnOutcome {
    /// The record fits the column: HTTP 200 and the record is stored.
    Accepted,
    /// The column admits no null and the record has no value for it.
    MissingRequired,
    /// The record's value is of a JSON type the declared Avro type does not hold.
    TypeMismatch,
}

impl ColumnOutcome {
    /// The `message` of the 400 this outcome is answered with, for the column named
    /// `column` in the one normal form both of its spellings fold to, or `None` for an
    /// accepted record.
    pub(super) fn message(self, column: &str) -> Option<String> {
        match self {
            ColumnOutcome::Accepted => None,
            ColumnOutcome::MissingRequired => Some(format!(
                "Schema validation failed with {column}: missing required attribute"
            )),
            ColumnOutcome::TypeMismatch => Some(format!(
                "Schema validation failed with {column}: type mismatch"
            )),
        }
    }
}

/// One row of the column table: the Avro `type` the column is declared with, what the
/// record sends for it, and the answer the rule requires. `{key}` in `properties` stands
/// for the column's camel-case properties key and `{field}` for the upper-snake spelling a
/// schema declares, so one row runs for any column name.
pub(super) struct ColumnCase {
    pub(super) declared_type: &'static str,
    /// The record's `properties`, or `None` for a record carrying no `properties` member.
    pub(super) properties: Option<&'static str>,
    pub(super) outcome: ColumnOutcome,
}

/// The rows, spanning the declared Avro type (a string type, an integer type, and a union
/// with `"null"` — the optional column), the JSON type the record sends for it, the
/// spelling the record writes the key in, and the form an unset column takes (an omitted
/// key, an explicit `null`). A record carrying no `properties` member at all is not a row:
/// it is refused for the record before any column is consulted
/// ([`a_record_with_no_properties_is_refused_before_the_schema_is_consulted`]).
pub(super) const COLUMN_CASES: &[ColumnCase] = &[
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":"x"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":"x"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":true}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":null}"#),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":1700000000}"#),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":"last spring"}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    ColumnCase {
        declared_type: r#""long""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::MissingRequired,
    },
    ColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    ColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
];

/// A metadata record carries nothing but its identifier and its `properties`, so every
/// column of its dataset's schema other than that identifier can only be filled from the
/// properties map — WHATEVER the column is called. A column named like one of the keywords
/// an event's properties map reserves is therefore judged by the two schema rules exactly
/// as an ordinarily named column is: required when its declared type admits no null, and
/// type-checked against the value the record does send.
#[tokio::test]
pub(super) async fn a_column_named_like_an_event_keyword_is_judged_like_any_other_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for keyword in keywords_a_metadata_record_carries_no_member_for(kind) {
            let field = field_name(keyword);
            // The column as a refusal states it: one normal form, lower-cased and without
            // the word separators.
            let column = field.replace('_', "").to_lowercase();
            for case in COLUMN_CASES {
                let declaration =
                    format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
                let properties = case.properties.map(|properties| {
                    properties.replace("{key}", keyword).replace("{field}", &field)
                });
                let label = format!("{route} column {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, &declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties.as_deref()))
                    .await;

                match case.outcome.message(&column) {
                    None => {
                        assert_accepted(&label, &reply);
                        assert_eq!(
                            emulator.stored_records(dataset, kind).len(),
                            1,
                            "case {label:?}: a record that fits the column is stored, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                    Some(expected) => {
                        assert_refused(&label, &reply, 400, "InvalidInputException");
                        assert_eq!(
                            refusal_message(&reply),
                            expected,
                            "case {label:?}: expected the message {expected:?}, got {:?}",
                            reply.body
                        );
                        assert!(
                            emulator.stored_records(dataset, kind).is_empty(),
                            "case {label:?}: a refused batch stores nothing, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                }
            }
        }
    }
}

/// The bound of that rule: the ONE column a metadata record does carry a member for stays
/// exempt. The identifier column (`ITEM_ID` / `USER_ID` / `ACTION_ID`, declared required by
/// [`schema_declaring`]) is named by no properties key here and the put is still served —
/// including `USER_ID`, which is also one of the event keywords: what exempts it is the
/// record's own `userId` member, not the name.
#[tokio::test]
pub(super) async fn the_record_identifier_column_is_the_only_exempt_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for properties in [Some(r#"{"tags":"a|b"}"#), Some("{}")] {
            let label = format!("{route} identifier column, record {properties:?}");
            let emulator = Emulator::new();
            // The other column is optional, so the identifier is the only one the record
            // could be refused for.
            seed_dataset_with_schema(
                &emulator,
                dataset,
                &schema_declaring(route, r#"{"name":"TAGS","type":["null","string"]}"#),
            );
            let reply = emulator
                .post(route, &metadata_body_carrying(route, properties))
                .await;

            assert_accepted(&label, &reply);
            assert_eq!(
                emulator.stored_records(dataset, kind).len(),
                1,
                "case {label:?}: the identifier is filled from the record's own member, got {:?}",
                emulator.stored_records(dataset, kind)
            );
        }
    }
}

/// And a union pairing `"null"` with such a name is the optional column it declares: the
/// `null` branch is readable, so the column is not required, and the other branch judges
/// no value.
#[tokio::test]
pub(super) async fn a_union_of_null_and_an_unrecognised_type_name_is_an_optional_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for declaration in [
            r#"{"name":"TAGS","type":["null","bytes"]}"#,
            r#"{"name":"TAGS","type":["null",{"type":"array","items":"string"}]}"#,
        ] {
            for properties in RECORD_PROPERTIES {
                let case = format!("{route} schema field {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, declaration));
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties))
                    .await;
                assert_accepted(&case, &reply);
                assert_eq!(
                    emulator.stored_records(dataset, kind).len(),
                    1,
                    "case {case:?}: an optional column stores the record, got {:?}",
                    emulator.stored_records(dataset, kind)
                );
            }
        }
    }
}

/// One row of the repeated-spelling table: the column the record's dataset declares, the
/// `properties` the record sends for it, and the answer the rule requires.
pub(super) struct RepeatedSpellingCase {
    /// The one judged column, declared verbatim as a field of the record's schema.
    pub(super) column: &'static str,
    /// The record's `properties`, naming that column in more than one spelling (the last
    /// rows name it once, as the bound of the rule).
    pub(super) properties: &'static str,
    pub(super) outcome: SchemaOutcome,
}

/// The rows, spanning what the rule generalises over: how many spellings of one column a
/// record writes (one, two, three), which of them carries the value that does not fit
/// (the first the map holds, the last, one in the middle), which of the two rules it
/// breaks (a JSON type the column does not hold, an explicit `null` on a column that
/// requires a value), and the column's declared Avro type (`string`, `long`, a union with
/// `"null"`, and a type name this emulator judges no value by).
///
/// The spellings are the ones the correspondence between a `properties` key and a schema
/// field admits — the same name with its case folded and its word separators dropped — so
/// `MEMBER_SINCE`, `memberSince` and `member_since` are one column, and `memberSinceDate`
/// is another column entirely.
pub(super) const REPEATED_SPELLING_CASES: &[RepeatedSpellingCase] = &[
    // Two spellings of a `long` column, the value that does not fit written in the second
    // one the map holds, then in the first: neither position hides it.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":"last spring"}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":"last spring","memberSince":1700000000}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    // Three spellings, every one of them a value the column holds.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":17,"member_since":1}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // Three spellings, the one in the middle of the map's order carrying a value the
    // column does not hold.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":true,"member_since":1}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
    // The required-value rule, with the explicit `null` behind a spelling that does carry
    // a value, and ahead of it.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSince":null}"#,
        outcome: SchemaOutcome::MissingRequired("membersince"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":null,"memberSince":1700000000}"#,
        outcome: SchemaOutcome::MissingRequired("membersince"),
    },
    // A `string` column, both of its rules, with the spellings of a one-word name.
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":7}"#,
        outcome: SchemaOutcome::TypeMismatch("tier"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":null}"#,
        outcome: SchemaOutcome::MissingRequired("tier"),
    },
    RepeatedSpellingCase {
        column: r#"{"name":"TIER","type":"string"}"#,
        properties: r#"{"TIER":"gold","tier":"silver"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // An optional column: `null` is a value the union admits in every spelling, while a
    // number is one neither branch holds.
    RepeatedSpellingCase {
        column: r#"{"name":"HOME_REGION","type":["null","string"]}"#,
        properties: r#"{"HOME_REGION":null,"homeRegion":"north"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    RepeatedSpellingCase {
        column: r#"{"name":"HOME_REGION","type":["null","string"]}"#,
        properties: r#"{"HOME_REGION":"north","homeRegion":7}"#,
        outcome: SchemaOutcome::TypeMismatch("homeregion"),
    },
    // The bound of the rule in the other direction: a column whose declared type this
    // validator judges no VALUE by holds every one of its spellings. (Such a column still
    // requires a value — a non-union type name admits no null — so each spelling carries
    // one here.)
    RepeatedSpellingCase {
        column: r#"{"name":"TAGS","type":"bytes"}"#,
        properties: r#"{"TAGS":7,"tags":"a|b"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // …while the rule it DOES state — a non-union type name admits no null, so the column
    // requires a value — is still asked of every spelling.
    RepeatedSpellingCase {
        column: r#"{"name":"TAGS","type":"bytes"}"#,
        properties: r#"{"TAGS":7,"tags":null}"#,
        outcome: SchemaOutcome::MissingRequired("tags"),
    },
    // And a key that is NOT a spelling of the column is not judged against it: the fold
    // is over case and word separators only, so a longer name is a different field, left
    // to the column it names (here, none).
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"MEMBER_SINCE":1700000000,"memberSinceDate":"last spring"}"#,
        outcome: SchemaOutcome::Accepted,
    },
    // One spelling, the two outcomes the single-key record already has: the rule is the
    // same rule, applied once.
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"memberSince":1700000000}"#,
        outcome: SchemaOutcome::Accepted,
    },
    RepeatedSpellingCase {
        column: r#"{"name":"MEMBER_SINCE","type":"long"}"#,
        properties: r#"{"memberSince":"last spring"}"#,
        outcome: SchemaOutcome::TypeMismatch("membersince"),
    },
];

/// A `properties` key and the schema field it names are two spellings of ONE column, and a
/// free-form JSON map may write that one name several times — so EVERY key naming a column
/// is a value OF it and is judged against it. A record whose second spelling of a column
/// carries a value the column does not hold, or an explicit `null` where the column
/// requires a value, is refused `InvalidInputException` (400) and stores nothing, whichever
/// position that key takes in the map; a record whose every spelling fits is accepted and
/// stored with all of them, so a later read of any of those keys reads a judged value.
#[tokio::test]
pub(super) async fn every_properties_key_naming_a_column_is_judged_against_that_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        for row in REPEATED_SPELLING_CASES {
            let case = format!("{route} column {} record {}", row.column, row.properties);
            let emulator = Emulator::new();
            seed_dataset_with_schema(&emulator, dataset, &schema_declaring(route, row.column));
            let reply = emulator
                .post(route, &metadata_body_carrying(route, Some(row.properties)))
                .await;

            match row.outcome.message() {
                None => {
                    assert_accepted(&case, &reply);
                    let stored = emulator.stored_records(dataset, kind);
                    let record = stored
                        .values()
                        .next()
                        .unwrap_or_else(|| panic!("case {case:?}: the record is stored"));
                    let submitted: Value = serde_json::from_str(row.properties)
                        .expect("the row's properties are a JSON object");
                    assert_eq!(
                        record.properties.as_ref(),
                        Some(&submitted),
                        "case {case:?}: an accepted record keeps every key it sent, got {:?}",
                        record.properties
                    );
                }
                Some(expected) => {
                    assert_refused(&case, &reply, 400, "InvalidInputException");
                    assert_eq!(
                        refusal_message(&reply),
                        expected,
                        "case {case:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    assert!(
                        emulator.stored_records(dataset, kind).is_empty(),
                        "case {case:?}: a refused batch stores nothing, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The exempt column is the record's OWN identifier column, and only the
// required-value rule spares it
// ---------------------------------------------------------------------------

/// The three metadata kinds, so a row can be run for the identifier member of a kind OTHER
/// than the one being put.
pub(super) const METADATA_KINDS: [MetadataKind; 3] = [
    MetadataKind::Items,
    MetadataKind::Users,
    MetadataKind::Actions,
];

/// A dataset schema whose ONLY column is `field`, declared verbatim, so a row states
/// exactly the `type` member it wants the record's identifier column declared with.
pub(super) fn schema_of_one_column(route: &str, field: &str) -> String {
    let record = match route {
        "/items" => "Items",
        "/users" => "Users",
        "/actions" => "Actions",
        other => panic!("{other} is not a metadata route"),
    };
    format!(
        r#"{{"type":"record","name":"{record}",
        "namespace":"com.amazonaws.personalize.schema","fields":[
        {field}],"version":"1.0"}}"#
    )
}

/// A metadata record carries exactly ONE identifier member — `Item$itemId`, `User$userId`,
/// `Action$actionId` (`smithy_query(query="shape", shape="Item,User,Action")`) — so a
/// column named after a DIFFERENT kind's identifier has no member the service could fill it
/// from and is judged by both schema rules like any ordinarily named column: required when
/// its declared type admits no null, and type-checked against the value the record sends.
///
/// The rows are the whole column table ([`COLUMN_CASES`]: the declared Avro type, the JSON
/// type the record sends, the spelling it writes the key in, and the forms an unset column
/// takes), run on each route for the two identifier members a record of that route's kind
/// does not carry.
#[tokio::test]
pub(super) async fn a_column_named_after_another_kinds_identifier_is_judged_like_any_other_column() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        let foreign_members = METADATA_KINDS
            .into_iter()
            .filter(|other| *other != kind)
            .map(MetadataKind::record_id_member);
        for member in foreign_members {
            let field = field_name(member);
            // The column as a refusal states it: one normal form, lower-cased and without
            // the word separators.
            let column = field.replace('_', "").to_lowercase();
            for case in COLUMN_CASES {
                let declaration = format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
                let properties = case.properties.map(|properties| {
                    properties.replace("{key}", member).replace("{field}", &field)
                });
                let label = format!("{route} column {declaration} record {properties:?}");
                let emulator = Emulator::new();
                seed_dataset_with_schema(
                    &emulator,
                    dataset,
                    &schema_declaring(route, &declaration),
                );
                let reply = emulator
                    .post(route, &metadata_body_carrying(route, properties.as_deref()))
                    .await;

                match case.outcome.message(&column) {
                    None => {
                        assert_accepted(&label, &reply);
                        assert_eq!(
                            emulator.stored_records(dataset, kind).len(),
                            1,
                            "case {label:?}: a record that fits the column is stored, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                    Some(expected) => {
                        assert_refused(&label, &reply, 400, "InvalidInputException");
                        assert_eq!(
                            refusal_message(&reply),
                            expected,
                            "case {label:?}: expected the message {expected:?}, got {:?}",
                            reply.body
                        );
                        assert!(
                            emulator.stored_records(dataset, kind).is_empty(),
                            "case {label:?}: a refused batch stores nothing, got {:?}",
                            emulator.stored_records(dataset, kind)
                        );
                    }
                }
            }
        }
    }
}

/// One row of the identifier-column table: the Avro `type` the record's OWN identifier
/// column is declared with, what the record's `properties` write for that column (`{key}`
/// stands for the identifier member's camel-case name and `{field}` for the upper-snake
/// spelling a schema declares), and the answer the rule requires.
pub(super) struct IdentifierColumnCase {
    pub(super) declared_type: &'static str,
    /// The record's `properties`, or `None` for a record carrying no `properties` member.
    pub(super) properties: Option<&'static str>,
    pub(super) outcome: ColumnOutcome,
}

/// The rows, spanning both rules asked of that one column: the forms an unset column takes
/// (an omitted key, an explicit `null`, an empty map), which the exemption admits whatever
/// the declared type is; and the JSON type of a value the record DOES write for it, which
/// the exemption does not touch — spanning the declared type (a string type, an integer
/// type, a union with `"null"`) and the spelling the key is written in. A record carrying
/// no `properties` member at all is not a row: it is refused for the record before any
/// column is consulted
/// ([`a_record_with_no_properties_is_refused_before_the_schema_is_consulted`]).
pub(super) const IDENTIFIER_COLUMN_CASES: &[IdentifierColumnCase] = &[
    // The exemption: the service fills this column from the record's own member, so the
    // properties map is never asked for it.
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":null}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some("{}"),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{field}":null}"#),
        outcome: ColumnOutcome::Accepted,
    },
    // Its bound: a value the record does write for the column is a value OF that column,
    // so the type rule is asked of it like any other.
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":"other"}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#""string""#,
        properties: Some(r#"{"{field}":true}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":1700000000}"#),
        outcome: ColumnOutcome::Accepted,
    },
    IdentifierColumnCase {
        declared_type: r#""long""#,
        properties: Some(r#"{"{key}":"other"}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
    IdentifierColumnCase {
        declared_type: r#"["null","string"]"#,
        properties: Some(r#"{"{key}":7}"#),
        outcome: ColumnOutcome::TypeMismatch,
    },
];

/// The ONE column a metadata record states outside its properties map — the column its own
/// identifier member names — is exempt from the required-value rule only: leaving it out of
/// the properties map is not leaving it unset, but a value the record does write for it is
/// a value of that column and is type-checked like any other, so a JSON type the column's
/// declared Avro type does not hold is `InvalidInputException` (400) and stores nothing.
#[tokio::test]
pub(super) async fn the_exempt_identifier_column_is_still_type_checked_against_a_value_the_record_sends() {
    for route in METADATA_ROUTES {
        let (dataset, kind) = metadata_target(route);
        let member = kind.record_id_member();
        let field = field_name(member);
        let column = field.replace('_', "").to_lowercase();
        for case in IDENTIFIER_COLUMN_CASES {
            let declaration = format!(r#"{{"name":"{field}","type":{}}}"#, case.declared_type);
            let properties = case.properties.map(|properties| {
                properties.replace("{key}", member).replace("{field}", &field)
            });
            let label = format!("{route} column {declaration} record {properties:?}");
            let emulator = Emulator::new();
            seed_dataset_with_schema(&emulator, dataset, &schema_of_one_column(route, &declaration));
            let reply = emulator
                .post(route, &metadata_body_carrying(route, properties.as_deref()))
                .await;

            match case.outcome.message(&column) {
                None => {
                    assert_accepted(&label, &reply);
                    assert_eq!(
                        emulator.stored_records(dataset, kind).len(),
                        1,
                        "case {label:?}: a record that fits the column is stored, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
                Some(expected) => {
                    assert_refused(&label, &reply, 400, "InvalidInputException");
                    assert_eq!(
                        refusal_message(&reply),
                        expected,
                        "case {label:?}: expected the message {expected:?}, got {:?}",
                        reply.body
                    );
                    assert!(
                        emulator.stored_records(dataset, kind).is_empty(),
                        "case {label:?}: a refused batch stores nothing, got {:?}",
                        emulator.stored_records(dataset, kind)
                    );
                }
            }
        }
    }
}
