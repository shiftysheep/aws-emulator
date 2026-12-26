Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: c2dfbefcb44520dd5c4a421283fc80243418c103

# The "a creditId IS the number its digits denote" reading is written a second time inside GetCreditAllocationHistory

_Filed: 2026-12-25T08:10:42Z_
_Operation: GetCreditAllocationHistory | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c2dfbefcb44520dd5c4a421283fc80243418c103`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::credit_id_number` is declared, in its own doc, to be the single place this crate reads a `creditId` as a number: "this is how every reader of a `creditId` in this crate compares two spellings of one". Two readers go through it — `ComAmazonawsBillingAwsbillingState::credit_of_id` (which resolves a request's `creditId` for `SplitCredit`, `TransferCredit` and the credit preference keys) and `is_issuable_credit_id` (the `ValidationException` gate both credit writers apply). `GetCreditAllocationHistory` is the third reader of a `creditId`, and it does NOT go through it: `is_filtered_credit` hand-rolls the same reading with its own `stored.parse::<i128>()`, under a doc comment that restates the same rule ("The stored id is the modeled digit string and the filter is a `Long`, so they are compared as numbers: an id written with leading zeros names the same credit, and an id too large for the filter's range names none").

The two copies are not the same computation in every respect, which is exactly how they can drift: `credit_id_number` first applies `is_credit_id` (non-empty, at most `CREDIT_ID_MAX_LEN` characters, all ASCII digits) and parses as `u128`, while `is_filtered_credit` applies no shape check at all and parses as `i128`, so it would also accept a stored id spelled with a sign or longer than the modelled `CreditId`. No request can reach that difference today — every stored `credit_id` is a minted digit string — so the behaviour of the two is identical and the fix changes no response.

The fix is to have `is_filtered_credit` read the stored id through `crate::state::credit_id_number` and compare it with the filter converted to the same `u128` scale (`u128::try_from(filter).ok()`), so the one reading of a credit id lives where the crate says it lives. Note this is a DIFFERENT duplication from the already-fixed month-parse one filed for this operation (20261129T022144Z-billing-getcreditallocationhistory-maintainability, which was about `billing_month_of` re-deriving `billing_period`/`month_index`); that one concerned billing-month arithmetic, this one concerns the credit-id reading, and fixing one does not touch the other.

## Evidence

The crate's stated rule and the one implementation — services/service-com-amazonaws-billing-awsbilling/src/state.rs:2088-2100:
```
/// The number a `CreditId` denotes, or `None` for a value outside that shape.
///
/// The modeled `CreditId` is 1..[`CREDIT_ID_MAX_LEN`] decimal digits and
/// `GetCreditAllocationHistory$creditId` carries the same id as a `Long`, so an
/// id IS a number: this is how every reader of a `creditId` in this crate
/// compares two spellings of one. At most [`CREDIT_ID_MAX_LEN`] digits fit in a
/// `u128`, so a value [`is_credit_id`] admits always parses.
pub fn credit_id_number(value: &str) -> Option<u128> {
    if !is_credit_id(value) {
        return None;
    }
    value.parse::<u128>().ok()
}
```

The readers that DO go through it — src/state.rs:1948-1956:
```
    pub fn credit_of_id(&self, credit_id: &str) -> Option<&Credit> {
        if let Some(credit) = self.credits.get(credit_id) {
            return Some(credit);
        }
        let number = credit_id_number(credit_id)?;
        self.credits
            .values()
            .find(|credit| credit_id_number(&credit.credit_id) == Some(number))
    }
```
and src/state.rs:2120-2122:
```
pub fn is_issuable_credit_id(value: &str) -> bool {
    credit_id_number(value).is_some_and(|number| number <= MAX_CREDIT_ID_NUMBER)
}
```

The second copy — src/ops/get_credit_allocation_history.rs:382-390:
```
/// Whether the stored `CreditId` names the same credit as the request's
/// `creditId` filter.
///
/// The stored id is the modeled digit string and the filter is a `Long`, so
/// they are compared as numbers: an id written with leading zeros names the
/// same credit, and an id too large for the filter's range names none.
fn is_filtered_credit(stored: &str, filter: i64) -> bool {
    stored.parse::<i128>().ok() == Some(i128::from(filter))
}
```
reached from the one place this operation selects by credit — get_credit_allocation_history.rs:409-414:
```
    state.history_covers_billed_account(&input.account_id, &allocation.account_id)
        && input
            .credit_id
            .is_none_or(|credit| is_filtered_credit(&allocation.credit_id, credit))
```

The modelled member that makes the two readings one rule — `GetCreditAllocationHistoryRequest$creditId` is `{"target": "Long"}` while `CreditAllocationHistoryEntry$creditId` is the `^[0-9]+$` string shape (smithy_query, query="operation", operation="GetCreditAllocationHistory").

Test coverage that pins the behaviour the refactor must leave unchanged: tests/all/credit_allocation_history.rs — `async fn the_credit_id_filter_selects_one_credit()` at line 541, whose table at lines 194-228 carries the leading-zero case (`credit_id: "0042"`, commented "A credit id written with leading zeros: the `creditId` filter is a ...") and the large-id case (`credit_id: "900000000000000001"`); tests/all/credit_allocation_family.rs — `async fn the_credit_id_filter_narrows_the_family_traversal()` at line 254, which parses the filter with `credit.parse::<i64>()` at line 268; and tests/all/credit_allocation_history_token_scope.rs, which pins the `creditId` scope field a `nextToken` carries (lines 271-291, 384).

## Steps to Reproduce

1. Read services/service-com-amazonaws-billing-awsbilling/src/state.rs:2088-2100: `credit_id_number`'s doc states "this is how every reader of a `creditId` in this crate compares two spellings of one", and the function guards with `is_credit_id` before parsing as `u128`.
2. Read src/state.rs:1948-1956 and :2120-2122: `credit_of_id` and `is_issuable_credit_id` — the readers used by `SplitCredit`, `TransferCredit` and the `credit/{creditId}/{option}` preference keys — both take that reading from `credit_id_number`.
3. Read src/ops/get_credit_allocation_history.rs:382-390: `is_filtered_credit` writes the same reading again as `stored.parse::<i128>().ok() == Some(i128::from(filter))`, with no `is_credit_id` guard and on a different integer width, and its own doc comment restates the same rule.
4. Observe that the two copies can drift: a change to how `credit_id_number` reads an id (its shape guard or its scale) leaves `is_filtered_credit` behind, and `is_filtered_credit` is what the operation's documented `creditId` filter is decided by (get_credit_allocation_history.rs:409-414).
