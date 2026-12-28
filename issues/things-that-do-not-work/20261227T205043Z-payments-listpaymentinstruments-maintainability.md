Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: 4c9743d7c1b7efd19362b32de69df9a4a87cb06d

# The INVALID_PAGINATION_TOKEN refusal is assembled three times, once per paginated handler, and justified in only one of them

_Filed: 2026-12-27T20:50:43Z_
_Operation: ListPaymentInstruments | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4c9743d7c1b7efd19362b32de69df9a4a87cb06d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three paginated operations of this crate refuse an unusable `nextToken` with the SAME modelled refusal, and the crate already owns a single home for both halves of it: `state::pagination::InvalidPaginationToken` holds the `reason` and the `message` constants, and `state::refusals` is where this crate assembles a `ValidationException` that more than one handler states (`refusals::field_validation_failed`, used by `get_financial_record`, `list_financial_records`, `get_account_balance` and `service::union_arity`).

The ASSEMBLY of the pagination refusal, however, is not shared. The identical three-field construction — `message: InvalidPaginationToken::MESSAGE`, `reason: InvalidPaginationToken::REASON`, `field_list: None` — is written out verbatim in three handler files. The third field is not boilerplate but a RULE: `fieldList` is deliberately absent because the model populates it only when `reason` is `FIELD_VALIDATION_FAILED`. That rule is documented in exactly one of the three copies (`list_payment_instruments.rs`); the other two state it silently, so a change to it in one handler leaves the other two behind, and a reader of `get_account_balance.rs` or `list_financial_records.rs` has no statement of why their copy omits `fieldList` at all.

The fix is the same shape as the already-fixed page-size-clamp consolidation in this crate: one function (in `state/refusals.rs` or beside `InvalidPaginationToken` in `state/pagination.rs`) returning the modelled `ValidationException`, with each handler wrapping it in its own per-operation error enum — which is the only part that genuinely differs between the three. Every response stays byte-identical (same message, same reason, same absent `fieldList`, same 400 status) and every existing test passes unchanged.

## Evidence

The crate states the single-home principle it is breaking here — services/service-com-amazonaws-payments-awspayments/src/state/refusals.rs:5-8:
```
//! One place for the texts more than one handler states, so six operations cannot
//! word the same failure six ways. Each constant names the modelled member it fills
//! and quotes the model for its text; a text only one operation states stays in that
//! operation's own file.
```

And again for this exact refusal — services/service-com-amazonaws-payments-awspayments/src/state/pagination.rs:56-62:
```
/// The request named a `nextToken` this listing cannot resume from.
///
/// Carries no detail because the three operations state it identically, in the one
/// modelled form their models give it: a `ValidationException` whose `reason` is
/// [`Self::REASON`] and whose `message` is [`Self::MESSAGE`].
```

Copy 1 — services/service-com-amazonaws-payments-awspayments/src/ops/list_payment_instruments.rs:208-218 (the only copy that states the `fieldList` rule):
```
/// A 400 `ValidationException`: the request named a `nextToken` this listing cannot
/// resume from. `fieldList` is left absent — the model populates it "when `reason`
/// is `FIELD_VALIDATION_FAILED`", and this reason is not that one.
fn invalid_pagination_token(_refused: InvalidPaginationToken) -> ListPaymentInstrumentsError {
    ListPaymentInstrumentsErrorModeled::ValidationException(ValidationException {
        message: InvalidPaginationToken::MESSAGE.to_string(),
        reason: InvalidPaginationToken::REASON.to_string(),
        field_list: None,
    })
    .into()
}
```

Copy 2 — services/service-com-amazonaws-payments-awspayments/src/ops/get_account_balance.rs:240-250:
```
/// A 400 `ValidationException`: the request named a `nextToken` this balance cannot
/// resume from — a token that cannot be read, or one minted for another balance
/// type.
fn invalid_pagination_token(_refused: InvalidPaginationToken) -> GetAccountBalanceError {
    GetAccountBalanceErrorModeled::ValidationException(ValidationException {
        message: InvalidPaginationToken::MESSAGE.to_string(),
        reason: InvalidPaginationToken::REASON.to_string(),
        field_list: None,
    })
    .into()
}
```

Copy 3 — services/service-com-amazonaws-payments-awspayments/src/ops/list_financial_records.rs:448-457:
```
/// A 400 `ValidationException`: the request named a `nextToken` this listing cannot
/// resume from — a token that cannot be read, or one minted for another filter set.
fn invalid_pagination_token(_refused: InvalidPaginationToken) -> ListFinancialRecordsError {
    ListFinancialRecordsErrorModeled::ValidationException(ValidationException {
        message: InvalidPaginationToken::MESSAGE.to_string(),
        reason: InvalidPaginationToken::REASON.to_string(),
        field_list: None,
    })
    .into()
}
```

The rule the single documented copy cites, from the model — `smithy_query(query="shape", shape="ValidationException")` on `fieldList`: "The request members that failed validation. This member is populated when `reason` is `FIELD_VALIDATION_FAILED`."

That the crate already consolidates the sibling assembly in one place — services/service-com-amazonaws-payments-awspayments/src/state/refusals.rs:84-86:
```
pub fn field_validation_failed(fields: &[(String, String)]) -> ValidationException {
    members_failing(validation_errors_detected(fields.len()), fields)
}
```

Test coverage that must stay green and byte-identical: tests/all/payment_instruments.rs:232 `a_next_token_this_listing_cannot_resume_is_refused` (asserts 400, `ValidationException`, `reason == "INVALID_PAGINATION_TOKEN"`), tests/all/financial_records.rs:320 `a_next_token_is_bound_to_the_filter_set_it_was_minted_under`, tests/all/account_balance.rs:414 `a_next_token_minted_for_another_balance_type_is_refused`.

## Steps to Reproduce

1. Open src/ops/list_payment_instruments.rs:211-218, src/ops/get_account_balance.rs:243-250 and src/ops/list_financial_records.rs:450-457 and observe the identical `ValidationException { message: InvalidPaginationToken::MESSAGE, reason: InvalidPaginationToken::REASON, field_list: None }` construction written three times.
2. Note that the reason `field_list` is `None` — the model populates `fieldList` only when `reason` is `FIELD_VALIDATION_FAILED` — is documented at only one of the three sites (list_payment_instruments.rs:208-210), so the other two encode an undocumented rule.
3. Compare with src/state/refusals.rs:5-8, which states that the wording more than one handler states lives in one place, and with src/state/refusals.rs:84-86, where the sibling `ValidationException` assembly already does.
4. Confirm the fix is behaviour-preserving: add one function returning the modelled `ValidationException` (beside `InvalidPaginationToken` in src/state/pagination.rs or in src/state/refusals.rs), have each handler wrap it in its own error enum, and run tests/all/payment_instruments.rs::a_next_token_this_listing_cannot_resume_is_refused, tests/all/financial_records.rs::a_next_token_is_bound_to_the_filter_set_it_was_minted_under and tests/all/account_balance.rs::a_next_token_minted_for_another_balance_type_is_refused — every response stays identical.
