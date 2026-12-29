// SPDX-License-Identifier: CC0-1.0

//! What `ListResourceRecordSetChanges` REFUSES about its own input, and in which
//! words.
//!
//! The rule under test: every value this listing is positioned or filtered by is
//! judged before a page is served, and a value the listing cannot use earns the
//! modelled refusal for its class rather than a page that happens to match
//! nothing —
//!
//! * `RecordName` is a `DNSName`, and the modelled `@length` on it bounds the
//!   request FIELD (0..1024, `smithy_query(query="shape",shape="DNSName")`)
//!   rather than the names DNS itself admits: a value inside that bound whose
//!   labels or whole length break the documented domain-name format names no
//!   record set, and is refused `InvalidInput` (HTTP 400) with the member it
//!   arrived in and the value as the request spelled it;
//! * the two record filters are specified TOGETHER — "If you specify RecordName,
//!   you must also specify RecordType. If you specify neither, the results
//!   include every change in the hosted zone"
//!   (`smithy_query(query="doc",shape="ListResourceRecordSetChangesRequest",\
//!   member="RecordName")`) — so a request naming one of them alone is refused
//!   `InvalidInput`;
//! * a `NextToken` the listing never issued identifies no page and is refused
//!   `InvalidPaginationToken` (HTTP 400) in the fixed sentence for that class,
//!   which carries no part of the request — the token is this service's own
//!   opaque cursor, so it is never reflected back into the error body.
//!
//! Each rule is asserted over a TABLE spanning what it generalises over, beside
//! the served controls that bound it: the names and token spellings the listing
//! DOES accept, and the page the tokens it really mints resume.
//!
//! The harness (`router`, `call`, `create_zone_ok`, `Reply`) and the tier move
//! that turns Change History on come from the suites that own them.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::state::HOSTED_ZONE_TIER_ADVANCED;

use crate::hosted_zone_change_history::update_tier_ok;
use crate::hosted_zone_records::{call, change_batch_body, create_zone_ok, router, Reply};
use crate::refusal_message_rules::message_of;
use crate::traffic_policy_version_not_found_wording::error_element;

/// The zone every listing below reads the change history of.
const APEX: &str = "change-listing-refusals.example.com";

/// The whole sentence an unissued `NextToken` is refused with: a constant,
/// carrying no part of the request.
const INVALID_NEXT_TOKEN: &str = "The nextToken provided is invalid.";

/// The whole sentence a request naming one of the two record filters is refused
/// with.
const FILTERS_TOGETHER: &str = "RecordName and RecordType must be specified together.";

/// `ListResourceRecordSetChanges` with an arbitrary query string.
async fn list_changes(router: &MultiServiceRouter, zone_id: &str, query: &str) -> Reply {
    let uri = if query.is_empty() {
        format!("/2013-04-01/hostedzone/{zone_id}/rrsetchanges")
    } else {
        format!("/2013-04-01/hostedzone/{zone_id}/rrsetchanges?{query}")
    };
    call(router, "GET", &uri, "").await
}

/// A zone whose change history is readable, holding two changes to one record set
/// so every listing below has a page to serve and the input is the only thing
/// wrong with a refused request.
async fn readable_zone(router: &MultiServiceRouter) -> String {
    let zone = create_zone_ok(router, APEX, "change-listing-refusals").await;
    update_tier_ok(router, "the history reader", &zone, HOSTED_ZONE_TIER_ADVANCED).await;
    for (action, value) in [("CREATE", "192.0.2.10"), ("UPSERT", "192.0.2.11")] {
        let change = format!(
            "<Change><Action>{action}</Action><ResourceRecordSet><Name>a.{APEX}</Name>\
             <Type>A</Type><TTL>300</TTL><ResourceRecords>\
             <ResourceRecord><Value>{value}</Value></ResourceRecord></ResourceRecords>\
             </ResourceRecordSet></Change>"
        );
        let reply = call(
            router,
            "POST",
            &format!("/2013-04-01/hostedzone/{zone}/rrset"),
            &change_batch_body(&change, None),
        )
        .await;
        assert_eq!(
            reply.status, 200,
            "seeding the history: expected 200 from ChangeResourceRecordSets, got {} with body {}",
            reply.status, reply.body
        );
    }
    zone
}

/// Assert `reply` is the refusal `code` at HTTP `status` carrying exactly
/// `message`.
fn assert_refused(reply: &Reply, case: &str, status: u16, code: &str, message: &str) {
    assert_eq!(
        reply.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        reply.status, reply.body
    );
    assert_eq!(
        reply.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?}; body {}",
        reply.error_code(),
        reply.body
    );
    let got = message_of(reply, case);
    assert_eq!(
        got, message,
        "case {case:?}: expected the message {message:?}, got {got:?}"
    );
}

/// One `RecordName` the domain-name format does not admit: the case, the name as
/// the query string sends it and the name the service receives after URI
/// decoding.
struct UnusableName {
    case: &'static str,
    sent: String,
    received: String,
}

impl UnusableName {
    /// A row whose name needs no URI encoding.
    fn plain(case: &'static str, name: &str) -> Self {
        Self {
            case,
            sent: name.to_string(),
            received: name.to_string(),
        }
    }
}

/// Every name the table drives, built once so the long rows are allocated once.
///
/// The rows span the rules of the documented domain-name format a name can break
/// — "the maximum length of each label is 63 characters" and "the total DNS name
/// can't exceed 255 characters", plus a label spelling no component at all — at
/// the bound and one past it, in a leftmost and in an inner label, and spelled
/// both literally and with the presentation escape code Route 53 writes an octet
/// with.
fn unusable_record_names() -> Vec<UnusableName> {
    let long_label = "a".repeat(64);
    let longest_label = "a".repeat(63);
    vec![
        UnusableName::plain(
            "a leftmost label one octet past the label bound",
            &format!("{long_label}.{APEX}"),
        ),
        UnusableName::plain(
            "an inner label one octet past the label bound",
            &format!("inner.{long_label}.{APEX}"),
        ),
        UnusableName::plain(
            // Five full labels and the apex are past the 255-octet whole-name
            // bound while every label of them is inside its own.
            "a whole name past the name bound",
            &format!(
                "{longest_label}.{longest_label}.{longest_label}.{longest_label}.{APEX}"
            ),
        ),
        UnusableName::plain("an empty inner label", &format!("a..{APEX}")),
        UnusableName {
            case: "a label past the bound spelled with an escape code",
            // `\\097` is the octal escape for `a`, so this name spells a
            // 64-octet label in 66 characters.
            sent: format!("{}%5C097.{APEX}", "a".repeat(63)),
            received: format!("{}\\097.{APEX}", "a".repeat(63)),
        },
    ]
}

#[tokio::test]
async fn a_record_name_that_is_no_dns_name_is_refused_naming_the_member_and_the_value() {
    let router = router();
    let zone = readable_zone(&router).await;

    for row in unusable_record_names() {
        let case = row.case;
        let reply = list_changes(
            &router,
            &zone,
            &format!("recordname={}&recordtype=A", row.sent),
        )
        .await;
        let expected = format!("RecordName {} is not a valid DNS name.", row.received);
        assert_refused(&reply, case, 400, "InvalidInput", &expected);
        assert_eq!(
            reply.first("Error/Type"),
            Some("Sender"),
            "case {case:?}: the refusal is the caller's fault; body {}",
            reply.body
        );
        // The refusal is about the NAME, so it reports no page at all.
        assert!(
            reply.all("ResourceRecordSetChange/ChangeId").is_empty(),
            "case {case:?}: a refused listing must report no change; body {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn the_record_names_the_listing_can_use_are_still_served() {
    let router = router();
    let zone = readable_zone(&router).await;

    // The controls that bound the rule: the names DNS admits — the longest label
    // the format allows, a name written with the root label's dot, a wildcard
    // spelled with its escape code, and an underscore label — are filters rather
    // than refusals, and a request naming neither filter lists the whole history.
    let longest_label = "a".repeat(63);
    let rows = [
        ("the record set the history holds", format!("a.{APEX}"), 2),
        (
            "the same name written with the root label's dot",
            format!("a.{APEX}."),
            2,
        ),
        (
            "a label of the greatest length the format admits",
            format!("{longest_label}.{APEX}"),
            0,
        ),
        ("a wildcard label", format!("%5C052.{APEX}"), 0),
        ("an underscore label", format!("_dmarc.{APEX}"), 0),
    ];
    for (case, name, changes) in rows {
        let reply = list_changes(&router, &zone, &format!("recordname={name}&recordtype=A")).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.all("ResourceRecordSetChange/ChangeId").len(),
            changes,
            "case {case:?}: expected {changes} change(s); body {}",
            reply.body
        );
    }

    let whole = list_changes(&router, &zone, "").await;
    assert_eq!(
        (whole.status, whole.all("ResourceRecordSetChange/Action")),
        (200, vec!["CREATE", "UPSERT"]),
        "a listing naming no filter reports every change of the zone; body {}",
        whole.body
    );
}

#[tokio::test]
async fn one_record_filter_without_the_other_is_refused() {
    let router = router();
    let zone = readable_zone(&router).await;

    // Each row names ONE of the pair: the name alone, the type alone, and each of
    // them beside the other filters the listing takes, so the refusal is about the
    // missing half rather than about anything else the request carried.
    let rows = [
        ("the record name alone", format!("recordname=a.{APEX}")),
        ("the record type alone", "recordtype=A".to_string()),
        (
            "the record name alone beside a page size",
            format!("recordname=a.{APEX}&maxresults=1"),
        ),
        (
            "the record type alone beside a sort order",
            "recordtype=A&sortorder=ASCENDING".to_string(),
        ),
    ];
    for (case, query) in rows {
        let reply = list_changes(&router, &zone, &query).await;
        assert_refused(&reply, case, 400, "InvalidInput", FILTERS_TOGETHER);
    }

    // Both together, and neither, are served.
    for (case, query) in [
        ("both filters", format!("recordname=a.{APEX}&recordtype=A")),
        ("neither filter", String::new()),
    ] {
        let reply = list_changes(&router, &zone, &query).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            reply.status, reply.body
        );
    }
}

#[tokio::test]
async fn an_unissued_next_token_is_refused_in_the_fixed_sentence_for_the_class() {
    let router = router();
    let zone = readable_zone(&router).await;

    // The tokens differ along length (up to the published maximum of
    // `PaginationToken`, `@length 0..1024` per
    // smithy_query(query="shape",shape="PaginationToken")), character class, and
    // how closely a token resembles one this listing could have minted — a change
    // id, a change id with a position, a bare number — and none of them stands at
    // a change of the listing.
    let longest = "C".repeat(1024);
    let rows = [
        ("arbitrary text", "not-a-token-from-route53"),
        ("a bare number", "4711"),
        ("a change id this zone never held", "CZZZZZZZZZZZZZ:0"),
        ("a change id with no position", "CZZZZZZZZZZZZZ"),
        ("a position with no change id", ":0"),
        ("a token of the maximum modelled length", longest.as_str()),
    ];
    for (case, token) in rows {
        let reply = list_changes(&router, &zone, &format!("nexttoken={token}")).await;
        assert_refused(
            &reply,
            case,
            400,
            "InvalidPaginationToken",
            INVALID_NEXT_TOKEN,
        );
        // The sentence is a constant, so the token a caller made up cannot appear
        // anywhere in the `<Error>` the service COMPOSED. What is read is that
        // element rather than the whole document, because the envelope also
        // carries the request id the emulator mints per call — a per-run value
        // this assertion says nothing about, and one whose hexadecimal can
        // happen to contain a short token.
        let composed = error_element(&reply.body, case);
        assert!(
            !composed.contains(token),
            "case {case:?}: the refusal must not echo the token {token:?}; error {composed}"
        );
    }
}

#[tokio::test]
async fn the_tokens_the_listing_mints_are_still_served() {
    let router = router();
    let zone = readable_zone(&router).await;

    // A page of one leaves a change over, and the token that page hands out
    // resumes the listing at it rather than earning the refusal above.
    let first = list_changes(&router, &zone, "maxresults=1").await;
    assert_eq!(
        (first.status, first.all("ResourceRecordSetChange/Action")),
        (200, vec!["CREATE"]),
        "the first page carries the oldest change; body {}",
        first.body
    );
    let token = first
        .first("NextToken")
        .unwrap_or_else(|| {
            panic!(
                "a page with a change left over must carry a NextToken; body {}",
                first.body
            )
        })
        .to_string();
    let resumed = list_changes(&router, &zone, &format!("nexttoken={token}")).await;
    assert_eq!(
        (resumed.status, resumed.all("ResourceRecordSetChange/Action")),
        (200, vec!["UPSERT"]),
        "the token {token:?} must resume at the change the first page left out; body {}",
        resumed.body
    );

    // The published MINIMUM length of `PaginationToken` is zero, and a token of no
    // characters names no page to resume at: it is the whole listing, not a
    // refusal.
    for (case, sent) in [("the empty token", ""), ("a token of blanks", "%20%20")] {
        let reply = list_changes(&router, &zone, &format!("nexttoken={sent}")).await;
        assert_eq!(
            (reply.status, reply.all("ResourceRecordSetChange/Action")),
            (200, vec!["CREATE", "UPSERT"]),
            "case {case:?}: a token naming no page must serve the whole listing; body {}",
            reply.body
        );
    }
}
