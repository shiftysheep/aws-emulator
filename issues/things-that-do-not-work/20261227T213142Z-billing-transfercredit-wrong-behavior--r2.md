Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: a3fa80b779fa3781386864b46583eeb3103558d7

# TransferCredit changes the credit's owner before materialising what the clock owed the FORMER owner's bills, leaving an in-flight application permanently un-finalizable

_Filed: 2026-12-27T21:31:42Z_
_Operation: TransferCredit | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a3fa80b779fa3781386864b46583eeb3103558d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TransferCredit` runs the credit-application pass only AFTER `move_credit_to_account` has rewritten the credit's `account_id`. The pass matches a credit to a bill by exactly that field, so every application the credit still owed its PREVIOUS owner's bills is dropped by the move instead of being materialised.

The concrete loss is the FINALIZATION of an application the pass had already recorded against a bill that was in flight at the time. The pass records such an application against the estimated balance only (`remainingAmount` untouched, the allocation entry carrying `isEstimatedBill: true`), and takes it out of the unused balance in the later pass that sees the same bill no longer in flight — a change the CLOCK alone makes due when the billing month closes. If the next call after that month closes is `TransferCredit`, the handler changes the owner first; the pass it then runs builds the credit's budget with `account_id` = the DESTINATION, so the former owner's bill is never matched again and the finalization can never happen. Permanently, and observably over the wire:

* `GetCredits` keeps reporting the credit's `remainingAmount` including money that was spent for good on the former owner's closed bill, so later applications to the new owner's bills are subtracted from an inflated balance and `exhaustDate` ("the date the credit balance reached zero") is never reached;
* `GetCreditAllocationHistory` keeps reporting that allocation entry as applied to a bill that has long since been finalized.

This is NOT the gap of the fixed issue 20261201T011122Z-billing-transfercredit-wrong-behavior (the NEW owner's bills staying uncredited): that fix added the post-move pass at transfer_credit.rs:439, which must stay. What is missing is a pass BEFORE the owner changes, which is the ordering every reading path of the same ledger already uses.

## Evidence

The handler moves the credit first — services/service-com-amazonaws-billing-awsbilling/src/ops/transfer_credit.rs:379-381:
```
        let moved = store
            .move_credit_to_account(&input.credit_id, &input.destination_account_id)
            .is_some();
```
...and only then runs the pass — src/ops/transfer_credit.rs:439:
```
        let applications = store.apply_credits_to_bills(now);
```

What the move rewrites — src/state/credit_transfers.rs:162-163:
```
        let credit = self.credits.get_mut(&key)?;
        credit.account_id = destination_account_id.to_string();
```
...and what the pass matches a credit to a bill by — src/state/credit_application.rs:123-125:
```
    fn applies_to(&self, spend: &SupportEligibleSpend, service: &str, month: (f64, f64)) -> bool {
        let (month_start, month_end) = month;
        self.account_id == spend.account_id
```
The budget's `account_id` is read off the credit as it stands when the pass runs — src/state/credit_application.rs:378-380:
```
                let budget = CreditBudget {
                    credit_id: credit.credit_id.clone(),
                    account_id: credit.account_id.clone(),
```

That the finalization is clock-owed and must be materialised BEFORE the ledger is read/changed is the crate's own rule — src/state/credit_application.rs:183-195:
```
    /// Convergent and so safe to run at every event that can make an
    /// application due — every write that puts a credit or a charge in the
    /// store, and every read of the credits the applications are taken out of,
    /// which is how a finalization the CLOCK alone made due is materialised —
```
...and the sibling reader that applies it — src/ops/get_credits.rs:221-233:
```
        // A reporting operation: what the clock ALREADY made due is materialised
        // before the credits are read. A bill is finalized once its billing month
        // has closed, whatever ran then, and the application a credit made to that
        // bill while it was in flight comes out of the credit's unused balance when
        // it is — so `remainingAmount`, `estimatedAmount` and `exhaustDate` are what
        // the applications owed AT THIS INSTANT, not what the last write to this
        // store happened to leave
        let mut state = state.lock();
        state.apply_credits_to_bills(now);
```

The crate names this very hazard when explaining why a DISABLED credit is kept in the walk — src/state/credit_application.rs:362-367:
```
    /// A credit recording [`CREDIT_STATUS_DISABLED`] participates in no billing
    /// run, which [`CreditBudget::applicable_minor`] is what makes true: it is
    /// applied to no charge, while an application of it the pass had already
    /// recorded against a bill then in flight is still finalized with that bill.
    /// Dropping such a credit here instead would leave that application in
    /// flight for ever.
```

`move_credit_to_account`'s own doc only considers the new owner — src/state/credit_transfers.rs:147-152:
```
    /// The account this changes is the one a credit is matched to a bill BY
    /// (the `credit_application` module of `crate::state`), so moving a credit
    /// can make an
    /// application to the new owner's already-recorded bills due: the caller
    /// runs the credit-application pass after this move, as every other writer
    /// that makes an application due does.
```

Test coverage: tests/all/credit_transfer_application.rs pins the FINALIZED-bill cases only — `a_transfer_keeps_the_former_owners_applications_and_covers_the_new_owners_bill` (line 629) records the former owner's bill with `false` for in-flight (line 640), and the in-flight row at line 297-304 is "a bill of the new owner that is still in flight". No case transfers a credit whose application to the FORMER owner's bill was recorded while that bill was in flight and whose month has since closed, so nothing pins the behaviour this issue is about.

## Steps to Reproduce

1. Provision a consolidated billing family with payer P (the caller) and member M, as tests/all/credit_transfer_application.rs does.
2. Seed a credit C of 100 owned by P with an open validity period, and record a bill for P for the CURRENT billing month with a 30 charge marked in flight (`is_estimated_bill: true`). The recording runs the credit-application pass: it writes an allocation entry for C with `isEstimatedBill: true` and leaves C with `remainingAmount` 100.00 / `estimatedAmount` 70.00.
3. Let the billing month close (advance to the next month) without any further call: the finalization of the 30 is now owed by the clock. Confirm by calling GetCredits in a separate run — it runs the pass at src/ops/get_credits.rs:233 and reports `remainingAmount` 70.00 with the entry no longer estimated.
4. In the original run, instead call TransferCredit(creditId=C, destinationAccountId=M). It answers 200 with `amount` 70.00, but `move_credit_to_account` has already set C's `account_id` to M before `apply_credits_to_bills(now)` runs at src/ops/transfer_credit.rs:439.
5. Call GetCredits for M: C still reports `remainingAmount` 100.00 and no `exhaustDate`, although 30 of it was spent for good on P's closed bill. Call GetCreditAllocationHistory for P over that month: the entry still reports `isEstimatedBill` true.
6. Repeat step 4 and 5 any number of times, or record further charges: the finalization never happens, because `CreditBudget::applies_to` (src/state/credit_application.rs:125) can no longer match C to P's bill.
