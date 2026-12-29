Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: 34557fc131472352311147fa77c10e91348e8eb5

# MAX_PAGE_SIZE's doc sources its bound from two listings while the crate states five page through it

_Filed: 2026-12-29T01:56:51Z_
_Operation: ListAppInstanceAdmins | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `34557fc131472352311147fa77c10e91348e8eb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::MAX_PAGE_SIZE` is the single page bound EVERY paginated listing of this service enforces: `paginate` clamps to it and defaults to it, and all five list handlers call `paginate`. Its doc comment, however, states the bound's provenance as a census of two operations only — "from the model's `MaxResults` range (`min 1, max 50`) on `ListAppInstances` / `ListAppInstanceUsers`" — while the crate's own page-token module states, twice, that this service has FIVE listings and that all five go through the same token/page machinery, and `ListAppInstanceAdmins`, `ListAppInstanceBots` and `ListAppInstanceUserEndpoints` each declare the identical `MaxResults` `range(min: 1, max: 50)` in the model.

The defect is the census, not the clamp: the value 50 is right for all five. But the constant is the one place a maintainer reads to learn WHICH operations' modelled bound it stands for, and the sentence attached to it names two of the five. A reader auditing "is this constant still the model's bound for every listing it clamps?" is handed a two-operation provenance for a five-operation constant, so a listing whose model later carried a different `MaxResults` range would be clamped by a constant whose doc never claimed to speak for it. `ListAppInstanceAdmins` is named here as one of the three listings the doc omits while reading the constant through `paginate`.

## Evidence

The census, services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:116-119:
```
/// The largest page any list operation in this service returns, from the model's
/// `MaxResults` range (`min 1, max 50`) on `ListAppInstances` / `ListAppInstanceUsers`.
/// Also the page size used when the caller supplies no `MaxResults`.
pub const MAX_PAGE_SIZE: i32 = 50;
```

The crate's own count of its listings, src/state/page_token.rs:10-12:
```
//! error ENUM — each operation's generated enum is its own type — so the decision is stated
//! here once and each handler only wraps it in the variant of its own enum. A change to the
//! rule is then made in one place and the answers of the five listings cannot drift apart.
```
and src/state/page_token.rs:21-27:
```
//! * [`listing_scope`] builds the scope a token is minted and verified under: the serving
//!   operation's name, and the ARN the listing is scoped by where it pages the collection of
//!   ONE parent. One function because four of the five listings are scoped by an ARN and all
//!   five mint and verify under the result
```
and src/state/page_token/tests.rs:155:
```
/// A store holding two entries in each of the five paginated collections, so every listing
```

That all five handlers read the constant through `paginate` (src/state.rs:1497-1513, `let limit = max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize;`): src/ops/list_app_instances.rs:171, src/ops/list_app_instance_users.rs:203, src/ops/list_app_instance_bots.rs:207, src/ops/list_app_instance_admins.rs:229, src/ops/list_app_instance_user_endpoints.rs:213 — each `let page = crate::state::paginate(`.

That the three omitted listings carry the SAME modelled range — `smithy_query(query="operation", operation="ListAppInstanceAdmins,ListAppInstanceBots,ListAppInstanceUserEndpoints")`:
- ListAppInstanceAdmins: `"MaxResults": {"target": "MaxResults", "httpQuery": "max-results", "range": {"min": 1, "max": 50}, "type": "integer"}`
- ListAppInstanceBots: `"MaxResults": {"target": "MaxResults", "httpQuery": "max-results", "range": {"min": 1, "max": 50}, "type": "integer"}`
- ListAppInstanceUserEndpoints: `"MaxResults": {"target": "MaxResults", "httpQuery": "max-results", "range": {"min": 1, "max": 50}, "type": "integer"}`

And `paginate`'s own comment states the range without restricting it to two operations, src/state.rs:1505-1508:
```
    // Defence in depth, not validation: the boundary validator has already refused a
    // `MaxResults` outside the model's `range(min: 1, max: 50)` by the time a handler
    // runs, so this clamp is a no-op on every request that reaches here.
```

Test coverage of the behaviour that is correct and must not change: tests/all/app_instance_admin_listing.rs:305-312 drives `ListAppInstanceAdmins` at page sizes 1, 2, 3 and 50 ("four administrators, page size 50 (the upper bound)"), and src/state/page_token/tests.rs walks all five paginated collections.

## Steps to Reproduce

1. Read services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state.rs:116-119 — the doc on `MAX_PAGE_SIZE` sources the bound from `ListAppInstances` / `ListAppInstanceUsers`
2. grep -n 'crate::state::paginate' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/ — five call sites, one per listing, including list_app_instance_admins.rs, list_app_instance_bots.rs and list_app_instance_user_endpoints.rs
3. Read src/state.rs:1497-1513 — `paginate` clamps every one of those pages to `MAX_PAGE_SIZE` and defaults to it
4. Read src/state/page_token.rs:10-12 and :21-27 — the crate states this service has FIVE listings and that all five mint and verify under the one scope
5. Run smithy_query(query="operation", operation="ListAppInstanceAdmins,ListAppInstanceBots,ListAppInstanceUserEndpoints") — each declares `MaxResults` with `range {min: 1, max: 50}`, the very range the constant's doc attributes only to the other two
