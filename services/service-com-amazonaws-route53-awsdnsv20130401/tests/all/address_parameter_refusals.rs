// SPDX-License-Identifier: CC0-1.0

//! How `TestDNSAnswer` refuses an address PARAMETER that is no address: the expression the
//! refusal quotes, the order its clauses are stated in, and the count the envelope carries.
//!
//! RULE: a value outside the constraints its member's shape declares is refused
//! `InvalidInput` (HTTP 400) with one clause per constraint it broke — and for the
//! `IPAddress` members of this operation (`ResolverIP`, `EDNS0ClientSubnetIP`:
//! `smithy_query(query="operation",operation="TestDNSAnswer")`, each `@length(max: 45)`
//! with the `IPAddress` `@pattern`) the clauses of ONE member run EXPRESSION first and the
//! length bound after it, each quoting the expression this service publishes for that shape:
//! the text the model's whole-value pair encloses, the alternation's own anchors included.
//! The declared expression itself is what the value is CHECKED against, so an address inside
//! it is served and one outside it is refused however long it is.
//!
//! The rows span what the rule generalises over rather than the one value that exposed it:
//! both members the shape is carried by, each of the two address families the expression
//! admits, values on either side of the published length bound (44, 45, 46 and well past it)
//! and values that break the expression in different ways — a near-miss IPv4 address, a
//! name, and a run of characters no address can be.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, create_zone_ok, Reply, router};
use crate::record_set_validation::{change, submit, Rrset};

/// The zone every row queries inside, and the name seeded in it.
const ZONE: &str = "example.com";
const RECORD_NAME: &str = "answer.example.com";
const RECORD_TYPE: &str = "A";
const RECORD_VALUE: &str = "192.0.2.44";

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="operation",operation="TestDNSAnswer")`: `InvalidInput`, HTTP 400).
const INVALID_INPUT: &str = "InvalidInput";

/// The response code a query the zone answers carries (`DNSRCode`), which is what a row
/// whose address parameter the operation ACCEPTS is served.
const NOERROR: &str = "NOERROR";

/// The greatest length `IPAddress` admits
/// (`smithy_query(query="shape",shape="IPAddress")`: `@length(min: 0, max: 45)`), which is
/// the bound the rows below sit on either side of.
const MAX_ADDRESS_LENGTH: usize = 45;

/// The expression `com.amazonaws.route53#IPAddress` DECLARES, verbatim
/// (`smithy_query(query="shape",shape="IPAddress")`): one group, inside the whole-value
/// pair, holding the branch for an IPv4 address and the branch for an IPv6 one — each
/// anchored on its own.
const DECLARED_PATTERN: &str = concat!(
    r"^(^((([0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5])\.){3}",
    r"([0-9]|[1-9][0-9]|1[0-9]{2}|2[0-4][0-9]|25[0-5]))$",
    r"|^(([0-9a-fA-F]{1,4}:){7,7}[0-9a-fA-F]{1,4}",
    r"|([0-9a-fA-F]{1,4}:){1,7}:",
    r"|([0-9a-fA-F]{1,4}:){1,6}:[0-9a-fA-F]{1,4}",
    r"|([0-9a-fA-F]{1,4}:){1,5}(:[0-9a-fA-F]{1,4}){1,2}",
    r"|([0-9a-fA-F]{1,4}:){1,4}(:[0-9a-fA-F]{1,4}){1,3}",
    r"|([0-9a-fA-F]{1,4}:){1,3}(:[0-9a-fA-F]{1,4}){1,4}",
    r"|([0-9a-fA-F]{1,4}:){1,2}(:[0-9a-fA-F]{1,4}){1,5}",
    r"|[0-9a-fA-F]{1,4}:((:[0-9a-fA-F]{1,4}){1,6})",
    r"|:((:[0-9a-fA-F]{1,4}){1,7}|:)",
    r"|fe80:(:[0-9a-fA-F]{0,4}){0,4}%[0-9a-zA-Z]{1,}",
    r"|::(ffff(:0{1,4}){0,1}:){0,1}((25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])\.){3,3}",
    r"(25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])",
    r"|([0-9a-fA-F]{1,4}:){1,4}:((25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9])\.){3,3}",
    r"(25[0-5]|(2[0-4]|1{0,1}[0-9]){0,1}[0-9]))$)$",
);

/// The expression a `@pattern` clause of this service QUOTES for that shape: what the
/// model's whole-value pair encloses. A Smithy `@pattern` is a find, so the `^`/`$` a model
/// writes around the whole expression are how it makes the match total rather than part of
/// the grammar a caller has to satisfy — and what is left here is still a whole-value
/// expression, because each of its branches anchors itself.
fn published_pattern() -> &'static str {
    DECLARED_PATTERN
        .strip_prefix('^')
        .and_then(|inside| inside.strip_suffix('$'))
        .expect("the declared expression is written inside a whole-value pair")
}

/// The requirement clause a violated `@pattern` states.
fn pattern_clause() -> String {
    format!(
        "Member must satisfy regular expression pattern: {}",
        published_pattern()
    )
}

/// The requirement clause a violated `@length` ceiling states.
fn length_clause() -> String {
    format!("Member must have length less than or equal to {MAX_ADDRESS_LENGTH}")
}

/// The whole message the envelope states `clauses` in: the count of violations, then one
/// clause per violation naming the value and the field it was stated at.
fn envelope(value: &str, field: &str, clauses: &[String]) -> String {
    let stated: Vec<String> = clauses
        .iter()
        .map(|requirement| {
            format!("Value '{value}' at '{field}' failed to satisfy constraint: {requirement}")
        })
        .collect();
    let detected = if clauses.len() == 1 {
        "1 validation error detected: ".to_string()
    } else {
        format!("{} validation errors detected: ", clauses.len())
    };
    format!("{detected}{}", stated.join("; "))
}

/// One address parameter of the operation: the query parameter a client sends it in
/// (`@httpQuery`) and the validation field a clause about it is stated at.
#[derive(Debug, Clone, Copy)]
struct Member {
    parameter: &'static str,
    field: &'static str,
}

/// Both members of this operation that carry an `IPAddress`
/// (`smithy_query(query="operation",operation="TestDNSAnswer")`).
const MEMBERS: &[Member] = &[
    Member {
        parameter: "resolverip",
        field: "resolverIP",
    },
    Member {
        parameter: "edns0clientsubnetip",
        field: "eDNS0ClientSubnetIP",
    },
];

/// What one value must earn: nothing (the query is answered) or the constraints it broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The address is inside every constraint, so the query is answered.
    Served,
    /// The value is no address, and is inside the length bound.
    PatternOnly,
    /// The value is no address AND longer than the bound.
    PatternAndLength,
}

/// One row: a value, and what the operation must make of it.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    value: String,
    verdict: Verdict,
}

/// Every row the table below drives, in both members.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the IPv4 address the member's documentation gives as an example",
            value: "192.0.2.44".to_string(),
            verdict: Verdict::Served,
        },
        Row {
            case: "an IPv6 address, the other family the expression admits",
            value: "2001:db8:85a3::8a2e:370:7334".to_string(),
            verdict: Verdict::Served,
        },
        Row {
            case: "an IPv4 address whose last octet is outside the expression",
            value: "192.0.2.300".to_string(),
            verdict: Verdict::PatternOnly,
        },
        Row {
            case: "a host name, which is no address at all",
            value: "resolver.example.com".to_string(),
            verdict: Verdict::PatternOnly,
        },
        Row {
            case: "a run one character inside the published length bound",
            value: "a".repeat(MAX_ADDRESS_LENGTH - 1),
            verdict: Verdict::PatternOnly,
        },
        Row {
            case: "a run exactly as long as the published length bound",
            value: "a".repeat(MAX_ADDRESS_LENGTH),
            verdict: Verdict::PatternOnly,
        },
        Row {
            case: "a run one character past the published length bound",
            value: "a".repeat(MAX_ADDRESS_LENGTH + 1),
            verdict: Verdict::PatternAndLength,
        },
        Row {
            case: "a run well past the published length bound",
            value: "2001:db8:85a3::8a2e:370:7334:".repeat(3),
            verdict: Verdict::PatternAndLength,
        },
    ]
}

/// A router holding one public zone with one record set in it, and that zone's bare id.
async fn zone_with_a_record() -> (MultiServiceRouter, String) {
    let router = router();
    let zone = create_zone_ok(&router, ZONE, "address-parameter-refusals").await;
    let record = Rrset::new(RECORD_NAME, RECORD_TYPE)
        .ttl(60)
        .values(&[RECORD_VALUE]);
    let seeded = submit(&router, &zone, &change("CREATE", &record)).await;
    assert_eq!(
        seeded.status, 200,
        "seeding the queried record must be accepted, got {} with body {}",
        seeded.status, seeded.body
    );
    (router, zone)
}

/// Ask `TestDNSAnswer` for the seeded name, stating `parameter=value` beside it.
async fn ask_with(
    router: &MultiServiceRouter,
    zone: &str,
    parameter: &str,
    value: &str,
) -> Reply {
    call(
        router,
        "GET",
        &format!(
            "/2013-04-01/testdnsanswer?hostedzoneid={zone}&recordname={RECORD_NAME}\
             &recordtype={RECORD_TYPE}&{parameter}={value}"
        ),
        "",
    )
    .await
}

#[tokio::test]
async fn an_address_parameter_outside_its_constraints_states_each_one_it_broke() {
    let (router, zone) = zone_with_a_record().await;
    for member in MEMBERS {
        for row in rows() {
            let case = format!("{} ({})", row.case, member.parameter);
            let reply = ask_with(&router, &zone, member.parameter, &row.value).await;
            if row.verdict == Verdict::Served {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: an address inside every constraint is answered, got {} \
                     with body {}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.first("ResponseCode"),
                    Some(NOERROR),
                    "case {case:?}: the query the zone holds a record for is answered, got \
                     body {}",
                    reply.body
                );
                continue;
            }
            assert_eq!(
                (reply.status, reply.error_code()),
                (400, INVALID_INPUT),
                "case {case:?}: expected the modelled input refusal, got {} with body {}",
                reply.status,
                reply.body
            );
            // The expression comes FIRST and the length bound after it, which is the order
            // the clauses of one member are stated in.
            let clauses = match row.verdict {
                Verdict::PatternOnly => vec![pattern_clause()],
                _ => vec![pattern_clause(), length_clause()],
            };
            let expected = envelope(&row.value, member.field, &clauses);
            let got = reply.first("Error/Message").unwrap_or_default();
            assert_eq!(
                got, expected,
                "case {case:?}: expected the message {expected:?}, got {got:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_quoted_address_expression_is_the_text_the_whole_value_pair_encloses() {
    // Read off the message rather than compared to a whole sentence: the expression a
    // clause quotes is the one this service publishes for the shape, so the pair the model
    // wrote around it is gone while the anchors its own branches carry stay — they are what
    // makes each branch a whole-value match.
    let (router, zone) = zone_with_a_record().await;
    for member in MEMBERS {
        let reply = ask_with(&router, &zone, member.parameter, "not-an-address").await;
        let message = reply.first("Error/Message").unwrap_or_default();
        let quoted = message
            .split_once("Member must satisfy regular expression pattern: ")
            .map(|(_, expression)| expression)
            .unwrap_or_default();
        assert_eq!(
            quoted,
            published_pattern(),
            "case {:?}: expected the published expression, got {quoted:?} in {message:?}",
            member.parameter
        );
        assert_ne!(
            quoted, DECLARED_PATTERN,
            "case {:?}: the model's own whole-value pair is not part of the published \
             expression, got {quoted:?}",
            member.parameter
        );
        assert!(
            quoted.starts_with("(^") && quoted.ends_with("$)"),
            "case {:?}: the published expression keeps the anchors its branches carry, got \
             {quoted:?}",
            member.parameter
        );
    }
}

#[tokio::test]
async fn the_same_shape_is_held_to_its_schema_type_when_the_body_carries_it() {
    // The same shape, carried the other way round: `HealthCheckConfig$IPAddress` targets the
    // same `IPAddress` (`smithy_query(query="shape",shape="HealthCheckConfig")`) and arrives
    // in a request BODY rather than in the query string — and a body is read against this
    // service's request SCHEMA while it is parsed, so a value there never reaches the
    // parameter validation these rows are about. The schema declares that type as a UNION of
    // an IPv4 and an IPv6 member type, so a value neither admits is refused as no value of
    // the union at all: the refusal names the TYPE, where the parameter clause names the
    // member and quotes the expression. Both layers refuse the same values; which one answers
    // is decided by where the value was carried.
    let router = router();
    let refused = call(
        &router,
        "POST",
        "/2013-04-01/healthcheck",
        "<CreateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <CallerReference>published-expression</CallerReference>\
         <HealthCheckConfig><Type>HTTP</Type><Port>80</Port>\
         <IPAddress>not-an-address</IPAddress></HealthCheckConfig>\
         </CreateHealthCheckRequest>",
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, INVALID_INPUT),
        "a health check endpoint that is no address is refused, got {} with body {}",
        refused.status,
        refused.body
    );
    let message = refused.first("Error/Message").unwrap_or_default();
    assert!(
        message.starts_with("Invalid XML ;")
            && message.ends_with(
                "cvc-datatype-valid.1.2.3: 'not-an-address' is not a valid value of union \
                 type 'IPAddress'."
            ),
        "a value the body carried is refused by the parse, naming the union type it is no \
         value of, got {message:?}"
    );
    assert!(
        !message.contains("Member must satisfy regular expression pattern"),
        "the parameter clause is the other layer's and names no body element, got {message:?}"
    );
}

#[tokio::test]
async fn a_refused_address_parameter_leaves_the_query_answering_as_before() {
    // The control that these are refusals of the PARAMETER: the same query without it is
    // answered from the zone's own records, before and after every refusal above.
    let (router, zone) = zone_with_a_record().await;
    let answered = |reply: &Reply| {
        (
            reply.status,
            reply.first("ResponseCode").unwrap_or_default().to_string(),
            reply
                .all("RecordData/RecordDataEntry")
                .join(","),
        )
    };
    let before = ask_with(&router, &zone, "edns0clientsubnetmask", "24").await;
    assert_eq!(
        answered(&before),
        (200, NOERROR.to_string(), RECORD_VALUE.to_string()),
        "the seeded record must be answered before any refusal, got body {}",
        before.body
    );
    for member in MEMBERS {
        for row in rows() {
            if row.verdict == Verdict::Served {
                continue;
            }
            let reply = ask_with(&router, &zone, member.parameter, &row.value).await;
            assert_eq!(
                reply.status, 400,
                "case {:?} ({}): expected the refusal, got {} with body {}",
                row.case, member.parameter, reply.status, reply.body
            );
        }
    }
    let after = ask_with(&router, &zone, "edns0clientsubnetmask", "24").await;
    assert_eq!(
        answered(&after),
        answered(&before),
        "a refused address parameter changes nothing about the query, got body {}",
        after.body
    );
}
