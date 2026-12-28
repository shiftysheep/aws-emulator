Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 5b20669f5e829c215cc0e10ce099f2495eef1ca5

# A held invoice's dueStatus is frozen at the emulator's boot instant, so an invoice whose dueDate has passed is still reported DUE and still counted in INVOICES_DUE

_Filed: 2026-12-27T15:38:13Z_
_Operation: GetAccountBalance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5b20669f5e829c215cc0e10ce099f2495eef1ca5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every invoice the store holds carries a `dueStatus` that is derived ONCE, when the emulator boots, by comparing the invoice's `dueDate` against the fixture's anchor instant (`seed::anchor_now()`), and nothing ever revisits it. `GetAccountBalance` selects the two invoice balances purely off that stored value (`balances::contributes`), so once the emulator has been running longer than the smallest positive `due_in_days` in the fixture (10 days, invoice `INV-1002-2002-3002-4001`), the service answers with a record whose own two members contradict each other and with a balance in the wrong bucket:

* `GetFinancialRecord` / `ListFinancialRecords` return that invoice with `dueDate` in the past and `dueStatus` `DUE`, although the model defines `DUE` as "The due date hasn't passed" and `PAST_DUE` as "The due date has passed, and the invoice is still outstanding";
* `GetAccountBalance(INVOICES_DUE)` still adds that invoice's outstanding balance, although that balance type is "The outstanding balance of your OUTSTANDING invoices that aren't past their due date", and `GetAccountBalance(INVOICES_PAST_DUE)` never reports it.

The crate does not merely omit this: `state/seed.rs` states, as the REASON the fixture is dated from an anchor rather than from calendar dates, that this very pair stays coherent while the emulator runs — and the code under that comment compares the due date against the boot anchor, which makes the claim true only at boot. The derivation helper (`seed::due_status`) already exists and already takes the instant to compare against; it is fed the frozen anchor.

## Evidence

The claim the crate makes, services/service-com-amazonaws-payments-awspayments/src/state/seed.rs:13-18:
```
//! The fixture is a FIXED set of records — this emulator observes no billing usage
//! to derive one from — dated from ONE anchor instant, the emulator's own start.
//! Dating it from the anchor rather than from absolute calendar dates is what keeps
//! the records coherent as the emulator runs: an invoice whose due date has not
//! passed is `DUE` and one whose due date has passed is `PAST_DUE`, and that stays
//! true instead of becoming false as a fixed date slides into the past.
```

The code under it, which compares the due date against the BOOT anchor and is never re-run — seed.rs:404-416:
```
fn due_status(
    status: FinancialRecordStatus,
    due_date: DateTime,
    anchor: DateTime,
) -> Option<DueStatus> {
    (status == FinancialRecordStatus::Outstanding).then(|| {
        if super::records::instant_key(&due_date) >= super::records::instant_key(&anchor) {
            DueStatus::Due
        } else {
            DueStatus::PastDue
        }
    })
}
```
and the one call that fixes that anchor, src/state.rs:90-97: `let fixture = seed::account_fixture(seed::anchor_now());` (installed on the boot path by `install_service_state`, src/state.rs:126-131).

The fixture row that goes stale after 10 days of uptime — seed.rs:206-219:
```
    // The other merchant of record, invoicing in euros.
    InvoiceRow {
        id: "INV-1002-2002-3002-4001",
        ...
        status: FinancialRecordStatus::Outstanding,
        issued_days_ago: 20,
        due_in_days: 10,
```
(its `dueDate` is `midnight(anchor + 10 days)`, seed.rs:334; `due_status` therefore stores `DUE` at boot and keeps it).

The balance that keys on the stored value — src/state/balances.rs:73-83:
```
fn contributes(record: &FinancialRecordRecord, balance_type: BalanceType) -> bool {
    ...
        BalanceType::InvoicesDue => record.details.due_status() == Some(DueStatus::Due),
        BalanceType::InvoicesPastDue => record.details.due_status() == Some(DueStatus::PastDue),
```

The model text this contradicts — `smithy_query(query="shape", shape="InvoiceDetails")`, member `dueStatus`: "Whether the invoice is due or past its due date. This member is present only while the invoice's `status` is `OUTSTANDING`. ... `DUE` – The due date hasn't passed. `PAST_DUE` – The due date has passed, and the invoice is still outstanding." and `smithy_query(query="doc", shape="GetAccountBalanceRequest", member="balanceType")`: "`INVOICES_DUE` – The outstanding balance of your `OUTSTANDING` invoices that aren't past their due date, where `dueStatus` is `DUE`. `INVOICES_PAST_DUE` – The outstanding balance of your `OUTSTANDING` invoices that are past their due date, where `dueStatus` is `PAST_DUE`."

Test coverage: nothing pins the pair. tests/all/account_balance.rs:342-397 (`the_balance_of_the_account_the_emulator_starts_with_is_derived_from_its_records`) computes its expectation from the STORE's own `due_status` (`record.due_status.as_deref() == Some("DUE")`, line 362), so a stale value satisfies it; tests/all/financial_records.rs asserts nothing about `dueDate` against `dueStatus`; and the fixture-building unit path is only exercised at boot, so every suite runs with an anchor seconds old.

## Steps to Reproduce

1. Boot the emulator and call `GetFinancialRecord` with `identifier = INV-1002-2002-3002-4001`: the record carries `details.invoiceDetails.dueDate` = midnight of boot + 10 days and `dueStatus` = `DUE` (seed.rs:206-219, 334, 404-416).
2. Leave the same emulator process running for more than 10 days (or, equivalently, build the state with `seed::account_fixture(anchor)` for an `anchor` 11 days in the past, which is what a boot 11 days ago produces).
3. Call `GetFinancialRecord` for that id again: `dueDate` is now in the past while `dueStatus` is still `DUE` — the model says `DUE` means "The due date hasn't passed" and `PAST_DUE` means "The due date has passed, and the invoice is still outstanding".
4. Call `GetAccountBalance(balanceType = INVOICES_DUE)`: the invoice's 980.75 EUR outstanding balance is still part of that balance, although it is documented as the balance of "invoices that aren't past their due date"; `GetAccountBalance(balanceType = INVOICES_PAST_DUE)` never reports it.
