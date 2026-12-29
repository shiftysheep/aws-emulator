// SPDX-License-Identifier: CC0-1.0

//! What is PER-OPERATION about the dial gate both batch operations share, held to one
//! statement of it — the gate's own — and that statement held to the code it describes.
//!
//! The RULE: a rule several operations share is stated where it is DECIDED, and what is
//! per-operation about it is enumerated there and only there; every other document that
//! mentions the gate points at that one statement instead of keeping a list of its own.
//! Two lists of one set drift apart one edit at a time, and each of them is read as
//! EXHAUSTIVE: a maintainer who trusts a short list concludes the handlers under it are
//! otherwise interchangeable and carries a change from one to the other, or drops from one
//! a step the list does not mention.
//!
//! Three readings, each over a table that spans what the rule generalises over:
//!
//! * [`the_gates_own_doc_states_every_per_operation_item`] — every item of the set is in
//!   the one statement, so an item the handlers differ in cannot go unstated;
//! * [`every_stated_per_operation_item_is_per_operation_in_the_code`] — each item the
//!   statement claims is per-operation IS, read off the two handlers' own source: the step
//!   one runs and the other has no counterpart for, or the differently spelled thing each
//!   reaches for;
//! * [`no_document_outside_the_gate_restates_the_set`] — every other document that mentions
//!   the gate names it and carries none of the phrases the enumeration is written with.
//!
//! Nothing of the enumeration is restated here: each row names the item, the phrase the one
//! statement has to carry for it, and the symbol each handler reaches for, and both sides
//! are read off the source this suite was compiled from.
//!
//! The suite reads source text only: it drives no request, so it owns no harness. What the
//! handlers DO with these differences is driven over the wire by
//! `instance_onboarding_tags_and_outbound_requests.rs`, `profile_outbound_requests.rs`,
//! `task_creation_needs_a_flow_or_template.rs` and `double_encoded_refusal_document.rs`,
//! and the gate they share by `outbound_batch_is_one_rule.rs`.

/// The source of this service's store, which holds the gate and its one statement.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// The source of the dial batch handler.
const DIAL_SOURCE: &str = include_str!("../../src/ops/put_outbound_request_batch.rs");

/// The source of the profile batch handler.
const PROFILE_SOURCE: &str = include_str!("../../src/ops/put_profile_outbound_request_batch.rs");

/// The source of the refusal layer, which keys the double-encoded envelope on an operation.
const VALIDATION_SOURCE: &str = include_str!("../../src/service/validation.rs");

/// The signature the one statement sits above.
const GATE_SIGNATURE: &str = "pub fn dialable_campaign(";

/// One item of the per-operation set: the difference itself, the phrase the gate's own
/// statement has to carry for it, and the symbol each handler reaches for — `None` where
/// that handler has no counterpart at all.
#[derive(Debug, Clone, Copy)]
struct PerOperation {
    /// Named in every assertion, so a failure says which item drifted.
    item: &'static str,
    /// The wording the one statement carries for it. Read out of that statement; never a
    /// second copy of the list, since one row is one item.
    stated_as: &'static str,
    /// What the dial handler's source shows for it.
    dial: Option<&'static str>,
    /// What the profile handler's source shows for it.
    profile: Option<&'static str>,
}

/// Every way the two batch handlers differ around the gate they share, each row read off
/// their sources: the two input-validation and per-request gates only the dial batch runs
/// (source: the call sites of `crate::state`'s shared checks in `src/ops`), the buffer each
/// writes, the failure catalog each reports a per-request outcome through (the model's own
/// `FailureCode` and `ProfileOutboundRequestFailureCode`, as `FAILURE_CODE_VALUES` and
/// `PROFILE_OUTBOUND_REQUEST_FAILURE_CODE_VALUES` render them), and the error enum each maps
/// a rejection into. The envelope the refusal body is encoded in is the one item whose
/// evidence sits in neither handler, so it is read in
/// [`only_the_dial_batchs_refusal_body_is_double_encoded`].
const PER_OPERATION: &[PerOperation] = &[
    PerOperation {
        item: "the input validation run over the requests before the campaign is resolved",
        stated_as: "input validation it runs over the requests",
        dial: Some("channel_subtype_parameters_violation"),
        profile: None,
    },
    PerOperation {
        item: "the per-request gate on the channels the campaign is configured for",
        stated_as: "the channels the campaign is configured for",
        dial: Some("dials_requested_channel"),
        profile: None,
    },
    PerOperation {
        item: "the per-request gate on what the contact asked for cannot be created without",
        stated_as: "cannot be created without",
        dial: Some("request_names_what_its_contact_needs"),
        profile: None,
    },
    PerOperation {
        item: "the buffer the batch is taken into",
        stated_as: "which buffer it writes",
        dial: Some("store.take_outbound_request("),
        profile: Some("store.take_profile_outbound_request("),
    },
    PerOperation {
        item: "the failure catalog a per-request outcome is reported through",
        stated_as: "per-request failure catalog",
        dial: Some("\"BufferLimitExceeded\".to_string()"),
        profile: Some("\"Conflict\".to_string()"),
    },
    PerOperation {
        item: "the mapping from a rejection to the error variant the model declares",
        stated_as: "error variant its own model declares",
        dial: Some("PutOutboundRequestBatchErrorModeled::ConflictException"),
        profile: Some("PutProfileOutboundRequestBatchErrorModeled::ConflictException"),
    },
    PerOperation {
        item: "the envelope the refusal body is encoded in",
        stated_as: "envelope its own refusal body is encoded in",
        // Keyed on the operation in the refusal layer rather than in either handler, so the
        // handlers show nothing for it and the asymmetry is read where it is decided.
        dial: None,
        profile: None,
    },
];

/// The phrases the enumeration is written with. A document other than the gate's own that
/// carries one of these is keeping a second list of the set.
const ENUMERATION_PHRASES: &[&str] = &[
    "differ only",
    "keeps only",
    "per-request failure catalog",
    "which buffer",
    "operation's own is",
];

/// Every document of this crate, other than the gate's own statement, that mentions the
/// gate: the two handlers whole (headers and body comments alike) and the two types beside
/// the gate whose docs send a reader to it.
fn documents_that_mention_the_gate() -> Vec<(&'static str, String)> {
    vec![
        (
            "src/ops/put_outbound_request_batch.rs",
            DIAL_SOURCE.to_string(),
        ),
        (
            "src/ops/put_profile_outbound_request_batch.rs",
            PROFILE_SOURCE.to_string(),
        ),
        (
            "src/state.rs: the doc of DialRejected",
            doc_above(STATE_SOURCE, "pub enum DialRejected {"),
        ),
        (
            "src/state.rs: the doc of CampaignState::takes_outbound_requests",
            doc_above(STATE_SOURCE, "pub fn takes_outbound_requests("),
        ),
    ]
}

/// The doc comment printed directly above the line of `source` that carries `signature`,
/// its markers and indentation taken off and its lines joined, so a statement that wraps
/// over several lines is read as the one sentence it is. Empty when the signature is not
/// there or carries no doc at all.
fn doc_above(source: &str, signature: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let Some(index) = lines.iter().position(|line| line.contains(signature)) else {
        return String::new();
    };
    let mut doc: Vec<String> = Vec::new();
    for line in lines[..index].iter().rev() {
        let trimmed = line.trim_start();
        if let Some(body) = trimmed.strip_prefix("///") {
            doc.push(body.strip_prefix(' ').unwrap_or(body).to_string());
            continue;
        }
        // An attribute or a derive sits between a doc and its item; anything else ends the
        // run.
        if trimmed.starts_with("#[") || trimmed.starts_with("#!") {
            continue;
        }
        break;
    }
    doc.reverse();
    doc.join(" ")
}

/// The gate's own statement of the set.
fn gate_statement() -> String {
    doc_above(STATE_SOURCE, GATE_SIGNATURE)
}

/// The items `statement` does not state, by the wording each is stated with.
fn unstated_items(statement: &str, items: &[PerOperation]) -> Vec<&'static str> {
    items
        .iter()
        .filter(|row| !statement.contains(row.stated_as))
        .map(|row| row.item)
        .collect()
}

/// The enumeration phrases `document` carries, i.e. the ways it keeps a second list.
fn restatements(document: &str) -> Vec<&'static str> {
    ENUMERATION_PHRASES
        .iter()
        .copied()
        .filter(|phrase| document.contains(phrase))
        .collect()
}

/// The gate's own statement names every item of the per-operation set, so an item the two
/// handlers differ in cannot be left out of the one place that enumerates them.
#[test]
fn the_gates_own_doc_states_every_per_operation_item() {
    let statement = gate_statement();
    assert!(
        !statement.is_empty(),
        "case \"the gate's own doc\": expected {GATE_SIGNATURE:?} to carry a doc comment, got \
         none"
    );
    let unstated = unstated_items(&statement, PER_OPERATION);
    assert!(
        unstated.is_empty(),
        "case \"the gate's own doc\": expected it to state every per-operation item, got \
         {unstated:?} unstated"
    );
}

/// Every item the statement claims is per-operation is per-operation in the CODE: the step
/// one handler runs and the other has no counterpart for is in that handler's source alone,
/// and the thing both reach for under different spellings is spelled its own way in each.
#[test]
fn every_stated_per_operation_item_is_per_operation_in_the_code() {
    for row in PER_OPERATION {
        for (side, own, source, other, other_name) in [
            (
                "PutOutboundRequestBatch",
                row.dial,
                DIAL_SOURCE,
                PROFILE_SOURCE,
                "PutProfileOutboundRequestBatch",
            ),
            (
                "PutProfileOutboundRequestBatch",
                row.profile,
                PROFILE_SOURCE,
                DIAL_SOURCE,
                "PutOutboundRequestBatch",
            ),
        ] {
            let Some(symbol) = own else { continue };
            let case = format!("{}, as {side} shows it", row.item);
            assert!(
                source.contains(symbol),
                "case {case:?}: expected {side}'s source to reach for {symbol:?}, got no \
                 occurrence of it"
            );
            assert!(
                !other.contains(symbol),
                "case {case:?}: expected {symbol:?} to be this operation's own, got it in \
                 {other_name}'s source too"
            );
        }
    }
}

/// The one item neither handler's source shows: the envelope a refusal body is encoded in,
/// keyed in the refusal layer on the dial batch alone — so the gate's statement of it is
/// about this crate and not about one handler's wording.
#[test]
fn only_the_dial_batchs_refusal_body_is_double_encoded() {
    let keyed = doc_above(VALIDATION_SOURCE, "DOUBLE_ENCODED_REFUSAL_OPERATION: &str");
    assert!(
        !keyed.is_empty(),
        "case \"the double-encoded envelope\": expected the refusal layer to document the \
         operation it keys the envelope on, got no doc"
    );
    let declaration = VALIDATION_SOURCE
        .lines()
        .find(|line| line.contains("DOUBLE_ENCODED_REFUSAL_OPERATION: &str ="))
        .unwrap_or_default();
    assert!(
        declaration.contains("\"PutOutboundRequestBatch\""),
        "case \"the double-encoded envelope\": expected it keyed on the dial batch, got \
         {declaration:?}"
    );
    assert!(
        !declaration.contains("\"PutProfileOutboundRequestBatch\""),
        "case \"the double-encoded envelope\": expected the profile batch not to be the \
         operation it is keyed on, got {declaration:?}"
    );
}

/// Every other document that mentions the gate sends the reader to it and keeps no list of
/// its own, so there is one statement of the set to hold true.
#[test]
fn no_document_outside_the_gate_restates_the_set() {
    for (document, text) in documents_that_mention_the_gate() {
        assert!(
            text.contains("dialable_campaign"),
            "case {document:?}: expected it to name the gate it is read beside, got a text \
             that does not mention it"
        );
        let restated = restatements(&text);
        assert!(
            restated.is_empty(),
            "case {document:?}: expected the per-operation set to be stated only where the \
             gate is, got it restated with {restated:?}"
        );
    }
}

/// The reading itself, over fabricated documents that each differ from an agreeing one in
/// ONE way — so the three readings above are assertions and not artefacts of checks that
/// pass everything.
#[test]
fn the_reading_answers_an_omission_and_a_second_list() {
    let items: &[PerOperation] = &[
        PerOperation {
            item: "the buffer",
            stated_as: "which buffer it writes",
            dial: None,
            profile: None,
        },
        PerOperation {
            item: "the catalog",
            stated_as: "per-request failure catalog",
            dial: None,
            profile: None,
        },
    ];
    let complete = "what belongs to the caller is which buffer it writes and the \
                    per-request failure catalog it reports through";
    let partial = "what belongs to the caller is which buffer it writes";

    // (the case, the statement read, how many items it leaves unstated)
    let statements = [
        ("a statement naming every item", complete, 0),
        ("a statement one item short", partial, 1),
        ("a statement of nothing at all", "it decides the campaign", 2),
    ];
    for (case, statement, expected) in statements {
        let unstated = unstated_items(statement, items);
        assert_eq!(
            unstated.len(),
            expected,
            "case {case:?}: expected {expected} unstated item(s), got {unstated:?}"
        );
    }

    // (the case, the document read, how many second-list phrases it carries)
    let documents = [
        (
            "a document that only points at the gate",
            "the gate is `dialable_campaign`, which states what is per-operation",
            0,
        ),
        (
            "a document that restates one item",
            "it keeps its own per-request failure catalog",
            1,
        ),
        (
            "a document that claims the set is exhausted",
            "the two differ only in which buffer they write",
            2,
        ),
    ];
    for (case, document, expected) in documents {
        let restated = restatements(document);
        assert_eq!(
            restated.len(),
            expected,
            "case {case:?}: expected {expected} restatement(s), got {restated:?}"
        );
    }

    // A doc comment is read off the item it is printed above, attributes and all, and a
    // signature the source does not carry reads as no doc rather than as someone else's.
    let fabricated = concat!(
        "/// the doc of the item below,\n",
        "/// stated over two lines.\n",
        "#[derive(Debug)]\n",
        "pub fn the_item(&self) -> bool {\n",
        "    true\n",
        "}\n",
    );
    assert_eq!(
        doc_above(fabricated, "pub fn the_item("),
        "the doc of the item below, stated over two lines.",
        "case \"a doc printed above an item\": expected both lines joined, got {:?}",
        doc_above(fabricated, "pub fn the_item(")
    );
    assert_eq!(
        doc_above(fabricated, "pub fn no_such_item("),
        "",
        "case \"a signature the source does not carry\": expected no doc at all, got {:?}",
        doc_above(fabricated, "pub fn no_such_item(")
    );
}
