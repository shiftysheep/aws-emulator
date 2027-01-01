Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.billingconductor#AWSBillingConductor
Issue-Commit: 211619122783c1bd1327986ede02567e94a8b5c0

# The store's `# Growth` census states every page is at most DEFAULT_PAGE_SIZE when the request names no MaxResults, which GetBillingGroupCostReport's own 300-row default contradicts

_Filed: 2026-12-31T18:40:19Z_
_Operation: GetBillingGroupCostReport | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `211619122783c1bd1327986ede02567e94a8b5c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsBillingconductorAwsbillingconductorState`'s doc comment carries this crate's `# Growth` census — the one place a later change reads to learn what bounds each map and each response. Its closing sentence states a rule for the RESPONSE side of every paginated read of this service:

> every page is at most the request's `MaxResults`, or [`DEFAULT_PAGE_SIZE`] when it names none.

`GetBillingGroupCostReport` breaks the second half of that rule, deliberately and by design. It does not page through `crate::state::paginate` (whose own doc says the page size is "the request's `max_results` CLAMPED to 1..=[`DEFAULT_PAGE_SIZE`]", i.e. 100); it pages through `paginate_bounded` with its own `MAX_PAGE_SIZE` of 300, and that constant is documented in the handler as "the page it serves a request that names no `MaxResults`". A `GetBillingGroupCostReport` naming no `MaxResults` therefore serves up to 300 margin-summary rows, three times the figure the census names.

The census rule is not merely wider than this operation — it is unsatisfiable for it. `MaxBillingGroupCostReportResults` is modelled `@range(200..300)`, so the smallest page a caller may even ASK for is 200: a server default of `DEFAULT_PAGE_SIZE` (100) would be below the model's own floor, and a request naming the modelled minimum of 200 would be clamped to 100. `paginate`'s own doc already says so in as many words — "An operation whose own `MaxResults` range reaches past that default pages through [`paginate_bounded`] instead" — so the CODE is right here and the census sentence is the stale half.

There is no behavioral impact on any response: the fix is to correct the census sentence so it describes what the crate already does (a page is at most the request's `MaxResults`, or the page bound the operation's own modelled `MaxResults` range fixes when it names none). Nothing about `paginate`, `paginate_bounded`, `MAX_PAGE_SIZE` or any handler should change — the 300-row bound is what the modelled range requires.

Note on overlap: issue `20261229T002418Z-billingconductor-listbillinggroups-wrong-behavior--r2` quotes this same census paragraph, but only disputes the two OTHER statements in it ("A read never writes" and the idempotency-token reclamation scoped to "a deleted group"). The `DEFAULT_PAGE_SIZE` half of the final sentence is a third, independent claim that issue leaves standing, and a fixer following it would not touch it.

## Evidence

The census rule, `src/state.rs:2969-2970`:
```
/// A read never writes. The response side is capped too: every page is at most
/// the request's `MaxResults`, or [`DEFAULT_PAGE_SIZE`] when it names none.
```

The figure it names, `src/state/pagination.rs:16`:
```
pub const DEFAULT_PAGE_SIZE: i32 = 100;
```

The operation that breaks it, `src/ops/get_billing_group_cost_report.rs:107-111`:
```
/// The largest page of margin summary rows this operation serves, and the page it
/// serves a request that names no `MaxResults`: the maximum of the modelled
/// `MaxBillingGroupCostReportResults` range (200..300,
/// `smithy_query(query="operation",operation="GetBillingGroupCostReport")`).
const MAX_PAGE_SIZE: i32 = 300;
```
and the call that applies it, `src/ops/get_billing_group_cost_report.rs:459-470`:
```
        let (billing_group_cost_report_results, next_token) = crate::state::paginate_bounded(
            &state.page_token_key(),
            &crate::state::page_scope_shaped(
                Self::NAME,
                &group.arn,
                &[&breakdown, &periods_covered],
            ),
            results,
            input.next_token.as_deref(),
            input.max_results,
            MAX_PAGE_SIZE,
        )
```

What `paginate_bounded` does with that bound, `src/state/pagination.rs:231-237` and `:257-260`:
```
/// [`paginate`], for an operation whose own `MaxResults` member models a range the
/// default page size does not fit.
///
/// `page_size_bound` is the largest page that operation can be asked for — the maximum
/// of its modelled `MaxResults` range — and is also the size the server picks when the
/// request names none, so a caller that asks for a page the model allows is served it
/// whole and one that asks for nothing still gets a bounded page.
```
```
    let requested = max_results
        .filter(|max| *max > 0)
        .unwrap_or(page_size_bound)
        .min(page_size_bound);
```

The same crate states the exception the census omits, `src/state/pagination.rs:215-220` (doc of `paginate`):
```
/// [`invalid_next_token`] instead of being interpreted as a cut point. The page size is the
/// request's `max_results` CLAMPED to 1..=[`DEFAULT_PAGE_SIZE`] — a request that
/// names none, or names a value the modelled range does not allow, is served the
/// default — so a page is bounded whatever reaches this helper. An operation whose own
/// `MaxResults` range reaches past that default pages through
/// [`paginate_bounded`] instead.
```

The model's own floor, `OPERATIONS.md:29`:
```
- **Input:** `Arn` (...), `BillingPeriodRange` (BillingPeriodRange), `GroupBy` (list<GroupByAttributeName>), `MaxResults` (integer, range 200..300), `NextToken` (string)
```

Test coverage, which pins the CODE and never reads the census (which is why the drift is not caught): `tests/all/billing_group_cost_report.rs:1018-1048` drives both published ends of the range ("both ends of the modelled MaxResults range serve the whole page", with rows for `"MaxResults": 200`, `300`, and the refused `100` and `301`), and `tests/all/pagination_token_opacity.rs:68-69` states the operation's range explicitly ("`GetBillingGroupCostReport`'s is `@range(200..300)`"). `tests/all/list_custom_line_items.rs:37-40` and `tests/all/billing_group_core_loop.rs:1206-1210` pin the 100-row default for the operations that really do use it. Every response and every existing test stays unchanged by correcting the one sentence.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-billingconductor-awsbillingconductor/src/state.rs:2969-2970`: the store's `# Growth` census closes by stating that every page is at most the request's `MaxResults`, or `DEFAULT_PAGE_SIZE` when it names none.
2. Read `src/state/pagination.rs:16`: `DEFAULT_PAGE_SIZE` is 100.
3. Read `src/ops/get_billing_group_cost_report.rs:107-111`: this operation declares its own `MAX_PAGE_SIZE` of 300 and documents it as "the page it serves a request that names no `MaxResults`".
4. Read `src/ops/get_billing_group_cost_report.rs:459-470`: the handler passes `MAX_PAGE_SIZE` to `crate::state::paginate_bounded`, not to `paginate`.
5. Read `src/state/pagination.rs:257-260`: `paginate_bounded` resolves an absent `max_results` to `page_size_bound` — 300 here — so a request naming no `MaxResults` is served up to 300 rows, not 100.
6. Read `OPERATIONS.md:29`: `MaxResults` for this operation is modelled `range 200..300`, so the census's `DEFAULT_PAGE_SIZE` of 100 is below the smallest page a caller may ask for, making the stated rule unsatisfiable for this operation.
7. Read `src/state/pagination.rs:215-220`: `paginate`'s own doc already names the exception ("An operation whose own `MaxResults` range reaches past that default pages through `paginate_bounded` instead"), so the two docs in this crate state different rules for the same thing.
