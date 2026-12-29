// SPDX-License-Identifier: CC0-1.0

//! The CEILINGS the Amazon SimpleDB 2009-04-15 API holds a request to, and the refusals
//! it publishes for them.
//!
//! RULE: a request of that API that would take the store PAST one of the ceilings this
//! surface enforces is refused with the HTTP status, the error code and the sentence that
//! API publishes for that ceiling, and leaves the store exactly as it was; a request that
//! lands ON the ceiling is served. The five codes below are the ceilings — the account's
//! domain quota, the attributes one call may submit, the attribute names one read may ask
//! for, the pairs one item may hold and the bytes one domain may hold — and they are the
//! refusals the request-shape table of `tests/all/simpledb_query_api.rs` does not reach:
//! that table is about a request that is wrong on its face, while every row here is a
//! well-formed request refused for the state it would leave behind.
//!
//! Each row drives the rule through the real wire path, and the rows differ along what
//! the rule generalises over: WHICH ceiling (five of them), which action reaches it
//! (`CreateDomain`, `PutAttributes`, `DeleteAttributes`, `GetAttributes`), which side of
//! the bound the request lands on (exactly on it, one past it), and the status the refusal
//! carries (409 for a ceiling on the state, 400 for one on the call).

use std::collections::BTreeSet;
use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::{
    MAX_DOMAINS, MAX_DOMAIN_BYTES, MAX_ITEM_ATTRIBUTES, MAX_SUBMITTED_ATTRIBUTES, MAX_TEXT_BYTES,
};
use service_com_amazonaws_simpledbv2_simpledbv2::state::ComAmazonawsSimpledbv2Simpledbv2State;

use crate::domain_export_lifecycle::{declare_domains, emulator_over};
use crate::simpledb_query_api::{create_domain, get_attributes, query, served, text_of};

/// The domain every row below is about.
const DOMAIN: &str = "ceiling-domain";

/// The item the attribute rows write to and read back.
const ITEM: &str = "item-1";

/// How many bytes one generated attribute name carries (`a000`), which is what the byte
/// arithmetic of [`write_occupying`] counts for each pair's name.
const NAME_BYTES: usize = 4;

/// The store a row's call is made against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fixture {
    /// One empty domain, and nothing else.
    EmptyDomain,
    /// The account holds every domain the registry admits, [`DOMAIN`] among them.
    FullRegistry,
    /// The account holds one domain fewer than the registry admits.
    RegistryOneShort,
    /// One domain whose [`ITEM`] already holds the most pairs an item may hold.
    FullItem,
}

/// What the API must answer a row's call with.
#[derive(Debug)]
enum Answer {
    /// The call lands on the ceiling rather than past it, and is served.
    Served,
    /// The call is refused with this status, code and sentence, and writes nothing.
    Refused {
        status: u16,
        code: &'static str,
        message: &'static str,
    },
}

/// One row: the case it observes, the store it is made against, the action it calls, the
/// parameters it carries beyond `Action` and `Version`, and what must come back.
struct Row {
    case: &'static str,
    fixture: Fixture,
    action: &'static str,
    parameters: Vec<(String, String)>,
    answer: Answer,
}

/// The generated name of the attribute at `index` — fixed at [`NAME_BYTES`] bytes, so the
/// byte arithmetic below is exact.
fn attribute_name(index: usize) -> String {
    format!("a{index:03}")
}

/// `Attribute.N.Name`/`Attribute.N.Value` for `count` DISTINCT pairs, each value one
/// byte long: the parameters of a call that submits `count` attributes.
fn submitted_attributes(count: usize) -> Vec<(String, String)> {
    let pairs: Vec<(String, String)> = (0..count)
        .map(|index| (attribute_name(index), "v".to_string()))
        .collect();
    indexed_pairs(&pairs)
}

/// `AttributeName.N` for `count` distinct names: the parameters of a read asking for
/// `count` attribute names.
fn requested_names(count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| (format!("AttributeName.{index}"), attribute_name(index)))
        .collect()
}

/// The `Attribute.N` parameters carrying `pairs`, in the order they are given.
fn indexed_pairs(pairs: &[(String, String)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .enumerate()
        .flat_map(|(index, (name, value))| {
            [
                (format!("Attribute.{index}.Name"), name.clone()),
                (format!("Attribute.{index}.Value"), value.clone()),
            ]
        })
        .collect()
}

/// The `Attribute.N` parameters of a write that leaves [`ITEM`] occupying exactly `bytes`
/// bytes of its domain, as the byte ceiling counts them: the item's own name, plus the
/// name and the value of every pair it holds.
///
/// The pairs are as wide as this API admits (a [`MAX_TEXT_BYTES`] value) until the last
/// one, whose name and value are sized to land on `bytes` exactly — so the two rows that
/// bracket the ceiling differ by the one byte that crosses it and by nothing else.
fn write_occupying(bytes: usize) -> Vec<(String, String)> {
    let budget = bytes - ITEM.len();
    let widest = NAME_BYTES + MAX_TEXT_BYTES;
    let mut full = budget / widest;
    let mut tail = budget - full * widest;
    // A tail of fewer than two bytes cannot be a pair (a name and a value are a byte each
    // at least), so one widest pair goes back into it.
    if tail < 2 {
        full -= 1;
        tail += widest;
    }
    let value_bytes = MAX_TEXT_BYTES.min(tail - 1);
    let name_bytes = tail - value_bytes;
    assert!(
        name_bytes <= MAX_TEXT_BYTES && full < MAX_SUBMITTED_ATTRIBUTES,
        "case a write occupying {bytes} bytes: the write must be one this API admits, got \
         a {name_bytes}-byte name over {} pairs",
        full + 1
    );
    let mut pairs: Vec<(String, String)> = (0..full)
        .map(|index| (attribute_name(index), "v".repeat(MAX_TEXT_BYTES)))
        .collect();
    // The tail's name is drawn from outside the generated alphabet, so it is a pair of its
    // own however long it has to be.
    pairs.push(("z".repeat(name_bytes), "v".repeat(value_bytes)));
    indexed_pairs(&pairs)
}

/// The store a row is made against, and the router over it.
///
/// A domain reaches the registry in bulk through the same in-process seam an operator's
/// declaration uses, so standing up a full registry costs no wire calls; [`DOMAIN`] itself
/// is created over the wire, as is the write that fills an item.
async fn stand_up(fixture: Fixture) -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let filler_count = match fixture {
        Fixture::EmptyDomain | Fixture::FullItem => 0,
        // `DOMAIN` itself is created below, so the fillers are one short of the count the
        // fixture names.
        Fixture::FullRegistry => MAX_DOMAINS - 1,
        Fixture::RegistryOneShort => MAX_DOMAINS - 2,
    };
    let fillers: Vec<String> = (0..filler_count)
        .map(|index| format!("filler-{index:03}"))
        .collect();
    declare_domains(
        &engine,
        &fillers.iter().map(String::as_str).collect::<Vec<&str>>(),
    );
    let router = emulator_over(Arc::clone(&engine));
    create_domain(&router, DOMAIN).await;
    if fixture == Fixture::FullItem {
        let filling = submitted_attributes(MAX_ITEM_ATTRIBUTES);
        let mut parameters: Vec<(&str, &str)> =
            vec![("DomainName", DOMAIN), ("ItemName", ITEM)];
        parameters.extend(
            filling
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        served(&router, "PutAttributes", &parameters).await;
    }
    (engine, router)
}

/// How many domains the account holds, read off the store rather than paged over the
/// wire, so a count past one `ListDomains` page is still one observation.
fn domain_count(engine: &Arc<engine::InMemoryEngine>) -> usize {
    engine
        .state::<ComAmazonawsSimpledbv2Simpledbv2State>()
        .lock()
        .domain_count()
}

/// The attribute pairs a row's own parameters submit, read back out of them by the same
/// `Attribute.N.Name`/`Attribute.N.Value` grouping the wire reads them by — so what a
/// served write must leave behind is derived from the request rather than restated.
fn pairs_submitted_by(parameters: &[(String, String)]) -> BTreeSet<(String, String)> {
    let member_of = |index: usize, member: &str| {
        parameters
            .iter()
            .find(|(name, _)| *name == format!("Attribute.{index}.{member}"))
            .map(|(_, value)| value.clone())
    };
    (0..parameters.len())
        .filter_map(|index| Some((member_of(index, "Name")?, member_of(index, "Value")?)))
        .collect()
}

/// The parameters of a write/read about [`ITEM`] of [`DOMAIN`], plus `extra`.
fn about_the_item(extra: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut parameters = vec![
        ("DomainName".to_string(), DOMAIN.to_string()),
        ("ItemName".to_string(), ITEM.to_string()),
    ];
    parameters.extend(extra);
    parameters
}

#[tokio::test]
async fn every_published_ceiling_answers_its_own_code_and_sentence() {
    let rows: Vec<Row> = vec![
        Row {
            case: "a NEW domain name while the account already holds the most domains the \
                   registry admits",
            fixture: Fixture::FullRegistry,
            action: "CreateDomain",
            parameters: vec![("DomainName".to_string(), "one-domain-too-many".to_string())],
            answer: Answer::Refused {
                status: 409,
                code: "NumberDomainsExceeded",
                message: "Number of domains limit exceeded.",
            },
        },
        Row {
            case: "a domain name the account ALREADY holds while the registry is full: a \
                   repeat creates nothing, so it is past no quota",
            fixture: Fixture::FullRegistry,
            action: "CreateDomain",
            parameters: vec![("DomainName".to_string(), DOMAIN.to_string())],
            answer: Answer::Served,
        },
        Row {
            case: "a new domain name while the account holds one domain fewer than the \
                   registry admits",
            fixture: Fixture::RegistryOneShort,
            action: "CreateDomain",
            parameters: vec![("DomainName".to_string(), "the-last-domain".to_string())],
            answer: Answer::Served,
        },
        Row {
            case: "a write submitting exactly as many attributes as one call admits",
            fixture: Fixture::EmptyDomain,
            action: "PutAttributes",
            parameters: about_the_item(submitted_attributes(MAX_SUBMITTED_ATTRIBUTES)),
            answer: Answer::Served,
        },
        Row {
            case: "a write submitting one attribute more than one call admits",
            fixture: Fixture::EmptyDomain,
            action: "PutAttributes",
            parameters: about_the_item(submitted_attributes(MAX_SUBMITTED_ATTRIBUTES + 1)),
            answer: Answer::Refused {
                status: 409,
                code: "NumberSubmittedAttributesExceeded",
                message: "Too many attributes in a single call.",
            },
        },
        Row {
            case: "a delete naming one attribute more than one call admits",
            fixture: Fixture::EmptyDomain,
            action: "DeleteAttributes",
            parameters: about_the_item(submitted_attributes(MAX_SUBMITTED_ATTRIBUTES + 1)),
            answer: Answer::Refused {
                status: 409,
                code: "NumberSubmittedAttributesExceeded",
                message: "Too many attributes in a single call.",
            },
        },
        Row {
            case: "a read asking for exactly as many attribute names as one call admits",
            fixture: Fixture::EmptyDomain,
            action: "GetAttributes",
            parameters: about_the_item(requested_names(MAX_SUBMITTED_ATTRIBUTES)),
            answer: Answer::Served,
        },
        Row {
            case: "a read asking for one attribute name more than one call admits",
            fixture: Fixture::EmptyDomain,
            action: "GetAttributes",
            parameters: about_the_item(requested_names(MAX_SUBMITTED_ATTRIBUTES + 1)),
            answer: Answer::Refused {
                status: 400,
                code: "TooManyRequestedAttributes",
                message: "Too many attributes requested.",
            },
        },
        Row {
            case: "a write that would leave the item one pair past the most an item holds",
            fixture: Fixture::FullItem,
            action: "PutAttributes",
            parameters: about_the_item(indexed_pairs(&[(
                "one-pair-too-many".to_string(),
                "v".to_string(),
            )])),
            answer: Answer::Refused {
                status: 409,
                code: "NumberItemAttributesExceeded",
                message: "Too many attributes in this item.",
            },
        },
        Row {
            case: "a write of a pair the full item already holds: it leaves the item at the \
                   ceiling rather than past it",
            fixture: Fixture::FullItem,
            action: "PutAttributes",
            parameters: about_the_item(indexed_pairs(&[(attribute_name(0), "v".to_string())])),
            answer: Answer::Served,
        },
        Row {
            case: "a write that leaves the domain holding exactly as many bytes as it may",
            fixture: Fixture::EmptyDomain,
            action: "PutAttributes",
            parameters: about_the_item(write_occupying(MAX_DOMAIN_BYTES)),
            answer: Answer::Served,
        },
        Row {
            case: "a write that leaves the domain one byte past the bytes it may hold",
            fixture: Fixture::EmptyDomain,
            action: "PutAttributes",
            parameters: about_the_item(write_occupying(MAX_DOMAIN_BYTES + 1)),
            answer: Answer::Refused {
                status: 409,
                code: "NumberDomainBytesExceeded",
                message: "Too many bytes in this domain.",
            },
        },
    ];

    for row in &rows {
        let case = row.case;
        let (engine, router) = stand_up(row.fixture).await;
        let domains_before = domain_count(&engine);
        let held_before = get_attributes(&router, DOMAIN, ITEM).await;

        let mut parameters: Vec<(&str, &str)> =
            vec![("Action", row.action), ("Version", API_VERSION)];
        parameters.extend(
            row.parameters
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        );
        let (status, body) = query(&router, &parameters).await;

        match row.answer {
            Answer::Served => {
                assert_eq!(
                    status, 200,
                    "case {case}: a call that lands ON the ceiling must be served, got \
                     {status} with {body}"
                );
                // A served call is read back through the API, so the row proves the state
                // the call was admitted for rather than only its status.
                match row.action {
                    "CreateDomain" => {
                        let created = row
                            .parameters
                            .iter()
                            .find(|(name, _)| name == "DomainName")
                            .map(|(_, value)| value.as_str())
                            .unwrap_or_default();
                        let expected = if created == DOMAIN {
                            domains_before
                        } else {
                            domains_before + 1
                        };
                        let counted = domain_count(&engine);
                        assert_eq!(
                            counted, expected,
                            "case {case}: expected the account to hold {expected} domains \
                             afterwards, got {counted}"
                        );
                    }
                    "PutAttributes" => {
                        // No row replaces, so a served write leaves what the item held
                        // plus what it submitted.
                        let expected: BTreeSet<(String, String)> = held_before
                            .iter()
                            .cloned()
                            .chain(pairs_submitted_by(&row.parameters))
                            .collect();
                        let held_after: BTreeSet<(String, String)> =
                            get_attributes(&router, DOMAIN, ITEM).await.into_iter().collect();
                        let missing = expected.difference(&held_after).count();
                        let unexpected = held_after.difference(&expected).count();
                        assert!(
                            missing == 0 && unexpected == 0,
                            "case {case}: the item must hold exactly the {} pairs the write \
                             left, got {} of them with {missing} missing and {unexpected} \
                             unexpected",
                            expected.len(),
                            held_after.len()
                        );
                    }
                    _ => {
                        let held_after = get_attributes(&router, DOMAIN, ITEM).await;
                        assert_eq!(
                            held_after.len(),
                            held_before.len(),
                            "case {case}: a served read must change nothing, expected {} \
                             pairs afterwards, got {}",
                            held_before.len(),
                            held_after.len()
                        );
                    }
                }
            }
            Answer::Refused {
                status: expected_status,
                code: expected_code,
                message: expected_message,
            } => {
                let code = text_of(&body, "Code").unwrap_or_default();
                let message = text_of(&body, "Message").unwrap_or_default();
                assert_eq!(
                    (status, code.as_str(), message.as_str()),
                    (expected_status, expected_code, expected_message),
                    "case {case}: expected ({expected_status}, {expected_code}, \
                     {expected_message:?}), got ({status}, {code}, {message:?})"
                );
                assert_eq!(
                    domain_count(&engine),
                    domains_before,
                    "case {case}: a refused call must create no domain"
                );
                let held_after = get_attributes(&router, DOMAIN, ITEM).await;
                assert_eq!(
                    held_after.len(),
                    held_before.len(),
                    "case {case}: a refused call must leave the item as it was, expected \
                     {} pairs, got {}",
                    held_before.len(),
                    held_after.len()
                );
            }
        }
    }
}
