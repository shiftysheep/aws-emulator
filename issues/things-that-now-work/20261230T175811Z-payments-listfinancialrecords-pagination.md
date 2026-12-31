Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.payments#AWSPayments
Issue-Commit: c5ed25907b2ede23539b9359988ae6936c9dc807

# A nextToken minted with settlementStatuses omitted is refused when the next page names both statuses explicitly, although both select the same records

_Filed: 2026-12-30T17:58:11Z_
_Operation: ListFinancialRecords | Class: pagination_

> _Note: this issue was identified against the code base at commit `c5ed25907b2ede23539b9359988ae6936c9dc807`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`Filter::scope` builds the query scope a `nextToken` is bound to from the request's filters, and it normalises an OMITTED member to the meaning the model documents for its absence in one place but not in the other:

* `sortOrder` omitted is resolved to the documented default (`DESCENDING`) BEFORE the scope is built, so a token minted by a request that named no `sortOrder` resumes a request that names `sortOrder: DESCENDING`, and vice versa — the two are the same question and are treated as one.
* `settlementStatuses` omitted is left as `None`, and the scope's status part is derived with `self.settlement_statuses.iter().flatten()`, which contributes the empty string. A request naming `settlementStatuses: ["OPEN", "CLOSED"]` contributes `"CLOSED,OPEN"` instead, so the two scopes digest differently.

But the handler's own selection rule makes those two requests the SAME listing: `selects` treats `None` as matching every record (`is_none_or`), and `SettlementStatus` declares exactly `OPEN` and `CLOSED`, so naming both selects every record too. The matched set, the sort and therefore the page positions are identical. A client that pages a listing and spells the (no-op) status filter explicitly on the follow-up call — or drops it — is nevertheless refused with 400 `ValidationException` / `INVALID_PAGINATION_TOKEN` and must start again from the first page, for a request that asks the question the token was minted for.

The same `scope()` already canonicalises the ORDER of both set-valued filters precisely so that "the same set sent in a different order is the same question"; the omitted-means-both equivalence the model states for this member is the same kind of normalisation and is the one case it skips.

## Evidence

Model (`smithy_query(query="doc", shape="ListFinancialRecordsRequest", member="settlementStatuses")`): "The settlement statuses to filter by. OPEN returns records whose status is OUTSTANDING or PROCESSING. CLOSED returns records whose status is SETTLED or CANCELED. **When you omit this member, the operation returns records with both settlement statuses.**"

The crate restates that same meaning — services/service-com-amazonaws-payments-awspayments/src/ops/list_financial_records.rs:247-249:
```
    /// The settlement statuses to return, or `None` to return both — "when you omit
    /// this member, the operation returns records with both settlement statuses".
    settlement_statuses: Option<Vec<SettlementStatus>>,
```
and implements it that way in `selects` (same file, lines 358-361):
```
            && self
                .settlement_statuses
                .as_ref()
                .is_none_or(|statuses| statuses.contains(&record.settlement_status()))
```

The sibling normalisation the other omitted member gets, same file, lines 312-316:
```
        let sort_order = match input.sort_order.as_deref() {
            None => DEFAULT_SORT_ORDER,
```
(with `DEFAULT_SORT_ORDER` at :238 taken from the member's documented default), so the omitted value reaches `scope()` as the value it means.

The path that skips it, same file, lines 376-393:
```
    fn scope(&self, operation: &str) -> String {
        let mut types: Vec<&str> = self.types.iter().map(|kind| kind.as_str()).collect();
        types.sort_unstable();
        let mut statuses: Vec<&str> = self
            .settlement_statuses
            .iter()
            .flatten()
            .map(|status| status.as_str())
            .collect();
        statuses.sort_unstable();
        query_scope(&[
            operation,
            &types.join(","),
            &statuses.join(","),
```
— `None` flattens to nothing, so the part is `""` where `["OPEN","CLOSED"]` gives `"CLOSED,OPEN"`; the scope digest decides the refusal in services/service-com-amazonaws-payments-awspayments/src/state/pagination.rs:167-169:
```
    if minted_for != scope_digest(scope) {
        return Err(InvalidPaginationToken);
    }
```
which the handler words as `INVALID_PAGINATION_TOKEN` (list_financial_records.rs:450-457).

Test coverage: services/service-com-amazonaws-payments-awspayments/tests/all/financial_records.rs:345-373 (`a_next_token_is_bound_to_the_filter_set_it_was_minted_under`) pins only `settlementStatuses: ["OPEN"]` — a genuinely narrower listing — as refused, so it stays green under a fix; and :91-122 pins that `None` and `["OPEN","CLOSED"]` return the same records.

## Steps to Reproduce

1. Call `ListFinancialRecords` with `{"types": ["INVOICE", "CREDIT_MEMO"], "maxResults": 1}` (no `settlementStatuses`) and keep the returned `nextToken`.
2. Call `ListFinancialRecords` again with `{"types": ["INVOICE", "CREDIT_MEMO"], "settlementStatuses": ["OPEN", "CLOSED"], "maxResults": 1, "nextToken": "<token>"}` — a request the model documents as selecting the same records as the first one.
3. Observe HTTP 400 `ValidationException` with `reason: INVALID_PAGINATION_TOKEN` instead of the second page.
4. Repeat with the members swapped (token minted WITH `["OPEN","CLOSED"]`, resumed without the member) for the mirror case.
5. Compare with `sortOrder`: a token minted with no `sortOrder` resumes a request naming `sortOrder: DESCENDING`, because that omitted member is resolved to its documented default before the scope is built.
