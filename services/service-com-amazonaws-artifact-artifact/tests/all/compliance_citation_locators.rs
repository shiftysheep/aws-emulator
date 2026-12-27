// SPDX-License-Identifier: CC0-1.0

//! A compliance-inquiry citation LOCATES the published source its passage was quoted from.
//!
//! Every assertion goes over the router, so each case exercises routing, deserialization,
//! the handler, the persisted answer and serialization — the same path a client takes.
//!
//! The rule under test is the one `Citation`'s three members state
//! (`smithy_query(query="shape",shape="Citation")`: `sourceLabel` "Label identifying the
//! compliance source", `sourceContent` "Content text from the compliance source",
//! `sourceLink` "Link to the compliance source"): the three describe ONE published document
//! — the label names it by the locator it is published at, the content is a passage that
//! document publishes, and the link is that same locator. So a citation's link can never be
//! a page some other source is published at, and a reader following it reaches the material
//! the passage was quoted from.
//!
//! The rows are the published compliance material this service holds, read off the service's
//! own corpus rather than written out here: one case per published source, so the rule is
//! asserted over every kind of source the corpus holds (an article about one AWS service, a
//! product page, the framework every programme is assessed under, a programme FAQ, a
//! jurisdiction's assessment and the accessibility material) and not only over the one a
//! recorded answer happens to quote.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_artifact_artifact::state::{
    published_compliance_sources, ComplianceSource,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call, emulator, get, settled_inquiry_status, ENDPOINT};

/// The most passages one answer cites — the bound the answer plane states
/// (`crate::state::ANSWER_CITATION_CAPACITY`), spelled out here so a raised bound fails this
/// suite instead of redefining what it asserts.
const CITATION_CAPACITY: usize = 4;

/// Create one inquiry carrying `query` and answer the `InquiryId` it minted.
async fn submit(router: &MultiServiceRouter, case: &str, query: &str) -> String {
    let body = json!({ "name": "Citations", "inquiryContent": { "query": query } });
    let answer = call(
        router,
        "POST",
        "/v1/compliance-inquiry/create",
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answer.status, 202,
        "case {case:?}: the submission must be accepted, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["complianceInquirySummary"]["id"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the create must report an inquiry id, got {:?}",
                answer.body
            )
        })
        .to_string()
}

/// The citations one settled inquiry's first query reports.
///
/// The answer is released by the CLOCK, so this waits for that CONDITION through the
/// harness's poll rather than resting for a span.
async fn citations_of(router: &MultiServiceRouter, case: &str, inquiry_id: &str) -> Vec<Value> {
    let status = settled_inquiry_status(router, case, inquiry_id).await;
    assert_eq!(
        status, "COMPLETED",
        "case {case:?}: a submission carrying a query is processed, got {status:?}"
    );
    let answer = get(
        router,
        &format!("/v1/compliance-inquiry/listQueries?complianceInquiryId={inquiry_id}"),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: listing the inquiry's queries must succeed, got {} with {:?}",
        answer.status, answer.body
    );
    let queries = answer.body["queries"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        queries.len(),
        1,
        "case {case:?}: a submission of one query reports one record, got {queries:?}"
    );
    queries[0]["citations"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The source the corpus publishes at `locator`.
fn published<'sources>(
    sources: &'sources [ComplianceSource],
    case: &str,
    locator: &str,
) -> &'sources ComplianceSource {
    sources
        .iter()
        .find(|source| source.link == locator)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: a cited source must be one the corpus publishes, got {locator:?}"
            )
        })
}

#[tokio::test]
async fn a_cited_source_is_published_at_a_locator_of_its_own() {
    let sources = published_compliance_sources();
    assert!(
        !sources.is_empty(),
        "the service must hold published compliance material for an inquiry to be answered \
         out of, got none"
    );

    // The locator IDENTIFIES the source: two different published documents are published at
    // two different links, so no citation's link can be read as naming another source.
    for (position, source) in sources.iter().enumerate() {
        for other in sources.iter().skip(position + 1) {
            assert_ne!(
                source.link, other.link,
                "the corpus must publish each source at its own locator, got {:?} for both \
                 {:?} and {:?}",
                source.link, source.title, other.title
            );
        }
        assert!(
            source.link.starts_with("https://")
                && !source.link.contains(ENDPOINT)
                && !source.link.contains(['<', '>']),
            "case {:?}: a published source's locator must be an absolute published link and \
             not a read of this emulator, got {:?}",
            source.title,
            source.link
        );
        assert!(
            !source.passages.is_empty(),
            "case {:?}: a source an answer may quote must publish a passage, got none",
            source.title
        );
    }
}

/// The most words two passages of DIFFERENT published documents may open with in common.
///
/// A passage is one statement a document makes, and a citation names the document its passage
/// was READ OUT OF — so two rows whose passages open with the same dozen words in the same
/// order carry one statement twice, and a quote of it could be attributed to either document.
/// A shorter shared run is the register the material is written in (a statement about one AWS
/// service's posture opens the same way whichever service it is about), which is not one
/// document carrying another's text.
const SHARED_OPENING_LIMIT: usize = 12;

/// How many words `left` and `right` OPEN with in common — compared word by word, so spacing,
/// line wrapping and case cannot hide a statement carried twice, and a differing tail cannot
/// either.
fn shared_opening_words(left: &str, right: &str) -> usize {
    left.split_whitespace()
        .zip(right.split_whitespace())
        .take_while(|(left, right)| left.eq_ignore_ascii_case(right))
        .count()
}

#[test]
fn no_two_published_documents_carry_one_statement() {
    let sources = published_compliance_sources();

    // The measure is SENSITIVE to what this rule is about — a statement carried on into a
    // different tail, which is the form one document restating another's takes. The input is
    // built from the corpus itself rather than written out here, so this asserts the measure
    // and not a literal.
    let template = sources
        .iter()
        .flat_map(|source| source.passages.iter())
        .find(|passage| passage.split_whitespace().count() > SHARED_OPENING_LIMIT)
        .expect("the corpus publishes a passage longer than the shared-opening limit");
    let restated = format!("{template} It is stated by another document too.");
    let shared = shared_opening_words(template, &restated);
    assert!(
        shared > SHARED_OPENING_LIMIT,
        "the measure must catch a published statement carried on into another tail, got \
         {shared} shared words for {restated:?}"
    );

    // And no two rows of the corpus carry one statement, so the document a quote is
    // attributed to is the one that publishes it. Asserted over every PAIR of rows, so a row
    // that gains another document's statement fails here rather than silently in one answer.
    for (position, source) in sources.iter().enumerate() {
        for passage in &source.passages {
            for other in sources.iter().skip(position + 1) {
                for carried in &other.passages {
                    let shared = shared_opening_words(passage, carried);
                    assert!(
                        shared <= SHARED_OPENING_LIMIT,
                        "case {:?}: a statement belongs to the document that publishes it, but \
                         {:?} opens one of its own with the same {shared} words — got \
                         {passage:?} against {carried:?}",
                        source.title,
                        other.title
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn every_citation_triple_describes_one_published_source() {
    let router = emulator();
    let sources = published_compliance_sources();

    for source in &sources {
        // The query names what the document is about, which is how a client asks a question
        // such a document answers.
        let case = source.title.clone();
        let id = submit(&router, &case, &source.subject).await;
        let citations = citations_of(&router, &case, &id).await;

        assert!(
            !citations.is_empty() && citations.len() <= CITATION_CAPACITY,
            "case {case:?}: a query the corpus bears on must cite between one and \
             {CITATION_CAPACITY} passages, got {citations:?}"
        );

        for (index, citation) in citations.iter().enumerate() {
            let at = format!("{case:?} citation {index}");
            let source_label = citation["sourceLabel"].as_str().unwrap_or_else(|| {
                panic!("case {at}: a citation must label its source, got {citation:?}")
            });
            let source_content = citation["sourceContent"].as_str().unwrap_or_else(|| {
                panic!("case {at}: a citation must quote its source, got {citation:?}")
            });
            let source_link = citation["sourceLink"].as_str().unwrap_or_else(|| {
                panic!("case {at}: a citation must link to its source, got {citation:?}")
            });

            // One source: the label names the document the corpus publishes at that
            // locator, the content is a passage THAT document publishes, and the link is the
            // locator it is published at.
            let cited = published(&sources, &at, source_label);
            assert!(
                cited
                    .passages
                    .iter()
                    .any(|passage| passage == source_content),
                "case {at}: a citation must quote a passage its labelled source publishes, \
                 got {source_content:?} against {:?}",
                cited.passages
            );
            assert_eq!(
                source_link, cited.link,
                "case {at}: a citation's link must locate the source its label names and its \
                 content quotes, expected {:?}, got {source_link:?}",
                cited.link
            );
        }

        // The best-matching source leads the answer: the document the query is about is the
        // one its first citation quotes, named by the locator it is published at.
        let leading = citations[0]["sourceLabel"].as_str().unwrap_or_default();
        assert_eq!(
            leading, source.link,
            "case {case:?}: a query naming what one published document is about must be \
             answered out of that document first, expected {:?}, got {leading:?}",
            source.link
        );
    }
}
