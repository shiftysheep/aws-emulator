Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 85e22b826e1aa4623fcab20ee3bdde8408ec146f

# paginate's ordering precondition is justified by a two-store BTreeMap census, while two of the four paginated sequences are not stores and the attach-point one is ordered by a hand-written sort in the handler

_Filed: 2026-12-29T09:05:01Z_
_Operation: ListAttachPoints | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `85e22b826e1aa4623fcab20ee3bdde8408ec146f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every paginated listing of this crate cuts its page with the one shared helper `crate::state::paginate`, whose correctness rests on a stated PRECONDITION: `items` must already be in ascending key order, because the cursor is "the key of the last item handed out" and the next page is taken at the first key strictly greater than it. If a caller of `paginate` hands it an unordered sequence, the walk silently skips or repeats records — nothing in `paginate` detects it.

The helper's doc discharges that precondition by naming the containers the sequences come out of: "(both stores are `BTreeMap`s, so iteration already is)". That census is wrong in two ways against the crate's own census of its listings (`crate::state::PAGINATED_LISTINGS`, four entries, pinned against the model by `tests/all/paginated_listing_census.rs`):

1. FOUR sequences are paged, not two. `ListConnections` pages `connections` (a `BTreeMap`) and `ListPartnerAvailabilitySearches` pages `searches` (a `BTreeMap`) — those are the two the sentence covers. `ListEnvironments` pages `environment_catalog(region)`, which is not a store at all: the state module's own header says "The model binds no `CreateEnvironment`, so nothing stores them" and the function builds a fresh `BTreeMap` per call. And `ListAttachPoints` pages neither a store nor a map: it builds a `Vec` by chaining the Direct Connect gateway descriptors (resolved cross-service, in whatever order the peer's pages arrive) with the ARN descriptors this store holds.

2. For the `ListAttachPoints` sequence the precondition is NOT discharged by a container type at all — it is discharged by a `keyed.sort_by(...)` written in the handler, one file away from the helper that requires it. The chained input is demonstrably unsorted before that line: gateway identifiers are hex UUIDs and ARN identifiers are `arn:aws:interconnect:...` strings, so the two halves interleave rather than concatenate in order. Remove or weaken that one handler-local line and `paginate` keeps returning cursors, but `position(|(key, _)| key.as_str() > key_after)` resumes after a key that is no longer the greatest one handed out — so pages of the one `@required` `attachPoints` member are skipped or repeated with no refusal and no 500.

No response is wrong today: the sort is there and the other three sequences do arrive ordered. The defect is that the invariant the shared pager documents as guaranteed by the type of its input is, for one of the four listings, guaranteed only by a hand-written sort in a handler — in a crate that elsewhere insists every such rule "lives ONCE" and backs each census with a suite (`PAGINATED_LISTINGS` exists precisely "so the census lives ONCE: a statement about 'the listings' of this service ... is made over this array rather than over a hand-written copy of it that a listing can quietly drop out of"). A reviewer reading `paginate` is told the ordering comes for free from a BTreeMap and will not look for the handler's sort; a reviewer adding a fifth listing is told the same.

## Evidence

The precondition and the two-store census that justifies it — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2838-2847`:
```rust
/// Cut one page out of an ordered, already-filtered sequence of keyed items.
///
/// `items` must be in ascending key order (both stores are `BTreeMap`s, so
/// iteration already is). The cursor is the key of the last item handed out, and
/// the next page starts at the first key strictly greater than it — so a page is
/// never repeated or skipped even if the record a token names was deleted or
/// evicted by then. ...
pub fn paginate<T>(
    items: Vec<(String, T)>,
```

The body that depends on it — `src/state.rs:2855-2861`:
```rust
    let start = match cursor {
        Some(key_after) => items
            .iter()
            .position(|(key, _)| key.as_str() > key_after)
            .unwrap_or(items.len()),
        None => 0,
    };
```

The crate's own census of the listings that call it — FOUR, not two — `src/state.rs:2591-2600`:
```rust
pub const PAGINATED_LISTINGS: [(&str, &str, &str); 4] = [
    ("ListConnections", "connections", CONNECTION_CURSOR_TAG),
    ("ListEnvironments", "environments", ENVIRONMENT_CURSOR_TAG),
    ("ListAttachPoints", "attachPoints", ATTACH_POINT_CURSOR_TAG),
    (
        "ListPartnerAvailabilitySearches",
        "items",
        partner_availability::SEARCH_CURSOR_TAG,
    ),
];
```

The sequence that is NOT a store map, ordered by hand in the handler — `src/ops/list_attach_points.rs:285-303`:
```rust
        // Keyed by `identifier`, which is what identifies an attach point within an
        // environment, and ordered by it so paging walks one stable sequence: a page
        // cursor is the last identifier handed out, so no page is repeated or skipped.
        // One sequence over both forms, because a caller pages the listing and not
        // either half of it.
        let mut keyed: Vec<(String, AttachPointDescriptor)> = gateway_descriptors
            .into_iter()
            .chain(arn_descriptors)
            .map(|descriptor| (descriptor.identifier.clone(), descriptor))
            .collect();
        keyed.sort_by(|(left, _), (right, _)| left.cmp(right));

        let (attach_points, next_token) = crate::state::paginate(
            keyed,
            cursor.as_deref(),
            input.max_results,
            &token_key,
            &scope,
        );
```
The two halves it chains come from unrelated orders: `crate::state::arn_attach_point_descriptors` yields "one descriptor per Connection of this store ... in `ConnectionId` order" (`src/state.rs:1135-1137`, i.e. `arn:aws:interconnect:...` strings), while `crate::state::direct_connect::attach_points` yields whatever `DescribeDirectConnectGateways` paged back (`src/state/direct_connect.rs:312-356`, hex-UUID identifiers) — so the chain is unsorted and only line 295 makes it satisfy `paginate`'s precondition.

The other non-store sequence — `src/state.rs:3053-3055` and `3064`:
```rust
/// Nothing is stored: Environments are AWS-managed (the model binds no
/// `CreateEnvironment`), so a catalog derived per call is the same catalog on every
/// call, whoever asks and whenever.
pub fn environment_catalog(region: &str) -> BTreeMap<String, Environment> {
```
and the state module header, `src/state.rs:7-9`: "**Environments** — AWS-managed and per-Region. The model binds no `CreateEnvironment` operation, so nothing stores them".

The two sequences the sentence does cover — `src/state.rs:381` (`pub connections: BTreeMap<String, StoredConnection>`) and `src/state.rs:412` (`pub searches: BTreeMap<String, partner_availability::StoredSearch>`), reached through `connections_in` (`src/state.rs:589-596`, "in `ConnectionId` order (`connections` is a `BTreeMap`, so iteration already is)") and `searches_in` (`src/state/partner_availability.rs:634-641`).

The crate's standard for exactly this kind of statement, which this one fails — `src/state.rs:2587-2590`: "Public so the census lives ONCE: a statement about \"the listings\" of this service ... is made over this array rather than over a hand-written copy of it that a listing can quietly drop out of."

Test coverage of the behaviour as implemented, which must stay unchanged: `tests/all/paginated_listing_census.rs` (drives all four listings of `PAGINATED_LISTINGS` and asserts the census is the model's), `tests/all/attach_points.rs` and `tests/all/arn_attach_points_are_listed.rs` (the mixed gateway+ARN page), `tests/all/page_cursors_are_only_what_the_listing_minted.rs` and `tests/all/issued_page_cursor_is_sized_by_the_service.rs` (the cursor walk itself).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 2838-2847 and read `paginate`'s doc: the ordering precondition is justified with "(both stores are `BTreeMap`s, so iteration already is)" — a census of TWO stores.
2. Open the same file at lines 2591-2600 (`PAGINATED_LISTINGS`) and count the listings that call `paginate`: four.
3. Run `rg -n 'crate::state::paginate' services/service-com-amazonaws-interconnect-interconnect/src/ops` and inspect each caller's input: `list_connections.rs` passes a `Vec` collected from `connections_in` (a `BTreeMap`), `list_partner_availability_searches.rs` one collected from `searches_in` (a `BTreeMap`) — the two the sentence covers — while `list_environments.rs` passes one collected from `environment_catalog(region)` and `list_attach_points.rs` passes `keyed`.
4. Open `src/state.rs` at lines 3053-3064 and at lines 7-9: `environment_catalog` is not a store at all — "nothing stores them" — it builds a fresh map per call, so one of the four sources is not among the "stores" the sentence names.
5. Open `src/ops/list_attach_points.rs` at lines 290-295: the attach-point sequence is a `Vec` built by chaining `gateway_descriptors` (hex-UUID identifiers from `DescribeDirectConnectGateways`, `src/state/direct_connect.rs:312-356`) with `arn_descriptors` (`arn:aws:interconnect:...` identifiers in `ConnectionId` order, `src/state.rs:1135-1169`). The chain is unsorted; `keyed.sort_by(..)` on line 295 — a handler-local line, not a container type — is the only thing that makes it satisfy `paginate`'s precondition.
6. Confirm the consequence of that line being the sole guarantee: delete `keyed.sort_by(..)` and run `cargo test -p service-com-amazonaws-interconnect-interconnect`; `paginate` still mints cursors, but `src/state.rs:2855-2861` resumes after a key that is not the greatest one handed out, so pages of the `@required` `attachPoints` member are skipped or repeated with no refusal — the failure mode the doc says cannot happen.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect` unmodified: every suite passes, because the sort is present and the other three sequences do arrive ordered — the defect is that the shared pager's stated justification for its own precondition does not hold for two of the four sequences it is given, and for one of them the precondition is met only by a rule living in a handler rather than in the one place the crate says such rules live.
