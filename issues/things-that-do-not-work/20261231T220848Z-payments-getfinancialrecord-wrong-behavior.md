Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: ce66f2d1105e4df435cfab4d5c23f127facfe7a1

# closedAt is rendered from the stored value with no presence rule, so a reopened record reports closedAt while settlementStatus is OPEN

_Filed: 2026-12-31T22:08:48Z_
_Operation: GetFinancialRecord | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ce66f2d1105e4df435cfab4d5c23f127facfe7a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`FinancialRecord$settlementStatus` is DERIVED on every read from the record's status (`FinancialRecordRecord::settlement_status()` -> `FinancialRecordStatus::settlement_status()`), but `closedAt` is passed through from storage unconditionally by both projections. The model states the dependency between the two explicitly, and in both directions: `closedAt` "is absent while the settlementStatus is OPEN, including after a closed record reopens", and `settlementStatus` adds "A CLOSED record becomes OPEN again if a payment or credit applied to it is reversed. Its closedAt is then absent until the record closes again."

The crate enforces that rule only where it WRITES records — the fixture builder derives presence from the status (`seed::closed_at`), and the test harness has to re-derive the same rule for every record a case builds — and nowhere where it RENDERS one. So a held record whose status is OUTSTANDING or PROCESSING while its stored `closed_at` is `Some(..)` — exactly the "reopened" record the model names, which in this emulator is produced by re-seeding a held id with a reopened status through `FinancialRecordStore::seed` — is reported with `settlementStatus: "OPEN"` and a `closedAt` together, a combination the model declares impossible.

This is the same class of defect the crate already fixed for `dueStatus` (frozen stored value -> derived on read, see `records.rs:17-24`: a dependent member "is not stored twice ... so the invariants the model documents between them cannot drift"); `closedAt` is the remaining dependent member whose rule lives only at the write sites. The instant itself is genuinely stored data — only its PRESENCE follows from the status — so the fix is to gate it where the record is projected, which leaves every fixture response byte-identical.

The same projection feeds `BatchGetFinancialRecord` (`projections::financial_record`) and `ListFinancialRecords` (`projections::financial_record_summary`), so all three report it alike.

## Evidence

MODEL — `smithy_query(query="doc", shape="FinancialRecord", member="closedAt")`:

> "The date and time, in UTC, when the record was last closed, that is, when its `status` last became `SETTLED` or `CANCELED`. **This member is absent while the `settlementStatus` is `OPEN`, including after a closed record reopens.**"

and `smithy_query(query="doc", shape="FinancialRecord", member="settlementStatus")`:

> "A `CLOSED` record becomes `OPEN` again if a payment or credit applied to it is reversed. **Its `closedAt` is then absent until the record closes again.**"

CODE — the render path applies no rule, `services/service-com-amazonaws-payments-awspayments/src/state/projections.rs:96-110` (and identically at :114-126 for the summary):

```rust
pub fn financial_record(held: &FinancialRecordRecord, at: DateTime) -> FinancialRecord {
    FinancialRecord {
        ...
        settlement_status: held.settlement_status().as_str().to_string(),
        status: held.status.as_str().to_string(),
        issued_at: held.issued_at,
        closed_at: held.closed_at,          // projections.rs:107 — stored value, ungated
        details: financial_record_details(held, at),
    }
}
```

while the member it has to agree with IS derived — `src/state/records.rs:289-292`:

```rust
    /// `FinancialRecord$settlementStatus` — the one that follows from the status.
    pub const fn settlement_status(&self) -> SettlementStatus {
        self.status.settlement_status()
    }
```

THE CRATE'S OWN STATEMENT OF THE RULE, enforced only at a write site — `src/state/seed.rs:387-395`:

```rust
/// `FinancialRecord$closedAt` "is absent while the `settlementStatus` is `OPEN`",
/// so presence follows from the status and is not a separate fact.
fn closed_at(status: FinancialRecordStatus, issued_at: DateTime) -> Option<DateTime> {
    (status.settlement_status() == SettlementStatus::Closed)
        .then(|| days_after(issued_at, DAYS_FROM_ISSUE_TO_CLOSE))
}
```

— "presence follows from the status and is not a separate fact", yet `src/state/records.rs:270-272` stores it as exactly that, with the rule only in prose:

```rust
    /// `FinancialRecord$closedAt` — present only while the settlement status is
    /// `CLOSED`.
    pub closed_at: Option<DateTime>,
```

and the principle the module states for such members, `src/state/records.rs:17-24`: "A record that depends on another member — a settlement status, a due status, an amount — is not stored twice ... so the invariants the model documents between them cannot drift. A due status depends on the CLOCK as well as on the record, so it takes the instant to answer for: storing one would freeze it at the instant it was computed and let it contradict the due date beside it."

Every write site must therefore re-state the rule — the test harness does, `tests/all/payments_harness.rs:401-409`:

```rust
/// When a record of `status` closed: the invariant the model states, so a record a
/// case builds carries `closedAt` exactly when it is closed.
fn closed_at(status: FinancialRecordStatus, issued_secs: i64) -> Option<aws_smithy_types::DateTime> {
```

REACHABILITY — the seam that changes a held record's status is `FinancialRecordStore::seed`, `src/state/records.rs:460-474`: "A record whose `id` is already held is REPLACED in place", and `FinancialRecordRecord` exposes `status` and `closed_at` as independent public fields (`records.rs:256-275`), so a reopened record (status `OUTSTANDING`, historical `closed_at` kept) is ordinary held state.

TEST COVERAGE — nothing pins the pair: `tests/all/financial_records.rs:594-610` only asserts that the summary and the full record agree on `closedAt`, not that it is absent while `settlementStatus` is `OPEN`; every record the harness builds derives presence itself (`payments_harness.rs:362`, `:393`), so no case holds a record where the two disagree. Gating presence at `projections.rs:107`/`:124` leaves every fixture response unchanged, because `seed::closed_at` already makes presence and settlement status agree for every seeded record.

## Steps to Reproduce

1. Build an emulator over the shipped fixture and note the settled invoice `INV-1003-2003-3003-4002` (`src/state/seed.rs:251-263`, status `SETTLED`), which `seed::closed_at` gives a `closed_at` of issue + 3 days.
2. Through the crate's documented seeding seam, re-seed that SAME id as a reopened record — `FinancialRecordRecord { id: "INV-1003-2003-3003-4002".into(), status: FinancialRecordStatus::Outstanding, closed_at: Some(<the instant it previously closed>), .. }` — which `FinancialRecordStore::seed` (records.rs:466-474) replaces in place.
3. Call `GetFinancialRecord` with `{"identifier":"INV-1003-2003-3003-4002"}`.
4. Observe the response carries `settlementStatus: "OPEN"` (derived from `OUTSTANDING` by `records.rs:290-292`) together with a `closedAt` — although `smithy_query(query="doc", shape="FinancialRecord", member="closedAt")` says the member "is absent while the settlementStatus is OPEN, including after a closed record reopens".
5. Read `src/state/projections.rs:107` (`closed_at: held.closed_at`): no branch consults `held.settlement_status()`, so the only enforcement of the rule is at the write sites `seed.rs:392-395` and `tests/all/payments_harness.rs:403-409`.
6. Confirm the same output from `BatchGetFinancialRecord` (same `projections::financial_record`) and from `ListFinancialRecords` (`projections::financial_record_summary`, projections.rs:124).
