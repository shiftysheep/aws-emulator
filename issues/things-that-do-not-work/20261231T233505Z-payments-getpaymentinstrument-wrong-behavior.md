Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: ce71630a42863ef7fb35c0ab3c10948aa446eb00

# An instrument's details are rendered with no rule tying them to its paymentMethod, so a PAY_BY_INVOICE instrument can report card details

_Filed: 2026-12-31T23:35:04Z_
_Operation: GetPaymentInstrument | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ce71630a42863ef7fb35c0ab3c10948aa446eb00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PaymentInstrument$details` is a dependent member: the model says the member carries "the details that are specific to the instrument's payment method" and that it "is absent for a payment method that has no additional details". `PaymentInstrumentDetails` declares exactly seven arms (card, usAchBankAccount, sepaBankAccount, ukBacsBankAccount, inNetBanking, cnBankRedirect, upi) while `PaymentMethod` declares nine values, so `PIX` and `PAY_BY_INVOICE` are precisely the two methods that have no additional details and must therefore report none.

The crate stores `payment_method` and `details` as two independent public fields of `PaymentInstrumentRecord` and the render path copies `details` through unconditionally (`projections::payment_instrument`), consulting `payment_method` nowhere. So a held instrument whose stored details do not belong to its method — `paymentMethod: PAY_BY_INVOICE` with `details: { card: .. }`, or `paymentMethod: CARD` with `details: { usAchBankAccount: .. }` — is reported by `GetPaymentInstrument` exactly as held, a combination the model's own sentence excludes.

This is the same class of defect the crate names and avoids for a financial record: `FinancialRecord$type` is not stored beside `details` but READ OFF the populated arm (`RecordDetails::record_type`), under the module's stated principle that "a record that depends on another member ... is not stored twice ... so the invariants the model documents between them cannot drift". For an instrument that principle is unimplemented: the only place the rule is honoured is the fixture (which passes `None` for `PAY_BY_INVOICE`) and a test that states the rule in prose, never the code that renders a record. The pairing is ordinary held state, because `PaymentInstrumentStore::seed` is the documented way instruments are installed ("The service models no create operation ... so this is how the account's instruments are populated") and both fields are public and independently settable.

## Evidence

MODEL — `smithy_query(query="shape", shape="PaymentInstrument")`, member `details`:

> "The details that are specific to the instrument's payment method. **This member is absent for a payment method that has no additional details.**"

and `smithy_query(query="shape", shape="PaymentInstrumentDetails")` declares seven arms — `card`, `usAchBankAccount`, `sepaBankAccount`, `ukBacsBankAccount`, `inNetBanking`, `cnBankRedirect`, `upi` — against `PaymentMethod`'s nine values, which include "`PAY_BY_INVOICE` – Pay by invoice. You pay each invoice yourself ... instead of Amazon Web Services collecting payment from a card or a bank account" and "`PIX` – Pix, the Brazilian Central Bank instant payment system".

CODE — the render path applies no rule, `services/service-com-amazonaws-payments-awspayments/src/state/projections.rs:130-139`:

```rust
pub fn payment_instrument(held: &PaymentInstrumentRecord) -> PaymentInstrument {
    PaymentInstrument {
        arn: held.arn.clone(),
        payment_method: held.payment_method.as_str().to_string(),
        status: held.status.as_str().to_string(),
        details: held.details.clone(),   // projections.rs:135 — stored value, ungated
```

reached from the handler, `src/ops/get_payment_instrument.rs:166-175`:

```rust
        let instrument = held
            .payment_instruments
            .lookup(&input.identifier)
            .ok_or_else(|| not_found(&input.identifier))?;
        Ok(GetPaymentInstrumentOutput {
            payment_instrument: projections::payment_instrument(instrument),
        })
```

THE TWO MEMBERS ARE STORED SIDE BY SIDE — `src/state/records.rs:324` and `:327-329`:

```rust
    /// `PaymentInstrument$paymentMethod`.
    pub payment_method: PaymentMethod,
...
    /// `PaymentInstrument$details` — absent for a payment method that has no
    /// additional details. `ListPaymentInstruments` does not carry it.
    pub details: Option<PaymentInstrumentDetails>,
```

— the rule stated in prose on the field itself, enforced nowhere.

THE SIBLING THE CRATE DERIVES INSTEAD — `src/state/records.rs:277-282`:

```rust
    /// `FinancialRecord$type` — the type of the record, read off the populated
    /// member of its details so the two cannot disagree.
    pub const fn record_type(&self) -> FinancialRecordType {
        self.details.record_type()
    }
```

under the module's own principle, `src/state/records.rs:17-24`:

> "A record that depends on another member — a settlement status, a due status, an amount — is not stored twice: [...] so the invariants the model documents between them cannot drift."

THE RULE LIVES ONLY AT A WRITE SITE — `src/state/seed.rs:458-467`:

```rust
        // Pay by invoice: a payment method with no details of its own, so the
        // instrument carries none.
        instrument(
            "pi-3d4e5f607182",
            PaymentMethod::PayByInvoice,
            PaymentInstrumentStatus::Active,
            (400, 400),
            anchor,
            None,
        ),
```

REACHABILITY — `PaymentInstrumentStore::seed`, `src/state/records.rs:370-389`: "THE SEEDING SEAM. The service models no create operation — an instrument is registered through the Amazon Web Services Billing and Cost Management console — so this is how the account's instruments are populated. An instrument whose `id` is already held is REPLACED in place".

TEST COVERAGE — the rule is asserted only over the fixture, `tests/all/payment_instruments.rs:159-166`:

```rust
        // `PaymentInstrument$details` "is absent for a payment method that has no
        // additional details", and PAY_BY_INVOICE is such a method: the caller pays
        // each invoice itself, so there is no card or account to describe.
        match method.as_str() {
            "PAY_BY_INVOICE" => assert!(
                instrument.get("details").is_none(),
```

Every instrument the fixture builds already pairs its method with matching details, so gating the member where the record is projected leaves every fixture response byte-identical and every test above unchanged.

## Steps to Reproduce

1. Build an emulator over the shipped fixture and note `pi-3d4e5f607182`, a `PAY_BY_INVOICE` instrument the seed gives `details: None` (src/state/seed.rs:458-467).
2. Through the crate's documented seeding seam, re-seed that SAME id with card details kept beside the unchanged method — `PaymentInstrumentRecord { id: "pi-3d4e5f607182".into(), payment_method: PaymentMethod::PayByInvoice, details: Some(PaymentInstrumentDetails::Card(..)), .. }` — which `PaymentInstrumentStore::seed` (records.rs:378-389) replaces in place.
3. Call `GetPaymentInstrument` with `{"identifier":"pi-3d4e5f607182"}`.
4. Observe the response carries `paymentMethod: "PAY_BY_INVOICE"` together with a populated `details.card`, although the model says the member "is absent for a payment method that has no additional details" and `PaymentInstrumentDetails` declares no arm for that method at all.
5. Repeat with a method/arm mismatch — `paymentMethod: CARD` held beside `details: { usAchBankAccount: .. }` — and observe the pair is reported as held.
6. Read src/state/projections.rs:135 (`details: held.details.clone()`): no branch consults `held.payment_method`, so the only enforcement of the rule is the fixture at seed.rs:458-467 and the prose on records.rs:327-328 — while the equivalent dependency for a financial record is derived on every read at records.rs:277-282.
