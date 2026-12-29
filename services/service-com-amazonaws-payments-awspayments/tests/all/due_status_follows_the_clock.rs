// SPDX-License-Identifier: CC0-1.0

//! An invoice's `dueStatus` follows the CLOCK, not the instant the record was built.
//!
//! `InvoiceDetails$dueStatus` is `DUE` while "the due date hasn't passed" and
//! `PAST_DUE` once "the due date has passed, and the invoice is still outstanding",
//! over a `dueDate` that is "the calendar date by which the invoice must be paid, as
//! the timestamp of 00:00:00 UTC on that day", where "the invoice is past due from
//! the following day" (`smithy_query(query="shape", shape="InvoiceDetails")`). So the
//! member is a comparison between the stored due date and the instant of the call,
//! and the two balances that select on it —
//! `INVOICES_DUE`, "the outstanding balance of your OUTSTANDING invoices that aren't
//! past their due date", against `INVOICES_PAST_DUE`, the ones "that are past their
//! due date" (`smithy_query(query="doc", shape="GetAccountBalanceRequest",
//! member="balanceType")`) — follow the same comparison. These cases cross that
//! calendar date by MOVING the emulator's clock, never by waiting.

use std::collections::BTreeMap;
use std::str::FromStr;
use std::time::Duration;

use bigdecimal::BigDecimal;
use serde_json::{json, Value};

use crate::payments_harness::{invoice_due_on, list, text, Emulator};

use service_com_amazonaws_payments_awspayments::state::records::SECONDS_PER_DAY;
use service_com_amazonaws_payments_awspayments::state::FinancialRecordStatus;

const GET: &str = "GetFinancialRecord";
const BATCH: &str = "BatchGetFinancialRecord";
const LIST: &str = "ListFinancialRecords";
const BALANCE: &str = "GetAccountBalance";

/// How far the clock is moved on in the inventory case: past the due date of the
/// invoice the account's fixture holds nearest to falling due.
const ELEVEN_DAYS: Duration = Duration::from_secs(11 * 86_400);

/// The merchant of record every record a case builds is issued by.
const MERCHANT: &str = "Amazon Web Services, Inc.";

/// 00:00:00 UTC of the day `days` from the day `at_secs` falls on — the form
/// `InvoiceDetails$dueDate` carries a calendar date in.
fn due_date_days_from(at_secs: i64, days: i64) -> i64 {
    at_secs - at_secs.rem_euclid(SECONDS_PER_DAY) + days * SECONDS_PER_DAY
}

/// The `dueStatus` of the invoice `GetFinancialRecord` answers for `id`, and the
/// `dueDate` it carries beside it.
async fn invoice_due(emulator: &Emulator, id: &str) -> (Option<String>, i64) {
    let answered = emulator.ok(GET, &json!({ "identifier": id })).await;
    let details = answered
        .get("financialRecord")
        .and_then(|record| record.get("details"))
        .and_then(|details| details.get("invoiceDetails"))
        .cloned()
        .unwrap_or_else(|| panic!("case {id}: an invoice carries its invoice details: {answered}"));
    let due_status = details
        .get("dueStatus")
        .and_then(Value::as_str)
        .map(str::to_string);
    let due_date = details
        .get("dueDate")
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {id}: an invoice carries a due date: {details}"));
    (due_status, due_date as i64)
}

/// One row of the table: a due date stated as whole days from the emulator's own
/// clock, the status the record is in, and the `dueStatus` the pair must read as.
///
/// The three statuses other than `OUTSTANDING` are the ones `InvoiceDetails$dueStatus`
/// names as carrying none ("it's absent when the `status` is `PROCESSING`, `SETTLED`,
/// or `CANCELED`"), each with a due date on one side of today so that the absence
/// does not depend on the date either.
struct Row {
    case: &'static str,
    due_in_days: i64,
    status: FinancialRecordStatus,
    due_status: Option<&'static str>,
}

/// The table: due dates spanning both sides of today, including the published
/// boundary — the due date itself is still within the term, and the day after it is
/// not.
const ROWS: &[Row] = &[
    Row {
        case: "due a year from now",
        due_in_days: 365,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("DUE"),
    },
    Row {
        case: "due in ten days",
        due_in_days: 10,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("DUE"),
    },
    Row {
        case: "due tomorrow",
        due_in_days: 1,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("DUE"),
    },
    Row {
        case: "due today, which is still within the term",
        due_in_days: 0,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("DUE"),
    },
    Row {
        case: "due yesterday, so past due from today",
        due_in_days: -1,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("PAST_DUE"),
    },
    Row {
        case: "due forty-five days ago",
        due_in_days: -45,
        status: FinancialRecordStatus::Outstanding,
        due_status: Some("PAST_DUE"),
    },
    Row {
        case: "a payment in flight on an invoice not yet due",
        due_in_days: 10,
        status: FinancialRecordStatus::Processing,
        due_status: None,
    },
    Row {
        case: "a payment in flight on an invoice past its due date",
        due_in_days: -10,
        status: FinancialRecordStatus::Processing,
        due_status: None,
    },
    Row {
        case: "paid after its due date",
        due_in_days: -10,
        status: FinancialRecordStatus::Settled,
        due_status: None,
    },
    Row {
        case: "voided before its due date",
        due_in_days: 10,
        status: FinancialRecordStatus::Canceled,
        due_status: None,
    },
];

/// The ID of the record a row is held under: the pattern
/// `FinancialRecord$id` declares (`^[A-Z]{2,3}-[0-9]{4}-[0-9]{4}-[0-9]{4}(-[0-9]{4})?$`).
fn row_id(index: usize) -> String {
    format!("IN-5000-0000-{:04}", index + 1)
}

#[tokio::test]
async fn the_due_status_of_an_invoice_is_decided_by_its_due_date_against_the_clock() {
    let emulator = Emulator::empty();
    // The clock stands still for the whole case, so every row is decided against one
    // instant and a row whose due date is today cannot be answered on another day.
    emulator.stop_clock();
    let now = emulator.clock_now().secs();
    let records: Vec<_> = ROWS
        .iter()
        .enumerate()
        .map(|(index, row)| {
            invoice_due_on(
                &row_id(index),
                &format!("DUE-ROW-{index}"),
                MERCHANT,
                "USD",
                match row.status {
                    FinancialRecordStatus::Outstanding => (10_000, 0, 0, 0),
                    FinancialRecordStatus::Processing => (0, 10_000, 0, 0),
                    FinancialRecordStatus::Settled => (0, 0, 10_000, 0),
                    FinancialRecordStatus::Canceled => (0, 0, 0, 10_000),
                },
                row.status,
                due_date_days_from(now, row.due_in_days),
                now - 60 * SECONDS_PER_DAY,
            )
        })
        .collect();
    emulator.seed_records(records);
    for (index, row) in ROWS.iter().enumerate() {
        let id = row_id(index);
        let (answered, due_date) = invoice_due(&emulator, &id).await;
        assert_eq!(
            answered.as_deref(),
            row.due_status,
            "case {}: an invoice in {} due at {} read at {now} must report {:?}, got {answered:?}",
            row.case,
            row.status.as_str(),
            due_date_days_from(now, row.due_in_days),
            row.due_status
        );
        assert_eq!(
            due_date,
            due_date_days_from(now, row.due_in_days),
            "case {}: the due date the record carries is the stored calendar date, got {due_date}",
            row.case
        );
    }
}

#[tokio::test]
async fn an_invoice_falls_past_due_when_the_clock_crosses_the_day_after_its_due_date() {
    let emulator = Emulator::empty();
    emulator.stop_clock();
    let now = emulator.clock_now().secs();
    let due_date = due_date_days_from(now, 0);
    // "The invoice is past due from the following day", so the term ends at
    // 00:00:00 UTC of the day after the due date.
    let past_due_from = due_date + SECONDS_PER_DAY;
    let id = "IN-6000-0000-0001";
    emulator.seed_records(vec![invoice_due_on(
        id,
        "DUE-BOUNDARY",
        MERCHANT,
        "USD",
        (98_075, 0, 0, 0),
        FinancialRecordStatus::Outstanding,
        due_date,
        now - 20 * SECONDS_PER_DAY,
    )]);
    let (before, _) = invoice_due(&emulator, id).await;
    assert_eq!(
        before.as_deref(),
        Some("DUE"),
        "case \"on the due date\": the due date has not passed yet, got {before:?}"
    );
    // One second short of the following day: still within the term.
    let short_of_it = u64::try_from(past_due_from - now - 1).unwrap_or(0);
    emulator.advance_clock(Duration::from_secs(short_of_it));
    let (short, _) = invoice_due(&emulator, id).await;
    assert_eq!(
        short.as_deref(),
        Some("DUE"),
        "case \"a second short of the following day\": the term has not ended, got {short:?}"
    );
    // And two seconds on, which is past it.
    emulator.advance_clock(Duration::from_secs(2));
    let (crossed, crossed_due_date) = invoice_due(&emulator, id).await;
    assert_eq!(
        crossed.as_deref(),
        Some("PAST_DUE"),
        "case \"the following day\": the due date has passed, got {crossed:?}"
    );
    assert_eq!(
        crossed_due_date, due_date,
        "case \"the following day\": crossing the date must not change the stored due date, got \
         {crossed_due_date} instead of {due_date}"
    );
    // The invoice's outstanding balance moves between the two invoice balances with
    // it, and is never in both and never in neither.
    let due = balance_of(&emulator, "INVOICES_DUE").await;
    let past_due = balance_of(&emulator, "INVOICES_PAST_DUE").await;
    assert!(
        due.is_empty() && past_due.len() == 1,
        "case \"the following day\": the invoice belongs to INVOICES_PAST_DUE alone, got \
         {due:?} due and {past_due:?} past due"
    );
}

/// One amount of a balance: the merchant of record, the currency, and the value.
type Amount = (String, String, String);

/// The amounts `balance_type` reports, paging to the end.
async fn balance_of(emulator: &Emulator, balance_type: &str) -> Vec<Amount> {
    let mut seen = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = json!({ "balanceType": balance_type });
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let payload = emulator.ok(BALANCE, &body).await;
        for entry in list(&payload, "accountBalances") {
            let amount = entry.get("amount").cloned().unwrap_or(Value::Null);
            seen.push((
                text(entry, "merchantOfRecord"),
                text(&amount, "currency"),
                text(&amount, "value"),
            ));
        }
        next_token = payload
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    seen.sort();
    seen
}

/// Every record the account holds, as the full records `BatchGetFinancialRecord`
/// answers with — the listing names them and the batch fetches them, so the facts a
/// case reasons about come off the wire and not off the store.
async fn held_records(emulator: &Emulator) -> Vec<Value> {
    let mut ids = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut body = json!({ "types": ["INVOICE", "CREDIT_MEMO"] });
        if let Some(token) = &next_token {
            body["nextToken"] = json!(token);
        }
        let payload = emulator.ok(LIST, &body).await;
        for entry in list(&payload, "financialRecordSummaries") {
            ids.push(text(entry, "id"));
        }
        next_token = payload
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            break;
        }
    }
    let keys: Vec<Value> = ids.iter().map(|id| json!({ "identifier": id })).collect();
    let fetched = emulator.ok(BATCH, &json!({ "keys": keys })).await;
    assert!(
        list(&fetched, "errors").is_empty(),
        "case \"the account's records\": every listed record must be fetchable, got {fetched}"
    );
    list(&fetched, "financialRecords").to_vec()
}

/// The balance of `balance_type` the RULE requires over `records` at `now`, computed
/// from each record's own members rather than from the `dueStatus` the service
/// reported for it.
fn balance_required(records: &[Value], balance_type: &str, now: i64) -> Vec<Amount> {
    let mut totals: BTreeMap<(String, String), BigDecimal> = BTreeMap::new();
    for record in records {
        if text(record, "status") != "OUTSTANDING" {
            continue;
        }
        let Some(invoice) = record
            .get("details")
            .and_then(|details| details.get("invoiceDetails"))
        else {
            continue;
        };
        let due_date = invoice
            .get("dueDate")
            .and_then(Value::as_f64)
            .expect("an invoice carries a due date") as i64;
        let past_due = now >= due_date + SECONDS_PER_DAY;
        if past_due != (balance_type == "INVOICES_PAST_DUE") {
            continue;
        }
        let outstanding = record
            .get("balances")
            .and_then(|balances| balances.get("outstanding"))
            .cloned()
            .expect("a record carries its four balances");
        let merchant = record
            .get("businessUnit")
            .map(|unit| text(unit, "merchantOfRecord"))
            .expect("a record carries the business unit that issued it");
        let value = BigDecimal::from_str(&text(&outstanding, "value"))
            .expect("an amount is a decimal number");
        *totals
            .entry((merchant, text(&outstanding, "currency")))
            .or_insert_with(|| BigDecimal::from(0)) += value;
    }
    totals
        .into_iter()
        .map(|((merchant, currency), value)| (merchant, currency, value.to_string()))
        .collect()
}

#[tokio::test]
async fn the_inventory_the_emulator_starts_with_follows_the_clock_too() {
    let emulator = Emulator::new();
    emulator.stop_clock();
    let records = held_records(&emulator).await;
    let before: Vec<(String, Option<String>)> = due_statuses(&records);
    assert!(
        before.iter().any(|(_, due)| due.as_deref() == Some("DUE")),
        "case \"the account's inventory\": it holds an invoice that is not past its due date, got \
         {before:?}"
    );
    agrees_with_the_rule(&records, emulator.clock_now().secs(), "at the start");
    balances_agree_with_the_rule(&emulator, &records, "at the start").await;
    // Eleven days on: the invoice that was nearest to falling due has fallen due, and
    // nothing about the stored records changed.
    emulator.advance_clock(ELEVEN_DAYS);
    let moved_on = held_records(&emulator).await;
    let after = due_statuses(&moved_on);
    agrees_with_the_rule(&moved_on, emulator.clock_now().secs(), "eleven days on");
    balances_agree_with_the_rule(&emulator, &moved_on, "eleven days on").await;
    let flipped: Vec<&String> = before
        .iter()
        .zip(&after)
        .filter(|((_, was), (_, now))| {
            was.as_deref() == Some("DUE") && now.as_deref() == Some("PAST_DUE")
        })
        .map(|((id, _), _)| id)
        .collect();
    assert!(
        !flipped.is_empty(),
        "case \"eleven days on\": an invoice whose due date the clock crossed must report \
         PAST_DUE, got {before:?} then {after:?}"
    );
}

/// The `dueStatus` each record of an answer carries, by ID.
fn due_statuses(records: &[Value]) -> Vec<(String, Option<String>)> {
    records
        .iter()
        .map(|record| {
            let due_status = record
                .get("details")
                .and_then(|details| details.get("invoiceDetails"))
                .and_then(|invoice| invoice.get("dueStatus"))
                .and_then(Value::as_str)
                .map(str::to_string);
            (text(record, "id"), due_status)
        })
        .collect()
}

/// The two invoice balances the account reports are the sums the RULE requires over
/// the records it holds at the instant of the call.
async fn balances_agree_with_the_rule(emulator: &Emulator, records: &[Value], case: &str) {
    let now = emulator.clock_now().secs();
    for balance_type in ["INVOICES_DUE", "INVOICES_PAST_DUE"] {
        let answered = balance_of(emulator, balance_type).await;
        let mut required = balance_required(records, balance_type, now);
        required.sort();
        assert_eq!(
            answered, required,
            "case {case} / {balance_type}: the balance is the sum of the outstanding balances of \
             the invoices the due-date comparison selects at {now}, expected {required:?}, got \
             {answered:?}"
        );
    }
}

/// Every invoice of `records` reports the `dueStatus` its own due date requires at
/// `now`, and no other record reports one at all.
fn agrees_with_the_rule(records: &[Value], now: i64, case: &str) {
    for record in records {
        let id = text(record, "id");
        let status = text(record, "status");
        let invoice = record
            .get("details")
            .and_then(|details| details.get("invoiceDetails"));
        let answered = invoice
            .and_then(|invoice| invoice.get("dueStatus"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let required = invoice.filter(|_| status == "OUTSTANDING").map(|invoice| {
            let due_date = invoice
                .get("dueDate")
                .and_then(Value::as_f64)
                .expect("an invoice carries a due date") as i64;
            if now < due_date + SECONDS_PER_DAY {
                "DUE"
            } else {
                "PAST_DUE"
            }
        });
        assert_eq!(
            answered.as_deref(),
            required,
            "case {case}: {id} in {status} must report {required:?} at {now}, got {answered:?} \
             beside {invoice:?}"
        );
    }
}
