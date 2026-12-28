// SPDX-License-Identifier: CC0-1.0

//! The page-size rule the three paginated operations share, end to end.
//!
//! `ListPaymentInstruments`, `ListFinancialRecords` and `GetAccountBalance` all
//! document `maxResults` as "the maximum number of results to return in one page",
//! and each one answers it through the same page-size helper in the state module.
//! These cases drive that one path through all three over a table of page sizes: a
//! page carries between one item and the number asked for, a page that hands back a
//! `nextToken` is full, and the whole listing comes back in the same order whatever
//! page size it is read at.

use serde_json::{json, Value};

use crate::payments_harness::{invoice, list, Emulator};

use service_com_amazonaws_payments_awspayments::state::{DueStatus, FinancialRecordStatus};

/// One paginated operation, as a case asks it for a page.
struct Paginated {
    /// The operation name, for `X-Amz-Target`.
    operation: &'static str,
    /// The request members that select the listing, besides `maxResults` and
    /// `nextToken`.
    request: fn() -> Value,
    /// The output member the page arrives in.
    member: &'static str,
    /// The largest page the operation's model lets a request ask for, as each
    /// handler's own constant reads it off the model (25 for
    /// `ListPaymentInstruments`, 100 for the other two).
    modelled_maximum: usize,
}

/// Every paginated operation of this service, each asked the one question it needs
/// to answer at all.
const PAGINATED: &[Paginated] = &[
    Paginated {
        operation: "ListPaymentInstruments",
        request: || json!({}),
        member: "paymentInstrumentSummaries",
        modelled_maximum: 25,
    },
    Paginated {
        operation: "ListFinancialRecords",
        request: || json!({ "types": ["INVOICE", "CREDIT_MEMO"] }),
        member: "financialRecordSummaries",
        modelled_maximum: 100,
    },
    Paginated {
        operation: "GetAccountBalance",
        request: || json!({ "balanceType": "INVOICES_DUE" }),
        member: "accountBalances",
        modelled_maximum: 100,
    },
];

/// An account holding enough of each kind to page: the inventory the emulator starts
/// with, plus two more outstanding invoices that fall due, each for a merchant of
/// record and currency the fixture does not already pair, so the balance reports
/// several amounts.
fn account() -> Emulator {
    let emulator = Emulator::new();
    emulator.seed_records(vec![
        invoice(
            "INV-9001-9001-9001-9001",
            "AWSINV-2026-9001",
            "Amazon Web Services, Inc.",
            "GBP",
            (42_000, 0, 0, 0),
            FinancialRecordStatus::Outstanding,
            Some(DueStatus::Due),
            1_700_000_000,
        ),
        invoice(
            "INV-9002-9002-9002-9002",
            "AWSINV-2026-9002",
            "Amazon Web Services EMEA SARL",
            "USD",
            (17_500, 0, 0, 0),
            FinancialRecordStatus::Outstanding,
            Some(DueStatus::Due),
            1_700_086_400,
        ),
    ]);
    emulator
}

/// Read `case`'s whole listing at `page_size`, reporting the entries in the order
/// they were returned.
///
/// Asserts the page contract as it goes: no page is empty or larger than asked for,
/// every page before the last is full, and the listing terminates.
async fn paged_entries(emulator: &Emulator, case: &Paginated, page_size: usize) -> Vec<Value> {
    let label = format!("{} at page size {page_size}", case.operation);
    let mut seen: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut body = (case.request)();
        body["maxResults"] = json!(page_size);
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let payload = emulator.ok(case.operation, &body).await;
        let page = list(&payload, case.member).to_vec();
        assert!(
            !page.is_empty() && page.len() <= page_size,
            "case {label}: a page must carry between 1 and {page_size} entries, got {}",
            page.len()
        );
        seen.extend(page.iter().cloned());
        pages += 1;
        assert!(
            pages <= seen.len() + 1,
            "case {label}: paging did not terminate after {pages} pages"
        );
        next_token = payload
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        match next_token {
            None => break,
            Some(_) => assert_eq!(
                page.len(),
                page_size,
                "case {label}: a page that hands back a nextToken must be full, got {}",
                page.len()
            ),
        }
    }
    seen
}

#[tokio::test]
async fn every_paginated_operation_serves_the_page_size_it_was_asked_for() {
    let emulator = account();
    for case in PAGINATED {
        let mut whole = (case.request)();
        whole["maxResults"] = json!(case.modelled_maximum);
        let payload = emulator.ok(case.operation, &whole).await;
        let unpaged = list(&payload, case.member).to_vec();
        assert!(
            unpaged.len() >= 3 && unpaged.len() < case.modelled_maximum,
            "case {}: the account must hold at least three entries and fewer than one full page of {}, got {}",
            case.operation,
            case.modelled_maximum,
            unpaged.len()
        );
        assert!(
            payload.get("nextToken").is_none(),
            "case {}: a page holding the whole listing must carry no nextToken, got {payload}",
            case.operation
        );
        // Page sizes along what the rule spans: one entry a page, a few, exactly the
        // listing's own length, one more than it, and the modelled maximum.
        for page_size in [
            1usize,
            2,
            3,
            unpaged.len(),
            unpaged.len() + 1,
            case.modelled_maximum,
        ] {
            let seen = paged_entries(&emulator, case, page_size).await;
            assert_eq!(
                seen, unpaged,
                "case {} at page size {page_size}: paging must report the same entries in the same order as {unpaged:?}, got {seen:?}",
                case.operation
            );
        }
    }
}
