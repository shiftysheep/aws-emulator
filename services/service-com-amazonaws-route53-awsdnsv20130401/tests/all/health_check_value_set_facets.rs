// SPDX-License-Identifier: CC0-1.0

//! RULE: a TEXT element of a Route 53 request body whose schema type admits a published
//! VALUE SET is validated against that set WHILE THE BODY IS PARSED, and the schema
//! states the set as the type's PATTERN — so a value outside it is refused as the parse
//! failure a broken pattern facet is, naming the value in full, the pattern the type
//! states, the schema type whose facet it is and the position in the submitted document
//! where the value ends, and NOT through the per-member envelope a refusal of the
//! request's PARAMETERS is stated in.
//!
//! Why it matters: a client that keys off the refusal text — a deploy pipeline reading
//! the `ResourceStatusReason` CloudFormation quotes a handler's answer in, a log matcher,
//! anything telling a malformed document from a semantic refusal — reads a message in a
//! wholly different family when the parameter envelope arrives instead, and that envelope
//! names neither the schema type the service blamed nor a position in the document.
//!
//! The rows span what the rule generalises over: WHICH member carries the set (the
//! status a health check reports on insufficient data, the type of check itself, and the
//! element an update puts back to its default — three sets and three schema types), the
//! OPERATION the element arrives in (the create and the update), the DEPTH it sits at
//! (inside the configuration structure, at the root of the update's own document, and
//! inside a list element of it), and HOW a value misses the set (a spelling of none of
//! them, a prefix of one, a published value with a tail, two run together and one off by
//! a character).
//!
//! The POSITIVE CONTROLS are the other half of the rule: every value the status set
//! publishes is parsed and the check is created with it — read back through
//! `GetHealthCheck`, never off the create's own answer — and so is a value in another
//! letter case, which is what matching a pattern of case classes rather than an
//! enumeration means. The same control for the other two members lives in the suites
//! that already drive their whole catalogs: `health_checks`
//! (`a_created_health_check_reads_back_as_it_was_created`) creates a check of every
//! published kind and reads each one back, and `health_check_updates`
//! (`a_reset_puts_an_element_back_to_the_value_a_create_would_have_left`) resets every
//! published element — so a published value this check wrongly refused would fail there.
//!
//! The refusal arriving from the PARSE is also what the account's own state shows: the
//! request never reached the operation, so nothing was recorded for it — the population
//! does not grow, a health check the refused request addressed keeps the configuration it
//! had, and the `CallerReference` a refused create carried is still unused, so a create
//! that repeats it with a published value is served rather than reported as one that
//! already exists.
//!
//! The harness (`router`, `call`, `Reply`) comes from `hosted_zone_records` and the
//! health-check requests from `health_checks`, so every request goes through the same
//! router a socket-served request goes through.

use crate::health_checks::{
    create_health_check, get_health_check, health_check_count, health_check_id,
};
use crate::hosted_zone_records::{call, router, Reply};

/// The one input error this service's model declares for an input it cannot use
/// (`smithy_query(query="shape",shape="InvalidInput")`).
const INVALID_INPUT: &str = "InvalidInput";

/// The namespace every request document of this API is sent under.
const XMLNS: &str = "https://route53.amazonaws.com/doc/2013-04-01/";

/// The element carrying the status a health check reports when the alarm it reads has
/// insufficient data, which is also the name of the schema type it is declared with.
const STATUS_ELEMENT: &str = "InsufficientDataHealthStatus";

/// The element carrying the kind of health check, and the schema type it is declared
/// with — which the model names `HealthCheckType` rather than after the element.
const TYPE_ELEMENT: &str = "Type";
/// See [`TYPE_ELEMENT`].
const TYPE_SCHEMA_TYPE: &str = "HealthCheckType";

/// The pattern the schema type `InsufficientDataHealthStatus` states its value set as:
/// the values the model declares for the shape
/// (`smithy_query(query="shape",shape="InsufficientDataHealthStatus")`), in that order,
/// each spelled letter by letter as the class of that letter's two cases. This is the
/// expression this service is recorded quoting for the member.
const STATUS_PATTERN: &str = "[Hh][Ee][Aa][Ll][Tt][Hh][Yy]|[Uu][Nn][Hh][Ee][Aa][Ll][Tt][Hh][Yy]|\
                              [Ll][Aa][Ss][Tt][Kk][Nn][Oo][Ww][Nn][Ss][Tt][Aa][Tt][Uu][Ss]";

/// The element one entry of an update's `ResetElements` arrives in — the list member's
/// own `@xmlName` (`smithy_query(query="shape",shape="ResettableElementNameList")`) —
/// which is also the name of the schema type it is declared with.
const RESET_ELEMENT: &str = "ResettableElementName";

/// The same construction for `HealthCheckType`, whose values are the model's own for
/// that shape (`smithy_query(query="shape",shape="HealthCheckType")`), in the order it
/// declares them.
const TYPE_PATTERN: &str = "[Hh][Tt][Tt][Pp]|[Hh][Tt][Tt][Pp][Ss]|\
                            [Hh][Tt][Tt][Pp]_[Ss][Tt][Rr]_[Mm][Aa][Tt][Cc][Hh]|\
                            [Hh][Tt][Tt][Pp][Ss]_[Ss][Tt][Rr]_[Mm][Aa][Tt][Cc][Hh]|\
                            [Tt][Cc][Pp]|[Cc][Aa][Ll][Cc][Uu][Ll][Aa][Tt][Ee][Dd]|\
                            [Cc][Ll][Oo][Uu][Dd][Ww][Aa][Tt][Cc][Hh]_[Mm][Ee][Tt][Rr][Ii][Cc]|\
                            [Rr][Ee][Cc][Oo][Vv][Ee][Rr][Yy]_[Cc][Oo][Nn][Tt][Rr][Oo][Ll]";

/// The same construction for `ResettableElementName`
/// (`smithy_query(query="shape",shape="ResettableElementName")`).
const RESET_PATTERN: &str = "[Ff][Uu][Ll][Ll][Yy][Qq][Uu][Aa][Ll][Ii][Ff][Ii][Ee][Dd][Dd][Oo]\
                             [Mm][Aa][Ii][Nn][Nn][Aa][Mm][Ee]|[Rr][Ee][Gg][Ii][Oo][Nn][Ss]|\
                             [Rr][Ee][Ss][Oo][Uu][Rr][Cc][Ee][Pp][Aa][Tt][Hh]|\
                             [Cc][Hh][Ii][Ll][Dd][Hh][Ee][Aa][Ll][Tt][Hh][Cc][Hh][Ee][Cc][Kk][Ss]";

/// Every value the status set publishes, which the positive control drives.
const PUBLISHED_STATUSES: &[&str] = &["Healthy", "Unhealthy", "LastKnownStatus"];

/// The status the health check the update rows ADDRESS is created with, which every row
/// must leave it holding.
const SUBJECT_STATUS: &str = "LastKnownStatus";

/// Which operation a row's document is sent to.
#[derive(Debug, Clone, Copy)]
enum Operation {
    Create,
    Update,
}

/// The configuration of an alarm-reading health check, which is the one kind of check
/// that carries a status for insufficient data at all, with `status` as that member.
fn alarm_reader_config(status: &str) -> String {
    format!(
        "<Type>CLOUDWATCH_METRIC</Type><AlarmIdentifier><Region>us-east-1</Region>\
         <Name>endpoint-unhealthy</Name></AlarmIdentifier>\
         <{STATUS_ELEMENT}>{status}</{STATUS_ELEMENT}>"
    )
}

/// The whole `CreateHealthCheck` document for one configuration, built here as well as
/// sent so that the POSITION a refusal names can be read off the very body that was
/// submitted rather than counted by hand.
fn create_body(caller_reference: &str, config: &str) -> String {
    format!(
        "<CreateHealthCheckRequest xmlns=\"{XMLNS}\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <HealthCheckConfig>{config}</HealthCheckConfig></CreateHealthCheckRequest>"
    )
}

/// The `CallerReference` a request document carries, read off the very body that was
/// sent — `None` for a document that carries none, which an update's does not.
///
/// A create refused by the parse must leave that reference unused.
fn caller_reference_of(body: &str) -> Option<&str> {
    let opens = body.find("<CallerReference>")? + "<CallerReference>".len();
    let closes = body[opens..].find("</CallerReference>")? + opens;
    Some(&body[opens..closes])
}

/// The whole `UpdateHealthCheck` document carrying `members`.
fn update_body(members: &str) -> String {
    format!("<UpdateHealthCheckRequest xmlns=\"{XMLNS}\">{members}</UpdateHealthCheckRequest>")
}

/// The whole message a schema violation is stated in: the parse failure, naming where in
/// the submitted document the value ends and which facet it broke.
///
/// The position is read off the document itself — the column the value ends at is the
/// `<` of the element's end tag — so a row states the rule rather than a number counted
/// by hand.
fn parse_failure(body: &str, element: &str, violation: &str) -> String {
    let ends_at = body
        .find(&format!("</{element}>"))
        .unwrap_or_else(|| panic!("the body must carry the element {element:?}"));
    format!(
        "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; \
         lineNumber: 1; columnNumber: {}; {violation}",
        ends_at + 1
    )
}

/// The clause a broken pattern facet states.
fn pattern_facet(value: &str, pattern: &str, schema_type: &str) -> String {
    format!(
        "cvc-pattern-valid: Value '{value}' is not facet-valid with respect to pattern \
         '{pattern}' for type '{schema_type}'."
    )
}

/// One request whose body carries a value outside the set its element's schema type
/// publishes.
struct Row {
    case: &'static str,
    operation: Operation,
    /// The request document, on one line, as a client sends it.
    body: String,
    /// The element whose value is refused; its end tag is where the position the
    /// refusal names points.
    element: &'static str,
    /// The facet clause the parse failure carries, after the position.
    violation: String,
}

/// Every refused request.
fn refused_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a status of no published spelling at all",
            operation: Operation::Create,
            body: create_body("set-facets-bogus", &alarm_reader_config("Bogus")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("Bogus", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "a status that is a prefix of a published value",
            operation: Operation::Create,
            body: create_body("set-facets-prefix", &alarm_reader_config("LastKnown")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("LastKnown", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "a status carrying a published value and a tail",
            operation: Operation::Create,
            body: create_body("set-facets-tail", &alarm_reader_config("LastKnownStatusToo")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("LastKnownStatusToo", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "two published statuses run together",
            operation: Operation::Create,
            body: create_body("set-facets-both", &alarm_reader_config("HealthyUnhealthy")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("HealthyUnhealthy", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "a status one character off a published value",
            operation: Operation::Create,
            body: create_body("set-facets-typo", &alarm_reader_config("Healthz")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("Healthz", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "the same member at the root of an update's own document",
            operation: Operation::Update,
            body: update_body(&format!("<{STATUS_ELEMENT}>Degraded</{STATUS_ELEMENT}>")),
            element: STATUS_ELEMENT,
            violation: pattern_facet("Degraded", STATUS_PATTERN, STATUS_ELEMENT),
        },
        Row {
            case: "an element to reset, inside a list element of an update's document",
            operation: Operation::Update,
            body: update_body(&format!(
                "<ResetElements><{RESET_ELEMENT}>Bogus</{RESET_ELEMENT}></ResetElements>"
            )),
            element: RESET_ELEMENT,
            violation: pattern_facet("Bogus", RESET_PATTERN, RESET_ELEMENT),
        },
        Row {
            case: "the kind of check itself, outside its own published set",
            operation: Operation::Create,
            body: create_body(
                "set-facets-kind",
                "<Type>HTTP_STRING_MATCH</Type><IPAddress>192.0.2.80</IPAddress>",
            ),
            element: TYPE_ELEMENT,
            violation: pattern_facet("HTTP_STRING_MATCH", TYPE_PATTERN, TYPE_SCHEMA_TYPE),
        },
        Row {
            case: "a kind of check this service does not publish",
            operation: Operation::Create,
            body: create_body(
                "set-facets-ping",
                "<Type>PING</Type><IPAddress>192.0.2.81</IPAddress>",
            ),
            element: TYPE_ELEMENT,
            violation: pattern_facet("PING", TYPE_PATTERN, TYPE_SCHEMA_TYPE),
        },
    ]
}

#[tokio::test]
async fn a_body_value_outside_its_types_published_set_is_refused_by_the_parse() {
    let router = router();
    // One health check the update rows ADDRESS, so what refuses them is the parse rather
    // than the resource they name.
    let created = create_health_check(
        &router,
        "set-facets-subject",
        &alarm_reader_config("LastKnownStatus"),
    )
    .await;
    let subject = health_check_id(&created, "the health check the updates address");

    for row in refused_rows() {
        let uri = match row.operation {
            Operation::Create => "/2013-04-01/healthcheck".to_string(),
            Operation::Update => format!("/2013-04-01/healthcheck/{subject}"),
        };
        let reply: Reply = call(&router, "POST", &uri, &row.body).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, INVALID_INPUT),
            "case {:?}: expected 400 {INVALID_INPUT}, got {} with body {}",
            row.case,
            reply.status,
            reply.body
        );
        let expected = parse_failure(&row.body, row.element, &row.violation);
        let message = reply.first("Error/Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {:?}: expected the parse failure {expected:?}, got {message:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_request_the_parse_refused_records_nothing_for_itself() {
    // The state side of the same rule: a body the schema refuses never reaches the
    // operation, so every refused row above leaves the account exactly as it was. What is
    // read here is the service's own state through its own readers — the population
    // `GetHealthCheckCount` reports, the configuration `GetHealthCheck` holds for the check
    // the update rows address, and whether the reference a refused create carried is still
    // free to create one.
    let router = router();
    let created = create_health_check(
        &router,
        "set-facets-untouched-subject",
        &alarm_reader_config(SUBJECT_STATUS),
    )
    .await;
    let subject = health_check_id(&created, "the health check the updates address");
    let before = health_check_count(&router, "before any refused request").await;

    for row in refused_rows() {
        let uri = match row.operation {
            Operation::Create => "/2013-04-01/healthcheck".to_string(),
            Operation::Update => format!("/2013-04-01/healthcheck/{subject}"),
        };
        let reply: Reply = call(&router, "POST", &uri, &row.body).await;
        assert_eq!(
            reply.status, 400,
            "case {:?}: expected the request to be refused, got {} with body {}",
            row.case, reply.status, reply.body
        );
        let after = health_check_count(&router, row.case).await;
        assert_eq!(
            after, before,
            "case {:?}: a request refused while its body was parsed must record no health \
             check, expected the population to stay {before}, got {after}",
            row.case
        );
        let read = get_health_check(&router, &subject).await;
        let held = read
            .first(&format!("HealthCheckConfig/{STATUS_ELEMENT}"))
            .unwrap_or_default();
        assert_eq!(
            held, SUBJECT_STATUS,
            "case {:?}: a refused request must leave the health check it addressed holding \
             the status it was created with, got {held:?}; body {}",
            row.case, read.body
        );
    }

    // Nothing was recorded for a refused create, so the reference it carried is still
    // unused: repeating it with a value the set publishes creates the health check rather
    // than naming one that already exists.
    for row in refused_rows() {
        let Some(reference) = caller_reference_of(&row.body) else {
            continue;
        };
        let accepted =
            create_health_check(&router, reference, &alarm_reader_config("Healthy")).await;
        assert_eq!(
            accepted.status, 201,
            "case {:?}: the reference a refused create carried ({reference:?}) must still be \
             free, got {} with body {}",
            row.case, accepted.status, accepted.body
        );
        let id = health_check_id(&accepted, row.case);
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: the health check that reference created must read back, got {} with \
             body {}",
            row.case, read.status, read.body
        );
    }
}

#[tokio::test]
async fn every_published_status_is_parsed_and_stored() {
    // The other half of the rule for the member the report cited: each value the set
    // publishes satisfies the type's pattern, so the check is created with it — proved
    // by a READ rather than by the create's own answer.
    let router = router();
    for status in PUBLISHED_STATUSES {
        let created = create_health_check(
            &router,
            &format!("set-facets-published-{status}"),
            &alarm_reader_config(status),
        )
        .await;
        let id = health_check_id(&created, status);
        let read = get_health_check(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {status:?}: expected 200 from GetHealthCheck, got {} with body {}",
            read.status, read.body
        );
        let held = read
            .first(&format!("HealthCheckConfig/{STATUS_ELEMENT}"))
            .unwrap_or_default();
        assert_eq!(
            held, *status,
            "case {status:?}: expected the stored status to be the one declared, got \
             {held:?}; body {}",
            read.body
        );
    }
}

#[tokio::test]
async fn a_published_value_in_another_letter_case_is_parsed() {
    // What a pattern of case classes states that an enumeration would not: the value is
    // matched letter for letter in either case, so a published value spelled in another
    // case is not a document the parse refuses. Whether the OPERATION then accepts it is
    // the parameter validation's answer, not the schema's — so what is asserted here is
    // only that no parse failure is stated.
    let router = router();
    for value in ["HEALTHY", "healthy", "lastknownstatus", "LASTKNOWNSTATUS"] {
        let reply = call(
            &router,
            "POST",
            "/2013-04-01/healthcheck",
            &create_body(
                &format!("set-facets-case-{value}"),
                &alarm_reader_config(value),
            ),
        )
        .await;
        let message = reply.first("Error/Message").unwrap_or_default();
        assert!(
            !message.starts_with("Invalid XML ;"),
            "case {value:?}: a published value in another letter case satisfies the type's \
             pattern, so the parse must not refuse it, got {message:?}"
        );
    }
}
