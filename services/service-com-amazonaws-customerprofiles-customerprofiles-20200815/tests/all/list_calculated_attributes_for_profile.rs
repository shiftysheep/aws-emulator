// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `ListCalculatedAttributesForProfile`.
//!
//! The rule under test: the listing reports EVERY calculated attribute definition the domain
//! holds — the ones a caller created beside the ones the service provides in every domain —
//! each computed for the ONE profile the request names, through the same per-profile reading
//! the single-attribute read serves, in `CalculatedAttributeName` order and one page at a
//! time. A definition the domain no longer holds is listed by nothing, and a domain or a
//! profile the service does not hold is refused `ResourceNotFoundException` (404).
//!
//! The rule is asserted over a SET of inputs — every modelled `Statistic`, two profiles whose
//! objects differ, several page sizes including the modelled minimum, and ids the domain does
//! and does not hold — rather than for one recorded request. Every case goes through the real
//! router, so what is asserted is the wire behaviour a client sees. The HTTP plumbing is this
//! crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`, and the orders,
//! profiles and definitions the values are read from are the one fixture the batch suite
//! (`tests/all/calculated_attribute_values.rs`) already states, so the listing and the
//! single-profile reading cannot drift apart.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::standard_calculated_attribute_names;

use crate::calculated_attribute_values::{
    absent_profile_id, define_attribute, definition, domain_with_two_profiles, now_millis, order,
    timestamp_range, ACCOUNT_ONE, ACCOUNT_TWO, HOUR_MILLIS, OBJECT_TYPE,
};
use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::ingest;

/// Every value the modelled `Statistic` enum declares, as
/// `smithy_query(query="shape", shape="Statistic")` lists them. Each one is stored as a
/// definition of its own name, so one listing covers the whole aggregation surface.
const STATISTICS: [&str; 9] = [
    "FIRST_OCCURRENCE",
    "LAST_OCCURRENCE",
    "COUNT",
    "SUM",
    "MINIMUM",
    "MAXIMUM",
    "AVERAGE",
    "MAX_OCCURRENCE",
    "RECENT_OCCURRENCES",
];

/// A definition reading each order's own instant out of the object over no bounded period, so
/// what orders the aggregation is the instant an order was placed rather than when the domain
/// happened to see it.
fn timestamped_definition(statistic: &str) -> Value {
    let mut body = definition(statistic);
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    body
}

/// `ListCalculatedAttributesForProfile` over the wire, with any query string appended:
/// `GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes`.
async fn list_for_profile(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    query: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile/{profile_id}/calculated-attributes{query}"),
            None,
        )
        .await
}

/// `GetCalculatedAttributeForProfile` over the wire, the single-attribute reading the listing
/// must agree with:
/// `GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes/{CalculatedAttributeName}`.
async fn get_for_profile(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    name: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile/{profile_id}/calculated-attributes/{name}"),
            None,
        )
        .await
}

/// The `CalculatedAttributeName`s a listing reports, in the order it reported them.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("CalculatedAttributeName")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The item a listing reports for one definition, or `None` when it reports none for it.
fn listed_item(body: &Value, name: &str) -> Option<Value> {
    body.get("Items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|item| {
                    item.get("CalculatedAttributeName").and_then(Value::as_str) == Some(name)
                })
                .cloned()
        })
}

/// Ingest the orders every value case reads: three for the first profile, placed on three
/// different days and ingested in an order that is NOT their order in time, and one of the
/// second profile's own, placed between them. Answers the instant of the first profile's
/// newest order.
async fn ingest_orders(emulator: &Emulator, domain: &str) -> i64 {
    let base = now_millis();
    let newest = base - HOUR_MILLIS;
    for object in [
        order("o-2", ACCOUNT_ONE, json!(40), base - 25 * HOUR_MILLIS, "web"),
        order("o-3", ACCOUNT_ONE, json!(40), newest, "web"),
        order("o-1", ACCOUNT_ONE, json!(10), base - 49 * HOUR_MILLIS, "store"),
        order("p-1", ACCOUNT_TWO, json!(7.5), base - 25 * HOUR_MILLIS, "web"),
    ] {
        ingest(emulator, domain, OBJECT_TYPE, &object).await;
    }
    newest
}

/// Every definition the domain holds once the nine statistics are stored: those names beside
/// the ones the service provides in every domain, in `CalculatedAttributeName` order.
fn held_names() -> Vec<String> {
    let mut held: Vec<String> = STATISTICS.iter().map(|name| name.to_string()).collect();
    held.extend(
        standard_calculated_attribute_names()
            .into_iter()
            .map(str::to_string),
    );
    held.sort();
    held
}

/// RULE: one request lists every definition the domain holds, each carrying the value THAT
/// profile has for it — asserted over a table whose rows are the nine modelled statistics,
/// against one profile holding three orders and one holding a single order of its own, and
/// against what the single-attribute read answers for the very same definition.
#[tokio::test]
async fn every_held_definition_is_listed_with_that_profiles_own_value() {
    let emulator = Emulator::new();
    let domain = "listcadom";
    let (first, second) = domain_with_two_profiles(&emulator, domain).await;

    // (case, Statistic, the value the three-order profile must report, the value the
    // single-order profile must report)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        ("the objects covered are counted", "COUNT", "3", "1"),
        ("the attribute is totalled", "SUM", "90", "7.5"),
        ("the smallest value it takes", "MINIMUM", "10", "7.5"),
        ("the largest value it takes", "MAXIMUM", "40", "7.5"),
        ("the mean over the objects", "AVERAGE", "30", "7.5"),
        (
            "the attribute of the first object",
            "FIRST_OCCURRENCE",
            "10",
            "7.5",
        ),
        (
            "the attribute of the most recent object",
            "LAST_OCCURRENCE",
            "40",
            "7.5",
        ),
        (
            "the value it takes most often",
            "MAX_OCCURRENCE",
            "40",
            "7.5",
        ),
        (
            "each of the most recent values, most recent first",
            "RECENT_OCCURRENCES",
            r#"["40","40","10"]"#,
            r#"["7.5"]"#,
        ),
    ];

    // Every definition is created BEFORE the orders are ingested, so no case depends on the
    // historical data a definition did not ask for.
    for (_, statistic, _, _) in &rows {
        define_attribute(&emulator, domain, statistic, timestamped_definition(statistic)).await;
    }
    let newest = ingest_orders(&emulator, domain).await;

    // `MaxResults` is modelled range 1..100, so one page above the held count lists them all.
    let (status, listed) = list_for_profile(&emulator, domain, &first, "?max-results=100").await;
    assert_eq!(
        status, 200,
        "expected the listing to answer, got {status} {listed:?}"
    );
    assert_eq!(
        listed_names(&listed),
        held_names(),
        "expected every definition the domain holds, in name order, got {listed:?}"
    );

    let (status, second_listed) =
        list_for_profile(&emulator, domain, &second, "?max-results=100").await;
    assert_eq!(
        status, 200,
        "expected the second profile's listing to answer, got {status} {second_listed:?}"
    );

    for (case, statistic, expected_first, expected_second) in rows {
        let item = listed_item(&listed, statistic)
            .unwrap_or_else(|| panic!("case {case:?}: {statistic:?} is listed, got {listed:?}"));
        assert_eq!(
            (
                item.get("Value").and_then(Value::as_str),
                item.get("DisplayName").and_then(Value::as_str),
                item.get("IsDataPartial").and_then(Value::as_str),
                item.get("LastObjectTimestamp").and_then(Value::as_f64),
            ),
            (
                Some(expected_first),
                Some(statistic),
                Some("false"),
                Some((newest / 1000) as f64),
            ),
            "case {case:?}: expected the three-order profile's aggregate, the definition's \
             identity, a complete reading and the newest covered order's instant, got {item:?}"
        );

        // The listing is the same reading the single-attribute read serves, so the two agree
        // member for member.
        let (status, single) = get_for_profile(&emulator, domain, &first, statistic).await;
        assert_eq!(
            (status, Some(&single)),
            (200, Some(&item)),
            "case {case:?}: expected the listed item to match the single read, got {status}"
        );

        let second_item = listed_item(&second_listed, statistic).unwrap_or_else(|| {
            panic!("case {case:?}: {statistic:?} is listed, got {second_listed:?}")
        });
        assert_eq!(
            second_item.get("Value").and_then(Value::as_str),
            Some(expected_second),
            "case {case:?}: expected the single-order profile's own aggregate \
             {expected_second:?}, got {second_item:?}"
        );
    }
}

/// RULE: the listing is paginated — a page holds at most the requested number of definitions,
/// its token resumes at the next one, and walking the pages reports every definition the
/// domain holds exactly once, in name order.
#[tokio::test]
async fn the_listing_pages_through_every_definition_once() {
    let emulator = Emulator::new();
    let domain = "listcapagedom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;
    for statistic in STATISTICS {
        define_attribute(&emulator, domain, statistic, timestamped_definition(statistic)).await;
    }
    ingest_orders(&emulator, domain).await;

    let held = held_names();
    // `MaxResults` is modelled range 1..100, so the page sizes below include its minimum, a
    // size that divides the stored count exactly, one that does not, and its maximum.
    for page_size in [1usize, 3, 7, 100] {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let query = match &token {
                Some(cursor) => format!("?max-results={page_size}&next-token={cursor}"),
                None => format!("?max-results={page_size}"),
            };
            let (status, body) = list_for_profile(&emulator, domain, &first, &query).await;
            assert_eq!(
                status, 200,
                "case \"page size {page_size}\": expected 200, got {status} {body:?}"
            );
            let page = listed_names(&body);
            assert!(
                page.len() <= page_size,
                "case \"page size {page_size}\": a page must not exceed the requested size, \
                 got {page:?}"
            );
            seen.extend(page);
            pages += 1;
            assert!(
                pages <= held.len() + 1,
                "case \"page size {page_size}\": the cursor must terminate, got {seen:?}"
            );
            token = body
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, held,
            "case \"page size {page_size}\": expected every definition once, in name order, \
             got {seen:?}"
        );
    }
}

/// RULE (the same default rule, through the per-profile reader): `MaxResults` here is "The
/// maximum number of calculated attributes returned per page"
/// (`smithy_query(query="doc",shape="ListCalculatedAttributesForProfileRequest",member="MaxResults")`)
/// and documents no default, so a request that names none is answered every definition the
/// domain holds in ONE page, with no `NextToken` — including the nine the caller defined, which
/// sort after the service's own and which a default page size would have withheld.
#[tokio::test]
async fn a_listing_that_names_no_page_size_withholds_no_attribute() {
    let emulator = Emulator::new();
    let domain = "listcanopagesize";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;
    for statistic in STATISTICS {
        define_attribute(&emulator, domain, statistic, timestamped_definition(statistic)).await;
    }
    ingest_orders(&emulator, domain).await;

    let held = held_names();
    assert!(
        held.len() > 20,
        "case \"no page size\": the fixture must hold more definitions than a default page size \
         would have cut it at, got {}",
        held.len()
    );
    let (status, body) = list_for_profile(&emulator, domain, &first, "").await;
    assert_eq!(
        status, 200,
        "case \"no page size\": expected 200, got {status} {body:?}"
    );
    assert_eq!(
        listed_names(&body),
        held,
        "case \"no page size\": expected every definition the domain holds in one page, got \
         {body:?}"
    );
    assert!(
        body.get("NextToken").is_none_or(Value::is_null),
        "case \"no page size\": a page that withheld nothing hands back no NextToken, got {:?}",
        body.get("NextToken")
    );
}

/// RULE: a domain or a profile the service does not hold is refused with
/// `ResourceNotFoundException` (404) and the service's sentence for it, and a definition the
/// domain no longer holds is listed by nothing while the ones it still holds keep answering.
#[tokio::test]
async fn absent_domains_and_profiles_are_refused_and_deleted_definitions_are_not_listed() {
    let emulator = Emulator::new();
    let domain = "listcaabsentdom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;
    for name in ["Order_Count", "Deleted_Count"] {
        define_attribute(&emulator, domain, name, timestamped_definition("COUNT")).await;
    }
    ingest_orders(&emulator, domain).await;
    let absent = absent_profile_id();

    // (case, the domain addressed, the profile addressed, the sentence the refusal states)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a domain nothing created",
            "nosuchdom",
            first.as_str(),
            "Domain nosuchdom is not found".to_string(),
        ),
        (
            "an id the domain holds no profile for",
            domain,
            absent.as_str(),
            format!("Profile {absent} is not found"),
        ),
    ];
    for (case, addressed, profile_id, expected) in rows {
        let (status, refusal) = list_for_profile(&emulator, addressed, profile_id, "").await;
        assert_eq!(
            (status, error_code(&refusal), error_message(&refusal)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the not-found refusal, got {status} {refusal:?}"
        );
    }

    let (status, deleted) = emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/calculated-attributes/Deleted_Count"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the definition to be deleted, got {status} {deleted:?}"
    );

    let (status, listed) = list_for_profile(&emulator, domain, &first, "?max-results=100").await;
    assert_eq!(
        status, 200,
        "expected the listing to answer, got {status} {listed:?}"
    );
    assert_eq!(
        (
            listed_item(&listed, "Deleted_Count"),
            listed_item(&listed, "Order_Count")
                .as_ref()
                .and_then(|item| item.get("Value"))
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        (None, Some("3".to_string())),
        "expected the deleted definition to be listed by nothing and the held one to carry \
         the profile's own count, got {listed:?}"
    );
}
