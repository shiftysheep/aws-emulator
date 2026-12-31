// SPDX-License-Identifier: CC0-1.0

//! What a handler's module header says about the payer-account gate, checked against the
//! seam the crate decides it in and against the answer the wire gives.
//!
//! RULE under test: the payer-account authorization gate is decided ONCE, on the
//! service's dispatch path, from the one list of operations it does not cover
//! (`crate::service::PAYER_UNGATED_OPERATIONS`) and the predicate
//! `crate::state::caller_is_payer_account`; so a handler module header that speaks about
//! that gate must name that live seam and state this operation's standing on it —
//! gated or not gated — and the standing it states must be the standing the service
//! serves. A header may not describe the gate as an outstanding gap of the service (a
//! missing refusal "tracked by its own issue"): a reader who believes that adds a second,
//! per-handler gate beside the one the dispatch path already runs, or drops the operation
//! from the pre-handler table on the belief that nothing depends on it.
//!
//! The rows span what the rule generalises over rather than one handler: EVERY operation
//! file whose hand-written header speaks about the gate is a row (the row set is read
//! from `src/ops/`, not spelled here), both arms of the gate appear among them (an
//! operation the live list gates and operations it exempts), and each row is driven over
//! the wire by both callers the gate distinguishes — a caller the store records as the
//! organization's payer account and a caller it does not.
//!
//! The behaviour this suite re-reads is
//! `tests/all/payer_account_gate.rs`'s subject, and its harness is reused from there
//! rather than stood up again; what is new here is the agreement between a handler's own
//! documentation and that behaviour, which no other suite reads.

use crate::payer_account_gate::{assert_denied, error_code, Emulator};
use crate::tagging_surface::encode_label;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// The operations the service does NOT gate, read from the live constant the dispatch
/// path is built from — so this suite cannot drift from the seam it checks.
const UNGATED_OPERATIONS: &[&str] =
    service_com_amazonaws_billingconductor_awsbillingconductor::service::PAYER_UNGATED_OPERATIONS;

/// The seam a header that speaks about the gate must name: the one list the pre-handler
/// table is wired from.
const SEAM: &str = "crate::service::PAYER_UNGATED_OPERATIONS";

/// How a header states that this operation IS on the gate, lower-cased.
const GATED_PHRASE: &str = "is payer-account-gated";

/// How a header states that this operation is NOT on the gate, lower-cased — the wording
/// the tagging handlers already carry. It is not a substring of [`GATED_PHRASE`] nor the
/// reverse, so a header carries at most one of the two.
const UNGATED_PHRASE: &str = "is not payer-account-gated";

/// A pattern-conforming resource ARN of this service that names nothing: the gate is
/// decided from the CALLER, so what a request points at cannot change the row's answer.
const UNKNOWN_RESOURCE_ARN: &str =
    "arn:aws:billingconductor::000000000000:billinggroup/ABCDEFGHIJKL";

/// This crate's `src/ops/` directory — the handlers whose headers are the subject.
fn ops_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/ops")
}

/// The HAND-WRITTEN part of a handler's module header: its `//!` lines up to the
/// `@generated` marker the scaffold's model-derived section opens with. The generated
/// section lists `AccessDeniedException` for every operation of this service, so only the
/// part a maintainer wrote can assert anything about the gate.
fn hand_written_header(source: &str) -> String {
    let mut text = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        match trimmed.strip_prefix("//!") {
            Some(rest) => {
                if rest.contains("@generated") {
                    break;
                }
                text.push(' ');
                text.push_str(rest.trim());
            }
            // The license header and the blank line under it precede the module header.
            None if trimmed.is_empty() || trimmed.starts_with("//") => continue,
            // The first item ends the module header.
            None => break,
        }
    }
    text
}

/// The operation a handler file serves, taken from the `@op` line its header opens with.
fn operation_name(source: &str, file: &str) -> String {
    source
        .lines()
        .find_map(|line| {
            line.trim_start()
                .strip_prefix("//!")
                .and_then(|rest| rest.trim().strip_prefix("@op "))
                .map(|name| name.trim().to_string())
        })
        .unwrap_or_else(|| panic!("{file}: no `//! @op <Operation>` line in the module header"))
}

/// Whether a hand-written header speaks about the payer-account gate at all: it names the
/// gate, the seam that decides it, or the refusal the gate answers with. A header that
/// merely mentions the payer account in another sense (the consolidated billing family's
/// roster, say) says nothing about authorization and is not a row.
fn speaks_about_the_gate(header: &str) -> bool {
    let lower = header.to_ascii_lowercase();
    lower.contains("payer")
        && (lower.contains("payer-account-gated")
            || header.contains("PAYER_UNGATED_OPERATIONS")
            || header.contains("caller_is_payer_account")
            || header.contains("AccessDeniedException"))
}

/// Every handler whose hand-written header speaks about the gate, as
/// `operation -> (file name, header)`.
fn headers_about_the_gate() -> BTreeMap<String, (String, String)> {
    let mut rows = BTreeMap::new();
    let entries = std::fs::read_dir(ops_dir()).expect("read src/ops");
    for entry in entries {
        let path = entry.expect("an entry of src/ops").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let file = path
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a handler file name")
            .to_string();
        if file == "mod.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("read {file}"));
        let header = hand_written_header(&source);
        if !speaks_about_the_gate(&header) {
            continue;
        }
        let operation = operation_name(&source, &file);
        rows.insert(operation, (file, header));
    }
    rows
}

/// The standing a header states, or `None` when it states neither.
fn stated_standing(header: &str) -> Option<bool> {
    let lower = header.to_ascii_lowercase();
    match (
        lower.contains(GATED_PHRASE),
        lower.contains(UNGATED_PHRASE),
    ) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// RULE, documentation half: a handler header that speaks about the gate names the live
/// seam, states this operation's standing on it, and that standing is the one the live
/// list gives — no header asserts the gate is a gap of the service.
#[test]
fn every_handler_header_about_the_payer_gate_names_the_live_seam_and_its_real_standing() {
    let rows = headers_about_the_gate();
    assert!(
        !rows.is_empty(),
        "expected at least one handler header to speak about the payer-account gate, found \
         none under {:?} — the row set is read from the handlers, so an empty set means the \
         reader broke, not that the rule holds",
        ops_dir()
    );

    for (operation, (file, header)) in &rows {
        let case = format!("{file} ({operation})");
        assert!(
            !header.contains("tracked by its own issue"),
            "case {case:?}: the header calls the payer-account gate an outstanding gap of this \
             service, but the crate decides it on the dispatch path; expected the header to \
             name {SEAM}, got {header:?}"
        );
        assert!(
            header.contains(SEAM),
            "case {case:?}: expected the header to name the live seam {SEAM}, got {header:?}"
        );
        let gated = UNGATED_OPERATIONS.contains(&operation.as_str());
        let stated = stated_standing(header);
        assert!(
            stated.is_some(),
            "case {case:?}: expected the header to state the operation's standing on the gate \
             ({GATED_PHRASE:?} or {UNGATED_PHRASE:?}), got {header:?}"
        );
        assert_eq!(
            stated,
            Some(!gated),
            "case {case:?}: the header states payer-gated={:?} while {SEAM} gives payer-gated={}",
            stated,
            !gated
        );
    }

    let standings: Vec<bool> = rows
        .keys()
        .map(|operation| !UNGATED_OPERATIONS.contains(&operation.as_str()))
        .collect();
    assert!(
        standings.contains(&true) && standings.contains(&false),
        "expected the headers that speak about the gate to span both arms of it, got {:?}",
        rows.keys().collect::<Vec<_>>()
    );
}

/// One model-conforming request per operation whose header speaks about the gate: nothing
/// in it breaks a constraint the model declares, so the request reaches the gate and the
/// gate is what decides it.
fn probe_requests() -> BTreeMap<&'static str, (&'static str, String, Option<Value>)> {
    let mut probes: BTreeMap<&'static str, (&'static str, String, Option<Value>)> = BTreeMap::new();
    probes.insert(
        "CreatePricingRule",
        (
            "POST",
            "/create-pricing-rule".to_string(),
            Some(json!({
                "Name": "HeaderAgreementRule",
                "Scope": "GLOBAL",
                "Type": "MARKUP",
                "ModifierPercentage": 1.5,
            })),
        ),
    );
    probes.insert(
        "TagResource",
        (
            "POST",
            format!("/tags/{}", encode_label(UNKNOWN_RESOURCE_ARN)),
            Some(json!({ "Tags": { "Team": "billing" } })),
        ),
    );
    probes.insert(
        "UntagResource",
        (
            "DELETE",
            format!(
                "/tags/{}?tagKeys={}",
                encode_label(UNKNOWN_RESOURCE_ARN),
                encode_label("Team")
            ),
            None,
        ),
    );
    probes.insert(
        "ListTagsForResource",
        (
            "GET",
            format!("/tags/{}", encode_label(UNKNOWN_RESOURCE_ARN)),
            None,
        ),
    );
    probes
}

/// RULE, behaviour half: the standing each header states is the standing the service
/// SERVES — a caller the store does not record as the payer account is answered the 403
/// `AccessDeniedException` denial for every operation the header calls gated, and is
/// answered by resource resolution for every operation it calls ungated; the payer account
/// is denied neither.
#[tokio::test]
async fn the_wire_answers_every_documented_payer_standing() {
    let rows = headers_about_the_gate();
    let probes = probe_requests();

    for (operation, (file, header)) in &rows {
        let gated = !UNGATED_OPERATIONS.contains(&operation.as_str());
        assert_eq!(
            stated_standing(header),
            Some(gated),
            "{file}: this suite's documentation half owns the header wording"
        );
        let (method, path, body) = probes.get(operation.as_str()).unwrap_or_else(|| {
            panic!(
                "{file} ({operation}): this handler's header speaks about the payer-account \
                 gate, so the suite needs a model-conforming probe request for {operation}"
            )
        });

        for payer in [false, true] {
            let em = if payer {
                Emulator::payer()
            } else {
                Emulator::standalone()
            };
            let case = format!(
                "{file} ({operation}) documented as payer-gated={gated}, called by {}",
                if payer {
                    "the payer account"
                } else {
                    "a non-payer account"
                }
            );
            let answered = em.call(method, path, body.as_ref()).await;
            if gated && !payer {
                assert_denied(&case, operation, &answered);
                continue;
            }
            let (status, parsed, error_type) = &answered;
            assert_ne!(
                *status, 403,
                "case {case:?}: expected no payer-account denial, got {status} with {parsed}"
            );
            assert_ne!(
                error_code(parsed),
                "AccessDeniedException",
                "case {case:?}: expected no payer-account denial, got {parsed}"
            );
            assert_ne!(
                error_type.as_deref(),
                Some("AccessDeniedException"),
                "case {case:?}: expected no payer-account denial, got {error_type:?}"
            );
            if !gated {
                // The ungated arm is answered by resolving the `ResourceArn`: an ARN this
                // account holds no resource for is the tagging surface's recorded 404.
                assert_eq!(
                    *status, 404,
                    "case {case:?}: expected the tagging surface's resolution answer for a \
                     resource that exists nowhere, got {status} with {parsed}"
                );
                assert_eq!(
                    error_code(parsed),
                    "NotFoundException",
                    "case {case:?}: expected the tagging surface's not-found code, got {parsed}"
                );
            }
        }
    }
}
