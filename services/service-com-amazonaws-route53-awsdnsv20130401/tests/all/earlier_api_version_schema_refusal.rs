// SPDX-License-Identifier: CC0-1.0

//! What the request-schema refusal of an element an EARLIER API version does not define says.
//!
//! The rule under test: **a document sent at a published API version whose request schema does
//! not declare one of its elements is refused `InvalidInput` (HTTP 400) as the schema
//! violation itself — the parse failure, the position in the submitted body where the element
//! was found, the standard `cvc-complex-type.2.4.a` clause naming that element, AND the
//! clause naming what the schema admits in its place: each alternative qualified with the
//! document namespace of the version the request was sent at.** The alternatives are what tell
//! the caller what that version accepts instead, so the refusal is only actionable with them.
//!
//! The model carries the class alone (`ChangeResourceRecordSets` -> `InvalidInput` 400,
//! `smithy_query(query="operation",operation="ChangeResourceRecordSets")`); the wording is
//! recorded behaviour. The element and the alternatives come from
//! `service::api_version::ADDED_SINCE_THE_EARLIER_VERSIONS`, the one statement of what this
//! model's surface adds over the versions still served.
//!
//! The rows differ along what the rule generalises over: every published version EARLIER than
//! the modelled one (each has a namespace of its own, which the alternatives are qualified
//! with), where in the body the undefined element stands (which decides the position the
//! refusal names) and the modelled version itself, where the element IS defined and the same
//! document is served.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_route53_awsdnsv20130401::service::api_version::{
    ADDED_SINCE_THE_EARLIER_VERSIONS, EARLIER, MODELLED,
};

use crate::hosted_zone_records::{call, create_zone_ok, router, Reply};

/// The zone the batches below are submitted to.
const APEX: &str = "schema-refusal.example.com";

/// One `ChangeResourceRecordSetsRequest` carrying a `Failover` member, written in the document
/// namespace of the API version it is sent at — which is the namespace that version's schema
/// declares its elements in.
fn change_batch_at(version: &str, name: &str) -> String {
    format!(
        "<ChangeResourceRecordSetsRequest \
         xmlns=\"https://route53.amazonaws.com/doc/{version}/\"><ChangeBatch><Changes>\
         <Change><Action>CREATE</Action><ResourceRecordSet><Name>{name}</Name><Type>A</Type>\
         <SetIdentifier>standby</SetIdentifier><Failover>SECONDARY</Failover><TTL>60</TTL>\
         <ResourceRecords><ResourceRecord><Value>192.0.2.8</Value></ResourceRecord>\
         </ResourceRecords></ResourceRecordSet></Change></Changes></ChangeBatch>\
         </ChangeResourceRecordSetsRequest>"
    )
}

/// Submit one body to the record-set route of `zone_id` at the API version `version`.
async fn submit_at(
    router: &MultiServiceRouter,
    version: &str,
    zone_id: &str,
    body: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/{version}/hostedzone/{zone_id}/rrset/"),
        body,
    )
    .await
}

/// Where a validating parser reports the violation: the line the element ends on and the
/// column one past its start tag, which is where the parse had read up to.
///
/// Computed from the body the row submitted, so the position the refusal names is held
/// against the document rather than against a number written into the test. The bodies here
/// are one line, which is also how a client's SDK sends one.
fn position_of(body: &str, element: &str) -> (usize, usize) {
    let tag = format!("<{element}>");
    let opens_at = body
        .find(&tag)
        .unwrap_or_else(|| panic!("the body must carry {tag}; body {body}"));
    let consumed = opens_at + tag.len();
    let line = body[..consumed].matches('\n').count() + 1;
    let line_start = body[..consumed].rfind('\n').map_or(0, |at| at + 1);
    (line, body[line_start..consumed].chars().count() + 1)
}

/// The whole refusal a document carrying `element` at `(line, column)` earns at `version`.
fn expected_message(version: &str, element: &str, alternatives: &[&str], line: usize, column: usize) -> String {
    let namespace = format!("https://route53.amazonaws.com/doc/{version}/");
    let named: Vec<String> = alternatives
        .iter()
        .map(|alternative| format!("\"{namespace}\":{alternative}"))
        .collect();
    format!(
        "Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; \
         lineNumber: {line}; columnNumber: {column}; cvc-complex-type.2.4.a: Invalid content was \
         found starting with element '{element}'. One of '{{{}}}' is expected.",
        named.join(", ")
    )
}

#[tokio::test]
async fn an_element_an_earlier_schema_does_not_define_is_refused_with_the_expected_alternatives() {
    let router = router();
    let zone = create_zone_ok(&router, APEX, "schema-refusal-zone").await;
    let undefined = ADDED_SINCE_THE_EARLIER_VERSIONS
        .first()
        .expect("this model adds at least one element over the earlier versions");

    // Every version still served, each with its own document namespace — and, for one of them,
    // a second body that puts the element at another position, so the position the refusal
    // names is read off the document rather than fixed.
    let mut rows: Vec<(String, String)> = EARLIER
        .iter()
        .map(|version| ((*version).to_string(), format!("svc.{APEX}")))
        .collect();
    rows.push((
        EARLIER[0].to_string(),
        format!("a-much-longer-record-set-name.{APEX}"),
    ));
    for (version, name) in rows {
        let body = change_batch_at(&version, &name);
        let (line, column) = position_of(&body, undefined.element);
        let refused = submit_at(&router, &version, &zone, &body).await;
        let message = refused.first("Error/Message").unwrap_or_default();
        let expected = expected_message(&version, undefined.element, undefined.instead, line, column);
        assert_eq!(
            (refused.status, refused.error_code(), message),
            (400, "InvalidInput", expected.as_str()),
            "case {version:?} at {name:?}: expected 400 InvalidInput {expected:?}, got {} / {:?} \
             / {message:?}",
            refused.status,
            refused.error_code()
        );
    }

    // The modelled version DOES define the element, so the same document is served there —
    // which is what makes the refusal above about the version rather than about the member.
    let body = change_batch_at(MODELLED, &format!("svc.{APEX}"));
    let served = submit_at(&router, MODELLED, &zone, &body).await;
    assert_eq!(
        served.status, 200,
        "the modelled version defines the element, so the document is served, got {} with body \
         {}",
        served.status, served.body
    );
}
