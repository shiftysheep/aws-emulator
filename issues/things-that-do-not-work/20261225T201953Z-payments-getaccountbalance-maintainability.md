Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: c3a49801778350e24287667045fa39703f985df0

# The page-size clamp is implemented four times: once per paginated handler and again inside the shared page()

_Filed: 2026-12-25T20:19:53Z_
_Operation: GetAccountBalance | Class: maintainability_

> _Note: this issue was identified against the code base at commit `c3a49801778350e24287667045fa39703f985df0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three paginated operations of this crate share ONE pagination implementation (`crate::state::pagination`), which the state module's own doc calls "the one token format all three use, so their `nextToken` semantics cannot drift apart" (src/state.rs:24-25). The page-SIZE rule, however, is not shared: the identical computation `usize::try_from(max_results.clamp(1, MAX_PAGE_SIZE)).unwrap_or(1)` is written out three times, once per handler, each beside its own `MAX_PAGE_SIZE` constant — and its lower half ("at least one item per page") is implemented a FOURTH time inside `pagination::page` itself as `page_size.max(1)`.

So the one rule "a page carries between 1 and <this operation's modelled maximum> items" lives in four places that can drift: a change to how `page` treats a zero page size is silently masked by the three handler clamps, and a change to one handler's clamp leaves the other two behind. The handlers already acknowledge the copy-relationship instead of removing it — two of them carry the comment "see `list_payment_instruments` for why the clamp is here", pointing at a third file for the reasoning behind their own body.

The fix is a single parameterised helper in `state/pagination.rs` (the module that already owns `page`), taking the operation's modelled maximum; the per-operation constants (25 for ListPaymentInstruments, 100 for the other two) stay where they are, read off the model. No response changes: every handler computes the same page size for every `maxResults` the framework lets through, and the existing paging tests continue to pass unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-payments-awspayments/src/ops/list_payment_instruments.rs:198-206:
```
/// How many instruments one page carries, from the request's `maxResults`.
...
fn page_size(max_results: i32) -> usize {
    usize::try_from(max_results.clamp(1, MAX_PAGE_SIZE)).unwrap_or(1)
}
```
(`const MAX_PAGE_SIZE: i32 = 25;` at list_payment_instruments.rs:196)

Copy 2 — services/service-com-amazonaws-payments-awspayments/src/ops/get_account_balance.rs:214-218:
```
/// How many amounts one page carries, from the request's `maxResults`; see
/// `list_payment_instruments` for why the clamp is here.
fn page_size(max_results: i32) -> usize {
    usize::try_from(max_results.clamp(1, MAX_PAGE_SIZE)).unwrap_or(1)
}
```
(`const MAX_PAGE_SIZE: i32 = 100;` at get_account_balance.rs:212)

Copy 3 — services/service-com-amazonaws-payments-awspayments/src/ops/list_financial_records.rs:407-411:
```
/// How many records one page carries, from the request's `maxResults`; see
/// `list_payment_instruments` for why the clamp is here.
fn page_size(max_results: i32) -> usize {
    usize::try_from(max_results.clamp(1, MAX_PAGE_SIZE)).unwrap_or(1)
}
```
(`const MAX_PAGE_SIZE: i32 = 100;` at list_financial_records.rs:231)

Copy 4, the lower bound again — services/service-com-amazonaws-payments-awspayments/src/state/pagination.rs:93-96:
```
    // At least one item per page, whatever arrives: a page of none would hand back a
    // token that makes no progress, so a caller paging the listing would never reach
    // its end. The model's own `maxResults` range starts at 1.
    let end = start.saturating_add(page_size.max(1)).min(items.len());
```

The crate states the sharing intent for the rest of pagination — services/service-com-amazonaws-payments-awspayments/src/state.rs:21-25: "`ListPaymentInstruments`, `ListFinancialRecords` and `GetAccountBalance` are all `@paginated` ... [`pagination`] is the one token format all three use, so their `nextToken` semantics cannot drift apart."

Test coverage that must stay green and unchanged: tests/all/payment_instruments.rs:60 `paging_returns_every_instrument_exactly_once_at_every_page_size`, :79 `a_request_naming_no_page_size_is_served_at_the_modelled_default`, :95 `a_page_size_outside_the_modelled_range_is_refused`; tests/all/financial_records.rs:293 `paging_is_stable_under_one_filter_set`, :377 `a_page_size_outside_the_modelled_range_is_refused`; tests/all/account_balance.rs:305 `the_balance_pages_without_repeating_or_dropping_an_amount`.

## Steps to Reproduce

1. Open src/ops/list_payment_instruments.rs:204-206, src/ops/get_account_balance.rs:216-218 and src/ops/list_financial_records.rs:409-411 and observe the same function body `usize::try_from(max_results.clamp(1, MAX_PAGE_SIZE)).unwrap_or(1)` written three times.
2. Open src/state/pagination.rs:96 and observe the same lower bound enforced a fourth time as `page_size.max(1)`, with a comment stating the rule the three handlers also encode.
3. Note that two of the three handler copies document themselves by pointing at the third file ("see `list_payment_instruments` for why the clamp is here"), so the reasoning for one operation's page size lives in another operation's file.
4. Confirm the fix is behaviour-preserving: move the clamp into src/state/pagination.rs as a helper taking the operation's modelled maximum, call it from the three handlers, and run the paging tests named in the evidence — every response stays byte-identical.
