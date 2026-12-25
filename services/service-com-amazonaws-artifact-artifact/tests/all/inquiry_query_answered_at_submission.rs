// SPDX-License-Identifier: CC0-1.0

//! A compliance inquiry's queries are ANSWERED WHERE THEY ARE SUBMITTED, end to end over
//! HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rule under test is one rule, asserted over a set of submissions:
//!
//! * `CreateComplianceInquiry` carries the content a query is answered from, and the
//!   retrieval over the published compliance material runs on that call, so the FIRST read
//!   of the inquiry's queries — taken with no wait at all — already reports one
//!   `QuerySummary` per unit of work the content submitted, numbered from 1, each in its
//!   terminal `status`/`statusMessage` pair and carrying the `response` the retrieval
//!   produced together with the `citations` naming where those passages are published. A
//!   query is not a resource any call of this API returns in a non-terminal status, so
//!   nothing is reported as still being worked on after the work is done.
//! * The INQUIRY that owns the queries keeps its own transition: the create returns it
//!   non-terminal, so that first read still reports it `PROCESSING`, and it reaches a
//!   terminal status when the clock makes it due.
//! * Reading changes nothing: the records a later read reports are the records the first
//!   read reported, the answers included.
//!
//! The rows differ along what the rule generalises over: the FORM of the submitted content
//! (a single text query versus an uploaded document, processed section by section), how
//! many sections a document names, and whether the published material bears on the
//! submitted text at all.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator, get, get_compliance_inquiry_metadata, settled_inquiry_status, Answer,
    INQUIRY_PROCESSING,
};
use bytes::Bytes;

/// The `QueryStatus`/`QueryStatusMessage` pair a query whose processing is over reports.
/// Spelled out here rather than imported from the crate so a changed constant fails this
/// suite instead of redefining what it asserts
/// (`smithy_query(query="shape",shape="QueryStatus")` and
/// `smithy_query(query="shape",shape="QueryStatusMessage")`).
const QUERY_TERMINAL: (&str, &str) = ("COMPLETED", "Query processing is complete.");

/// `InquiryStatusMessage`'s value an inquiry still being processed reports
/// (`smithy_query(query="shape",shape="InquiryStatusMessage")`).
const INQUIRY_IN_PROGRESS: &str = "Compliance inquiry processing is in-progress.";

/// Base64 of an uploaded document's bytes, as restJson1 carries a blob.
const FILE_CONTENT: &str = "cXVlc3Rpb25uYWlyZQ==";

/// One submission and what the first read of its queries must report.
struct Case {
    label: &'static str,
    body: Value,
    /// The `query` each reported record must carry, in `queryIdentifier` order: the
    /// submitted query for a text submission, and one per unit of work an upload is
    /// processed in — the sections it names, or the document as a whole under the
    /// submitted title.
    reported: Vec<&'static str>,
    /// Text a citation of the answer must quote or name, for a submission the published
    /// material bears on; `None` for one it holds nothing bearing on, which is answered
    /// with no `response` and no `citations` at all.
    cited: Option<&'static str>,
}

fn text_body(name: &str, query: &str) -> Value {
    json!({ "name": name, "inquiryContent": { "query": query } })
}

fn file_body(name: &str, sections: &[&str]) -> Value {
    let mut file = json!({ "content": FILE_CONTENT });
    if !sections.is_empty() {
        file["fileSections"] = json!(sections);
    }
    json!({ "name": name, "inquiryContent": { "fileContent": file } })
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a text query the published material bears on",
            body: text_body(
                "Storage compliance",
                "Which compliance programs cover Amazon S3?",
            ),
            reported: vec!["Which compliance programs cover Amazon S3?"],
            cited: Some("Amazon S3"),
        },
        Case {
            label: "a text query about an assessment programme",
            body: text_body(
                "Card data",
                "Is AWS assessed under the Payment Card Industry Data Security Standard?",
            ),
            reported: vec![
                "Is AWS assessed under the Payment Card Industry Data Security Standard?",
            ],
            cited: Some("Payment Card Industry"),
        },
        Case {
            label: "a text query no published source bears on",
            body: text_body("Unrelated", "Zyzzyva quuxly frobnicates vorpal snicksnack"),
            reported: vec!["Zyzzyva quuxly frobnicates vorpal snicksnack"],
            cited: None,
        },
        Case {
            label: "an uploaded document naming two sections",
            body: file_body(
                "Annual audit workbook",
                &["Shared responsibility model", "Information security management"],
            ),
            reported: vec!["Shared responsibility model", "Information security management"],
            cited: Some("responsibility"),
        },
        Case {
            label: "an uploaded document naming no section",
            body: file_body("AWS Artifact compliance reports", &[]),
            reported: vec!["AWS Artifact compliance reports"],
            cited: Some("AWS Artifact"),
        },
    ]
}

/// Create one inquiry and answer the `InquiryId` it minted.
async fn create(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let created = call(
        router,
        "POST",
        "/v1/compliance-inquiry/create",
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        created.status, 202,
        "case {case:?}: the create must be accepted, got {} with {:?}",
        created.status, created.body
    );
    created.body["complianceInquirySummary"]["id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the create must report an inquiry id, got {:?}", created.body)
        })
        .to_string()
}

/// `ListComplianceInquiryQueries` for one inquiry.
async fn list_queries(router: &MultiServiceRouter, case: &str, inquiry_id: &str) -> Answer {
    let listed = get(
        router,
        &format!("/v1/compliance-inquiry/listQueries?complianceInquiryId={inquiry_id}"),
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: listing an inquiry's queries must succeed, got {} with {:?}",
        listed.status, listed.body
    );
    listed
}

/// The `queries` a listing reported.
fn records(answer: &Answer) -> Vec<Value> {
    answer.body["queries"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn the_first_read_of_a_submitted_query_reports_its_answer() {
    for case in cases() {
        let label = case.label;
        // One emulator per case, so what one case waits out cannot decide what another
        // observes.
        let router = emulator();
        let id = create(&router, label, &case.body).await;

        // No wait: this is the read a client takes straight after the create.
        let first = list_queries(&router, label, &id).await;
        let reported = records(&first);
        assert_eq!(
            reported.len(),
            case.reported.len(),
            "case {label:?}: expected one QuerySummary per unit of work the content \
             submitted ({}), got {:?}",
            case.reported.len(),
            first.body["queries"]
        );
        assert!(
            first.body["nextToken"].is_null(),
            "case {label:?}: one page holds every query, so no nextToken is owed, got {:?}",
            first.body["nextToken"]
        );

        for (position, (record, expected_text)) in
            reported.iter().zip(&case.reported).enumerate()
        {
            let identifier = i64::try_from(position).expect("a row index fits in i64") + 1;
            assert_eq!(
                record["queryIdentifier"].as_i64(),
                Some(identifier),
                "case {label:?}: queries are numbered sequentially within the inquiry, \
                 expected {identifier}, got {record:?}"
            );
            assert_eq!(
                record["query"].as_str(),
                Some(*expected_text),
                "case {label:?}: query {identifier} must report the handle the submission \
                 gave its unit of work, expected {expected_text:?}, got {record:?}"
            );
            assert_eq!(
                (record["status"].as_str(), record["statusMessage"].as_str()),
                (Some(QUERY_TERMINAL.0), Some(QUERY_TERMINAL.1)),
                "case {label:?}: query {identifier} was answered where it was submitted, so \
                 its first read reports {QUERY_TERMINAL:?}, got {record:?}"
            );

            // The answer travels as one: the citations ARE what the response is made of.
            let response = record["response"].as_str();
            let citations = record["citations"].as_array();
            assert_eq!(
                response.is_some(),
                citations.is_some(),
                "case {label:?}: query {identifier} reports a response and the citations \
                 supporting it together, got response {:?} and citations {:?}",
                record["response"],
                record["citations"]
            );
            match case.cited {
                None => assert!(
                    response.is_none(),
                    "case {label:?}: query {identifier} is answered out of material the \
                     corpus does not hold, so no response is reported, got {record:?}"
                ),
                Some(_) => assert!(
                    response.is_some(),
                    "case {label:?}: query {identifier} must report the answer the retrieval \
                     produced for it, got {record:?}"
                ),
            }
            if let (Some(response), Some(citations)) = (response, citations) {
                assert!(
                    !citations.is_empty(),
                    "case {label:?}: query {identifier} reports the sources its answer was \
                     drawn from, got {record:?}"
                );
                for citation in citations {
                    let source_content = citation["sourceContent"].as_str().unwrap_or_default();
                    let source_label = citation["sourceLabel"].as_str().unwrap_or_default();
                    let source_link = citation["sourceLink"].as_str().unwrap_or_default();
                    assert!(
                        response.contains(source_content),
                        "case {label:?}: query {identifier}'s response is the passages its \
                         citations quote, so it must carry {source_content:?}, got \
                         {response:?}"
                    );
                    assert_eq!(
                        source_link, source_label,
                        "case {label:?}: query {identifier} names one published source, so \
                         its label and its link are the locator that source is published \
                         at, got {source_label:?} and {source_link:?}"
                    );
                    assert!(
                        source_link.starts_with("https://"),
                        "case {label:?}: query {identifier} must link to where its source is \
                         published, got {source_link:?}"
                    );
                }
            }
        }

        // The named material is cited by one of the inquiry's queries.
        if let Some(expected) = case.cited {
            assert!(
                reported.iter().any(|record| {
                    record["citations"]
                        .as_array()
                        .is_some_and(|citations| {
                            citations.iter().any(|citation| {
                                citation["sourceLabel"]
                                    .as_str()
                                    .unwrap_or_default()
                                    .contains(expected)
                                    || citation["sourceContent"]
                                        .as_str()
                                        .unwrap_or_default()
                                        .contains(expected)
                            })
                        })
                }),
                "case {label:?}: the submission must be answered out of material naming \
                 {expected:?}, got {:?}",
                first.body["queries"]
            );
        }

        // The inquiry that owns the queries keeps its own clock-owed transition: the create
        // answered it non-terminal, and the read above left it there.
        let pending = get_compliance_inquiry_metadata(&router, &id).await;
        assert_eq!(
            (
                pending.body["complianceInquiryDetail"]["status"].as_str(),
                pending.body["complianceInquiryDetail"]["statusMessage"].as_str(),
            ),
            (Some(INQUIRY_PROCESSING), Some(INQUIRY_IN_PROGRESS)),
            "case {label:?}: reading the queries must leave the inquiry in the status the \
             create answered with, got {:?}",
            pending.body
        );

        // Once the inquiry's own processing is due — polled for the CONDITION, never a
        // fixed wait — the query records are the ones the first read reported.
        let settled = settled_inquiry_status(&router, label, &id).await;
        assert_ne!(
            settled, INQUIRY_PROCESSING,
            "case {label:?}: the inquiry must reach a terminal status, got {settled:?}"
        );
        let again = list_queries(&router, label, &id).await;
        assert_eq!(
            again.body, first.body,
            "case {label:?}: a read changes nothing a later caller sees, expected {:?}, got \
             {:?}",
            first.body, again.body
        );
    }
}
