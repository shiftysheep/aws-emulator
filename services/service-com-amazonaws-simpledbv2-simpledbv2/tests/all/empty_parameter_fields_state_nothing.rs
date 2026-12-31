// SPDX-License-Identifier: CC0-1.0

//! A parameter of the Amazon SimpleDB 2009-04-15 wire that is PRESENT but carries NO
//! CHARACTERS.
//!
//! RULE: on that wire a parameter a request carries with no characters — empty, or nothing
//! but blanks — states nothing, so every reader that asks WHETHER the request stated a
//! parameter reads such a field exactly as one the request did not carry: an empty
//! `Expected.N.Exists` states no boolean, an empty `Expected.N.Value` states no expected
//! value, an empty `Expected.N.Name` names no attribute, an empty `MaxNumberOfDomains`
//! asks for no page size, an empty `NextToken` names no position and an empty `Version`
//! names no version. A field that DOES carry characters is still judged on them, trimmed —
//! and a parameter whose characters are the DATA the call carries (the pairs a write
//! submits, the value a condition compares) keeps those characters exactly as they
//! arrived.
//!
//! Why it matters: a request that leaves `Expected.N.Exists` blank has not said the
//! attribute must be absent, so holding its write to an absence it never stated — or
//! refusing it with a sentence asserting it specified `Exists=false` — answers a call the
//! caller did not make. What such a request is owed is the refusal this API publishes for a
//! condition that states no value (`IncompleteExpectedExpression`), which is the same
//! answer a request leaving the parameter out altogether gets.
//!
//! The rows span what the rule generalises over: each parameter the rule reaches, both
//! actions on either side of the condition reader, each way a field can carry no
//! characters (empty, blanks only), the index the group arrived under, the same parameter
//! carrying characters — right, wrong, and padded with blanks — and the parameter left out
//! altogether, which is the reading an empty one has to agree with.
//!
//! Every case drives the real wire path: the production `MultiServiceRouter` and this
//! API's own request-claiming seam, so what is asserted is what a SimpleDB client
//! observes.

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::MAX_LIST_DOMAINS;

use crate::domain_export_lifecycle::emulator;
use crate::simpledb_query_api::{
    create_domain, get_attributes, put_attribute, query, text_of, texts_of,
};

/// The domain the condition rows work on.
const CONDITION_DOMAIN: &str = "states-nothing-domain";

/// The pairs every condition row's item is seeded with: one plain value, and one whose own
/// characters are blanks at each end — the value a condition has to compare as it arrived.
const SEED: [(&str, &str); 2] = [("colour", "blue"), ("note", " spaced ")];

/// The sentences this API publishes for the refusals these rows expect.
const INCOMPLETE: &str =
    "If Expected.Exists=true or unspecified, then Expected.Value has to be specified";
const EXISTS_AND_VALUE: &str = "Expected.Exists=false and Expected.Value cannot be specified \
                                together";

/// What a row expects of the answer.
enum Answer {
    /// The call is served, so the write or delete it carries took effect.
    Served,
    /// The call is refused with this status, code and sentence, and the item is left
    /// exactly as it was.
    Refused {
        status: u16,
        code: &'static str,
        message: String,
    },
}

/// One condition row: the clause it observes, the action it drives, the `Expected`
/// parameters it carries beyond the action's own, and what must come back.
struct Row {
    case: &'static str,
    action: &'static str,
    conditions: Vec<(&'static str, &'static str)>,
    answer: Answer,
}

/// The refusal a condition stating no expected value is owed.
fn incomplete() -> Answer {
    Answer::Refused {
        status: 400,
        code: "IncompleteExpectedExpression",
        message: INCOMPLETE.to_string(),
    }
}

/// The refusal a condition naming no attribute is owed, under the index it arrived at.
fn missing_name(index: u32) -> Answer {
    Answer::Refused {
        status: 400,
        code: "MissingParameter",
        message: format!("The request must contain the parameter Expected.{index}.Name"),
    }
}

/// The rows: every way a condition's members can carry no characters, beside the readings
/// they have to agree with.
fn condition_rows() -> Vec<Row> {
    vec![
        Row {
            case: "an Exists carrying no characters, with no value stated",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Exists", "")],
            answer: incomplete(),
        },
        Row {
            case: "an Exists carrying nothing but blanks, with no value stated",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Exists", "   ")],
            answer: incomplete(),
        },
        Row {
            case: "no Exists at all and no value stated, the reading an empty one agrees \
                   with",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour")],
            answer: incomplete(),
        },
        Row {
            case: "an Exists stating true with no value, which the same sentence refuses",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Exists", "true")],
            answer: incomplete(),
        },
        Row {
            case: "an Exists carrying no characters beside the value the item holds: a \
                   well-formed value condition",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", "blue"),
                ("Expected.0.Exists", ""),
            ],
            answer: Answer::Served,
        },
        Row {
            case: "an Exists carrying nothing but blanks beside the value the item holds",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", "blue"),
                ("Expected.0.Exists", " "),
            ],
            answer: Answer::Served,
        },
        Row {
            case: "an Exists carrying no characters beside a value the item does not hold: \
                   the value condition is judged",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", "red"),
                ("Expected.0.Exists", ""),
            ],
            answer: Answer::Refused {
                status: 409,
                code: "ConditionalCheckFailed",
                message: "Conditional check failed. Attribute (colour) value is (blue) but was \
                          expected (red)"
                    .to_string(),
            },
        },
        Row {
            case: "an Exists stating false beside a value, which this API refuses for the \
                   combination the caller did state",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", "blue"),
                ("Expected.0.Exists", "false"),
            ],
            answer: Answer::Refused {
                status: 400,
                code: "ExistsAndExpectedValue",
                message: EXISTS_AND_VALUE.to_string(),
            },
        },
        Row {
            case: "a value carrying no characters and nothing else stated",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Value", "")],
            answer: incomplete(),
        },
        Row {
            case: "a value carrying nothing but blanks and nothing else stated",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Value", "  ")],
            answer: incomplete(),
        },
        Row {
            case: "a value carrying no characters beside an Exists stating false, on an \
                   attribute the item does not hold",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "weight"),
                ("Expected.0.Value", ""),
                ("Expected.0.Exists", "false"),
            ],
            answer: Answer::Served,
        },
        Row {
            case: "a value carrying no characters beside an Exists stating false, on an \
                   attribute the item does hold",
            action: "PutAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", ""),
                ("Expected.0.Exists", "false"),
            ],
            answer: Answer::Refused {
                status: 409,
                code: "ConditionalCheckFailed",
                message: "Conditional check failed. Attribute (colour) value exists.".to_string(),
            },
        },
        Row {
            case: "a value carrying blanks at each end, the characters the item's own value \
                   holds: a stated value is compared as it arrived",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "note"), ("Expected.0.Value", " spaced ")],
            answer: Answer::Served,
        },
        Row {
            case: "a value carrying the same characters trimmed, which the item does not \
                   hold",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", "note"), ("Expected.0.Value", "spaced")],
            answer: Answer::Refused {
                status: 409,
                code: "ConditionalCheckFailed",
                message: "Conditional check failed. Attribute (note) value is ( spaced ) but was \
                          expected (spaced)"
                    .to_string(),
            },
        },
        Row {
            case: "a Name carrying no characters beside a value",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", ""), ("Expected.0.Value", "blue")],
            answer: missing_name(0),
        },
        Row {
            case: "a Name carrying nothing but blanks beside an Exists stating false",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Name", " "), ("Expected.0.Exists", "false")],
            answer: missing_name(0),
        },
        Row {
            case: "no Name at all beside a value, the reading an empty one agrees with",
            action: "PutAttributes",
            conditions: vec![("Expected.0.Value", "blue")],
            answer: missing_name(0),
        },
        Row {
            case: "a Name carrying no characters under a high index, which the refusal names",
            action: "PutAttributes",
            conditions: vec![("Expected.7.Name", ""), ("Expected.7.Value", "blue")],
            answer: missing_name(7),
        },
        Row {
            case: "a condition at a high index whose Exists carries no characters",
            action: "PutAttributes",
            conditions: vec![("Expected.7.Name", "colour"), ("Expected.7.Exists", "")],
            answer: incomplete(),
        },
        Row {
            case: "a delete whose Exists carries no characters, with no value stated",
            action: "DeleteAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Exists", "")],
            answer: incomplete(),
        },
        Row {
            case: "a delete whose value carries no characters and nothing else stated",
            action: "DeleteAttributes",
            conditions: vec![("Expected.0.Name", "colour"), ("Expected.0.Value", "")],
            answer: incomplete(),
        },
        Row {
            case: "a delete whose Exists carries no characters beside the value the item \
                   holds",
            action: "DeleteAttributes",
            conditions: vec![
                ("Expected.0.Name", "colour"),
                ("Expected.0.Value", "blue"),
                ("Expected.0.Exists", ""),
            ],
            answer: Answer::Served,
        },
        Row {
            case: "a delete whose Name carries no characters",
            action: "DeleteAttributes",
            conditions: vec![("Expected.0.Name", ""), ("Expected.0.Value", "blue")],
            answer: missing_name(0),
        },
    ]
}

/// The pairs an item holds, owned, so a row can compare against what the read-back
/// reports.
fn owned(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect()
}

#[tokio::test]
async fn a_condition_member_carrying_no_characters_states_nothing() {
    let router = emulator();
    create_domain(&router, CONDITION_DOMAIN).await;

    for (position, row) in condition_rows().iter().enumerate() {
        let item = format!("item-{position}");
        for (name, value) in SEED {
            put_attribute(&router, CONDITION_DOMAIN, &item, name, value, false).await;
        }

        // `PutAttributes` writes one pair and `DeleteAttributes` deletes one of the seeded
        // attributes, so a served row is observable in what the item holds afterwards.
        let mut parameters: Vec<(&str, &str)> = vec![
            ("Action", row.action),
            ("Version", API_VERSION),
            ("DomainName", CONDITION_DOMAIN),
            ("ItemName", item.as_str()),
        ];
        if row.action == "PutAttributes" {
            parameters.push(("Attribute.0.Name", "weight"));
            parameters.push(("Attribute.0.Value", "heavy"));
        } else {
            parameters.push(("Attribute.0.Name", "note"));
        }
        parameters.extend(row.conditions.iter().copied());

        let (status, body) = query(&router, &parameters).await;
        let case = row.case;
        let held = get_attributes(&router, CONDITION_DOMAIN, &item).await;
        match &row.answer {
            Answer::Served => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                let expected = match row.action {
                    "PutAttributes" => owned(&[
                        ("colour", "blue"),
                        ("note", " spaced "),
                        ("weight", "heavy"),
                    ]),
                    _ => owned(&[("colour", "blue")]),
                };
                assert_eq!(
                    held, expected,
                    "case {case}: expected the item to hold {expected:?} afterwards, got \
                     {held:?}"
                );
            }
            Answer::Refused {
                status: expected_status,
                code,
                message,
            } => {
                let answered_code = text_of(&body, "Code").unwrap_or_default();
                let answered_message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    (status, answered_code.as_str(), answered_message.as_str()),
                    (*expected_status, *code, message.as_str()),
                    "case {case}: expected ({expected_status}, {code}, {message:?}), got \
                     ({status}, {answered_code}, {answered_message:?})"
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

/// The domains the paging rows read back, in the order this API reports them.
const LISTED_DOMAINS: [&str; 3] = ["alpha-domain", "beta-domain", "gamma-domain"];

/// One paging row: the clause it observes, the parameters it carries beyond
/// `Action=ListDomains`, and the names it must report — or the refusal it earns.
struct PageRow {
    case: &'static str,
    parameters: Vec<(&'static str, &'static str)>,
    listed: Option<Vec<&'static str>>,
    refusal: Option<(u16, &'static str, String)>,
}

/// A row that must be served, reporting `listed`.
fn lists(
    case: &'static str,
    parameters: Vec<(&'static str, &'static str)>,
    listed: Vec<&'static str>,
) -> PageRow {
    PageRow {
        case,
        parameters,
        listed: Some(listed),
        refusal: None,
    }
}

/// A row that must be refused with this status, code and sentence.
fn page_refused(
    case: &'static str,
    parameters: Vec<(&'static str, &'static str)>,
    status: u16,
    code: &'static str,
    message: String,
) -> PageRow {
    PageRow {
        case,
        parameters,
        listed: None,
        refusal: Some((status, code, message)),
    }
}

#[tokio::test]
async fn a_page_parameter_carrying_no_characters_states_nothing() {
    let router = emulator();
    for domain in LISTED_DOMAINS {
        create_domain(&router, domain).await;
    }
    let all: Vec<&str> = LISTED_DOMAINS.to_vec();
    let page_rule = format!("MaxNumberOfDomains must be between 1 and {MAX_LIST_DOMAINS}.");

    let rows = vec![
        lists(
            "a page size carrying no characters asks for none, so the default page is served",
            vec![("MaxNumberOfDomains", "")],
            all.clone(),
        ),
        lists(
            "a page size carrying nothing but blanks asks for none",
            vec![("MaxNumberOfDomains", "   ")],
            all.clone(),
        ),
        lists(
            "no page size at all, the reading an empty one agrees with",
            vec![],
            all.clone(),
        ),
        lists(
            "a page size the request does state",
            vec![("MaxNumberOfDomains", "2")],
            vec![LISTED_DOMAINS[0], LISTED_DOMAINS[1]],
        ),
        lists(
            "a page size the request states padded with blanks, judged on the characters it \
             carries",
            vec![("MaxNumberOfDomains", " 2 ")],
            vec![LISTED_DOMAINS[0], LISTED_DOMAINS[1]],
        ),
        page_refused(
            "a page size below the published minimum, which the request did state",
            vec![("MaxNumberOfDomains", "0")],
            400,
            "InvalidParameterValue",
            format!("Value (\"0\") for parameter MaxNumberOfDomains is invalid. {page_rule}"),
        ),
        lists(
            "a continuation token carrying no characters names no position, so the first \
             page is served",
            vec![("NextToken", "")],
            all.clone(),
        ),
        lists(
            "a continuation token carrying nothing but blanks names no position",
            vec![("NextToken", " ")],
            all.clone(),
        ),
        page_refused(
            "a continuation token this store did not issue, which the request did state",
            vec![("NextToken", "6e6f742d612d746f6b656e")],
            400,
            "InvalidNextToken",
            "The specified next token is not valid.".to_string(),
        ),
    ];

    for row in &rows {
        let mut parameters: Vec<(&str, &str)> =
            vec![("Action", "ListDomains"), ("Version", API_VERSION)];
        parameters.extend(row.parameters.iter().copied());
        let (status, body) = query(&router, &parameters).await;
        let case = row.case;
        match (&row.listed, &row.refusal) {
            (Some(listed), _) => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                let names = texts_of(&body, "DomainName");
                assert_eq!(
                    names,
                    owned_names(listed),
                    "case {case}: expected the page {listed:?}, got {names:?}"
                );
            }
            (None, Some((expected_status, code, message))) => {
                let answered_code = text_of(&body, "Code").unwrap_or_default();
                let answered_message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    (status, answered_code.as_str(), answered_message.as_str()),
                    (*expected_status, *code, message.as_str()),
                    "case {case}: expected ({expected_status}, {code}, {message:?}), got \
                     ({status}, {answered_code}, {answered_message:?})"
                );
            }
            (None, None) => unreachable!("case {case}: every row states what must come back"),
        }
    }
}

/// The names a page row expects, owned.
fn owned_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

#[tokio::test]
async fn a_version_carrying_no_characters_states_no_version() {
    let router = emulator();

    // Each row creates a domain of its own, so what the read-back lists says exactly which
    // rows were served.
    let rows: Vec<(&str, &str, Option<&str>)> = vec![
        (
            "a version carrying no characters states none, so the request is served as this \
             API's own version",
            "",
            None,
        ),
        (
            "a version carrying nothing but blanks states none",
            "   ",
            None,
        ),
        (
            "the version this API publishes, padded with blanks",
            " 2009-04-15 ",
            None,
        ),
        ("the version this API publishes", API_VERSION, None),
        (
            "a version no Amazon SimpleDB API declares, which the request did state",
            "2007-11-07",
            Some("2007-11-07"),
        ),
        (
            "a version no Amazon SimpleDB API declares, padded with blanks: the refusal names \
             the version stated",
            " 2007-11-07 ",
            Some("2007-11-07"),
        ),
    ];

    let mut served: Vec<String> = Vec::new();
    for (position, (case, version, refused_as)) in rows.iter().enumerate() {
        let domain = format!("version-row-{position}");
        let (status, body) = query(
            &router,
            &[
                ("Action", "CreateDomain"),
                ("Version", version),
                ("DomainName", domain.as_str()),
            ],
        )
        .await;
        match refused_as {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected the call to be served with HTTP 200, got {status} \
                     with {body}"
                );
                served.push(domain);
            }
            Some(stated) => {
                let code = text_of(&body, "Code").unwrap_or_default();
                let message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (
                        400,
                        "NoSuchVersion",
                        format!("The requested version ({stated}) is not valid.").as_str()
                    ),
                    "case {case}: expected (400, NoSuchVersion, the sentence naming \
                     {stated:?}), got ({status}, {code}, {message:?})"
                );
            }
        }
    }

    let (status, body) = query(
        &router,
        &[("Action", "ListDomains"), ("Version", API_VERSION)],
    )
    .await;
    assert_eq!(
        status, 200,
        "reading the account's domains back must be served, got {status} with {body}"
    );
    let mut listed = texts_of(&body, "DomainName");
    listed.sort();
    served.sort();
    assert_eq!(
        listed, served,
        "case after every row: exactly the rows served above may have created their domain, \
         expected {served:?}, got {listed:?}"
    );
}
