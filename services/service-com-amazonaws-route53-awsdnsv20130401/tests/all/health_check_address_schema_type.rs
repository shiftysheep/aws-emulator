// SPDX-License-Identifier: CC0-1.0

//! RULE: an element of a Route 53 request body whose schema type is a UNION of several
//! member types is read as an instance of that type WHILE THE BODY IS PARSED, so a value
//! no member type of the union admits is refused as the parse failure that is — naming the
//! value, the union type it is no value of, and the position in the submitted document
//! where the value ends — rather than through the per-member envelope a refusal of the
//! request's PARAMETERS is stated in, which names a member path and quotes an expression.
//!
//! The type here is the address of a health check's endpoint, whose schema states an IPv4
//! member type and an IPv6 one; the model carries the two as one alternation of
//! whole-value branches (`smithy_query(query="shape",shape="IPAddress")`).
//!
//! Why it matters: a client that keys off the refusal text — a deploy pipeline reading the
//! reason a handler's answer is quoted in, a log matcher, anything telling a malformed
//! document from a semantic refusal — reads a message in a wholly different family when the
//! parameter envelope arrives instead, and that envelope names neither the schema type the
//! service blamed nor a position in the document.
//!
//! The rows span what the rule generalises over: the OPERATION the element arrives in (the
//! create, where it sits inside the configuration structure, and the update, where it sits
//! at the root of its own document) and HOW the value misses both member types (an octet
//! past the greatest an IPv4 address has, too few octets, too many, a name, a hostname, an
//! IPv6 address with a group too long, and a value of neither family's form at all).
//!
//! The POSITIVE CONTROLS are the other half of the rule: a value either member type admits
//! — an IPv4 address, a full IPv6 address, a shortened one, and the IPv4-mapped form the
//! expression spells out — is parsed, and the health check is created with it, read back
//! through `GetHealthCheck` rather than off the create's own answer.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records` and the
//! health-check requests from `health_checks`, so every request goes through the same
//! router a socket-served request goes through.

use crate::health_checks::{create_health_check, get_health_check, health_check_id};
use crate::hosted_zone_records::{call, router, Reply};

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="shape",shape="InvalidInput")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The namespace every request document of this API is sent under.
const XMLNS: &str = "https://route53.amazonaws.com/doc/2013-04-01/";

/// The element carrying the address of the endpoint a health check probes, which is also
/// the name of the schema type it is declared with.
const ADDRESS_ELEMENT: &str = "IPAddress";

/// The address the health check the update rows ADDRESS is created with, and which every
/// refused update must leave it holding. A routable one, so the create is served.
const SUBJECT_ADDRESS: &str = "8.8.8.4";

/// Which operation a row's document is sent to.
#[derive(Debug, Clone, Copy)]
enum Operation {
    Create,
    Update,
}

/// The whole `CreateHealthCheck` document for one address, built here as well as sent so
/// that the POSITION a refusal names can be read off the very body that was submitted
/// rather than counted by hand.
fn create_body(caller_reference: &str, address: &str) -> String {
    format!(
        "<CreateHealthCheckRequest xmlns=\"{XMLNS}\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <HealthCheckConfig><Type>HTTP</Type><Port>80</Port>\
         <{ADDRESS_ELEMENT}>{address}</{ADDRESS_ELEMENT}>\
         </HealthCheckConfig></CreateHealthCheckRequest>"
    )
}

/// The whole `UpdateHealthCheck` document for one address.
fn update_body(address: &str) -> String {
    format!(
        "<UpdateHealthCheckRequest xmlns=\"{XMLNS}\">\
         <{ADDRESS_ELEMENT}>{address}</{ADDRESS_ELEMENT}></UpdateHealthCheckRequest>"
    )
}

/// The whole message a schema violation is stated in: the parse failure, naming where in
/// the submitted document the value ends and which rule of the schema it broke.
///
/// The position is read off the document itself — the column the value ends at is the `<`
/// of the element's end tag — so a row states the rule rather than a number counted by
/// hand.
fn parse_failure(body: &str, violation: &str) -> String {
    let ends_at = body
        .find(&format!("</{ADDRESS_ELEMENT}>"))
        .expect("the body must carry the address element");
    format!(
        "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; \
         lineNumber: 1; columnNumber: {}; {violation}",
        ends_at + 1
    )
}

/// The clause a value that is no instance of a union type states.
fn datatype_clause(value: &str) -> String {
    format!("cvc-datatype-valid.1.2.3: '{value}' is not a valid value of union type 'IPAddress'.")
}

/// One request whose body carries a value neither member type of the union admits.
struct Row {
    case: &'static str,
    operation: Operation,
    value: &'static str,
}

/// Every value the union refuses, and the operation whose document carries it.
const REFUSED: &[Row] = &[
    Row {
        case: "an octet past the greatest an IPv4 address has",
        operation: Operation::Update,
        value: "192.0.2.256",
    },
    Row {
        case: "an IPv4 address of three octets",
        operation: Operation::Update,
        value: "8.8.8",
    },
    Row {
        case: "an IPv4 address of five octets",
        operation: Operation::Create,
        value: "8.8.8.8.8",
    },
    Row {
        case: "a value of neither family's form",
        operation: Operation::Create,
        value: "not-an-address",
    },
    Row {
        case: "a host name rather than an address",
        operation: Operation::Update,
        value: "endpoint.example.com",
    },
    Row {
        case: "an IPv6 address with a group of five hexadecimal digits",
        operation: Operation::Create,
        value: "2600:1f14:85a3::abcde:1:2345",
    },
    Row {
        case: "an IPv6 address with too many groups",
        operation: Operation::Update,
        value: "2600:1f14:85a3:0:0:0:abcd:1:2345",
    },
];

/// Every value a member type of the union admits, each the address of a routable endpoint
/// so that what answers is the handler rather than the address's own class.
const ACCEPTED: &[(&str, &str)] = &[
    ("an IPv4 address", "8.8.8.8"),
    ("a full IPv6 address", "2600:1f14:85a3::abcd:1:2345"),
    ("a shortened IPv6 address", "2600:1f14::1"),
    ("the IPv4-mapped form the expression spells out", "::ffff:8.8.8.8"),
];

#[tokio::test]
async fn a_body_value_outside_its_schema_types_union_is_refused_by_the_parse() {
    let router = router();
    // One health check the update rows ADDRESS, so what refuses them is the parse rather
    // than the resource they name.
    let created = create_health_check(
        &router,
        "address-type-subject",
        &format!("<Type>HTTP</Type><Port>80</Port><IPAddress>{SUBJECT_ADDRESS}</IPAddress>"),
    )
    .await;
    let subject = health_check_id(&created, "the health check the updates address");

    for (index, row) in REFUSED.iter().enumerate() {
        let (uri, body) = match row.operation {
            Operation::Create => (
                "/2013-04-01/healthcheck".to_string(),
                create_body(&format!("address-type-{index}"), row.value),
            ),
            Operation::Update => (
                format!("/2013-04-01/healthcheck/{subject}"),
                update_body(row.value),
            ),
        };
        let reply: Reply = call(&router, "POST", &uri, &body).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, INVALID_INPUT),
            "case {:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            row.case,
            reply.status,
            reply.body
        );
        let expected = parse_failure(&body, &datatype_clause(row.value));
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?}: expected the parse failure {expected:?}, got {message:?}",
            row.case
        );

        // The parse refused the request, so the health check the update addressed keeps the
        // address it was created with.
        let read = get_health_check(&router, &subject).await;
        let held = read
            .first(&format!("HealthCheckConfig/{ADDRESS_ELEMENT}"))
            .unwrap_or_default();
        assert_eq!(
            held, SUBJECT_ADDRESS,
            "case {:?}: a refused request must leave the health check it addressed holding \
             the address it was created with, got {held:?}; body {}",
            row.case, read.body
        );
    }
}

#[tokio::test]
async fn a_value_a_member_type_of_the_union_admits_is_parsed_and_stored() {
    let router = router();
    for (case, address) in ACCEPTED {
        let created = create_health_check(
            &router,
            &format!("address-type-ok-{address}"),
            &format!("<Type>TCP</Type><Port>443</Port><IPAddress>{address}</IPAddress>"),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: a value the union admits must be parsed and the health check \
             created, got {} with body {}",
            created.status, created.body
        );
        let id = health_check_id(&created, case);
        let read = get_health_check(&router, &id).await;
        let held = read
            .first(&format!("HealthCheckConfig/{ADDRESS_ELEMENT}"))
            .unwrap_or_default();
        assert_eq!(
            held, *address,
            "case {case:?}: expected the stored address to be the one submitted, got \
             {held:?}; body {}",
            read.body
        );
    }
}
