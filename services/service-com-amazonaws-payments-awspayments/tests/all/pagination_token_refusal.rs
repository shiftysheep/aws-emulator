// SPDX-License-Identifier: CC0-1.0

//! The ONE refusal every paginated operation of this service states for a `nextToken`
//! it cannot resume from, end to end.
//!
//! `ListPaymentInstruments`, `ListFinancialRecords` and `GetAccountBalance` all
//! document the same contract for `nextToken` — "if the token is malformed or expired,
//! or doesn't match the original request, the request fails with `ValidationException`
//! and the reason `INVALID_PAGINATION_TOKEN`" — and each one now assembles that
//! failure through the single home the crate keeps for it
//! (`state::refusals::invalid_pagination_token`), wrapping it only in its own
//! per-operation error enum.
//!
//! These cases drive that shared path through all three over a table of tokens no
//! listing can resume, and assert the three answer ONE refusal: the same 400, the same
//! modelled error, the same `reason`, the same `message`, and `fieldList` absent in
//! every one of them — the model populates `fieldList` only "when `reason` is
//! `FIELD_VALIDATION_FAILED`"
//! (`smithy_query(query="shape", shape="ValidationException")` on `fieldList`), and
//! this reason is not that one.

use serde_json::{json, Value};

use crate::payments_harness::{error_code, list, text, Emulator};

use service_com_amazonaws_payments_awspayments::state::InvalidPaginationToken;

/// One paginated operation, as a case asks it for a page.
struct Paginated {
    /// The operation name, for `X-Amz-Target`.
    operation: &'static str,
    /// The request members that select the listing, besides `maxResults` and
    /// `nextToken`.
    request: fn() -> Value,
    /// The output member the page arrives in.
    member: &'static str,
}

/// Every paginated operation of this service — one per former copy of the refusal —
/// each asked the one question it needs to answer at all.
const PAGINATED: &[Paginated] = &[
    Paginated {
        operation: "ListPaymentInstruments",
        request: || json!({}),
        member: "paymentInstrumentSummaries",
    },
    Paginated {
        operation: "ListFinancialRecords",
        request: || json!({ "types": ["INVOICE", "CREDIT_MEMO"] }),
        member: "financialRecordSummaries",
    },
    Paginated {
        operation: "GetAccountBalance",
        request: || json!({ "balanceType": "INVOICES_DUE" }),
        member: "accountBalances",
    },
];

/// Ask `case` for a page of one, reporting the page's entries and the token the next
/// page would resume from.
async fn first_page(emulator: &Emulator, case: &Paginated) -> (Vec<Value>, String) {
    let mut body = (case.request)();
    body["maxResults"] = json!(1);
    let payload = emulator.ok(case.operation, &body).await;
    let token = payload
        .get("nextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {}: the account must hold more than one page of one entry, got {payload}",
                case.operation
            )
        });
    (list(&payload, case.member).to_vec(), token)
}

/// Call `case` for a page of one resumed from `token`, which no listing can resume,
/// and report the refusal.
async fn refusal(emulator: &Emulator, case: &Paginated, token: &str) -> (u16, Value) {
    let mut body = (case.request)();
    body["maxResults"] = json!(1);
    body["nextToken"] = json!(token);
    emulator.call(case.operation, &body).await
}

#[tokio::test]
async fn every_paginated_operation_states_one_refusal_for_a_token_it_cannot_resume() {
    let emulator = Emulator::new();
    // Each operation's own first page: the token it DID mint, and the entry that page
    // carried, so the refusals below are shown not to be a blanket refusal of paging.
    let mut minted: Vec<(Vec<Value>, String)> = Vec::new();
    for case in PAGINATED {
        minted.push(first_page(&emulator, case).await);
    }

    let mut refusals: Vec<(String, u16, Value)> = Vec::new();
    for (index, case) in PAGINATED.iter().enumerate() {
        // Tokens no listing can resume, differing along every form the contract names:
        // a value that is not a token this store minted (too short, not a token's
        // alphabet, longer than a token, a cursor a caller assembled behind a forged
        // authenticator) and a token this store DID mint, for another query — one for
        // each of the other two paginated operations.
        let mut tokens = vec![
            ("too short".to_string(), "0".to_string()),
            ("not base64".to_string(), "z".repeat(40)),
            (
                "longer than a token".to_string(),
                format!("{}00000000", minted[index].1),
            ),
            (
                "a cursor a caller assembled, behind a forged authenticator".to_string(),
                aws_smithy_types::base64::encode(
                    [
                        [0_u8; 32].as_slice(),
                        "0".repeat(64).as_bytes(),
                        b"\x1f1".as_slice(),
                    ]
                    .concat(),
                ),
            ),
        ];
        for (other, (_, token)) in PAGINATED.iter().zip(&minted) {
            if other.operation != case.operation {
                tokens.push((
                    format!("minted for {}", other.operation),
                    token.clone(),
                ));
            }
        }

        for (form, token) in tokens {
            let label = format!("{} resumed from a token {form}", case.operation);
            let (status, payload) = refusal(&emulator, case, &token).await;
            assert_eq!(
                status, 400,
                "case {label}: expected 400 for a token this listing cannot resume, got {status} with {payload}"
            );
            assert_eq!(
                error_code(&payload),
                "ValidationException",
                "case {label}: expected the modelled validation error, got {payload}"
            );
            assert_eq!(
                text(&payload, "reason"),
                InvalidPaginationToken::REASON,
                "case {label}: expected the reason the model gives this refusal, got {payload}"
            );
            assert_eq!(
                text(&payload, "message"),
                InvalidPaginationToken::MESSAGE,
                "case {label}: expected the sentence the service refuses such a token with, got {payload}"
            );
            assert!(
                payload.get("fieldList").is_none(),
                "case {label}: fieldList is populated only for FIELD_VALIDATION_FAILED, got {payload}"
            );
            refusals.push((label, status, payload));
        }
    }

    // One refusal, not three: every operation and every form answers the identical
    // response, which is what the single home for it guarantees.
    let (first_label, first_status, first_payload) = refusals
        .first()
        .cloned()
        .expect("every paginated operation contributes refusals");
    for (label, status, payload) in &refusals {
        assert_eq!(
            (*status, payload),
            (first_status, &first_payload),
            "case {label}: every paginated operation states the same refusal as {first_label}, got {status} with {payload}"
        );
    }

    // And the token each operation DID mint still resumes its own listing, so the
    // refusals above are about the token and not about paging.
    for (case, (first_entries, token)) in PAGINATED.iter().zip(&minted) {
        let mut body = (case.request)();
        body["maxResults"] = json!(1);
        body["nextToken"] = json!(token);
        let payload = emulator.ok(case.operation, &body).await;
        let resumed = list(&payload, case.member).to_vec();
        assert_eq!(
            resumed.len(),
            1,
            "case {}: resuming from its own token serves the next page of one, got {payload}",
            case.operation
        );
        assert_ne!(
            &resumed, first_entries,
            "case {}: the next page continues where the previous one stopped, got {payload}",
            case.operation
        );
    }
}
