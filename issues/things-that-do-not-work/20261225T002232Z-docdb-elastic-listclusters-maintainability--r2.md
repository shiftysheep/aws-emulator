Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b

# The "page size a request naming no maxResults is answered with" reading is spelled once per listing handler, against a constant documented for only one of them

_Filed: 2026-12-25T00:22:32Z_
_Operation: ListClusters | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0a3d6a0dbc3c07e3a8806477f57d508d4b222b2b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three listings of this crate read the same rule — "a request that names no `maxResults` is answered the largest page its member can ask for" — by open-coding `input.max_results.unwrap_or(state::DEFAULT_PAGE_SIZE) as usize` in their own handler bodies, each with its own prose restating that listing's modelled range.

The shared constant they all read, `state::DEFAULT_PAGE_SIZE`, is documented for exactly ONE of the three (`ListClusters`) and derives its value from that one listing's modelled range. The two other listings read it anyway, and one of them (`ListClusterSnapshots`) has a different modelled floor (20, not 1) — so the constant's own doc already does not describe two of its three readers, which is the drift this duplication invites: a change to one listing's modelled range, or to the default a listing should apply, has to be noticed in three handler bodies plus a constant whose doc names only one of them.

This is the same shape as the two maintainability issues already fixed for these very handlers — "The 'decode a nextToken or refuse it' rule is implemented three times, once per list handler" and "The page-boundary walk (settle, filter, mint the cursor at the first record that does not fit) is spelled once per listing handler" — both resolved by moving the one rule into `state`. The default-page-size reading is the last per-handler copy of the listing rule left behind.

The fix is one reading in `state` (beside `page_start_bound` and `page_of`, which every listing already goes through), documented for every listing it serves. Every response and every existing test stays byte-for-byte unchanged: the value is already 100 for all three listings.

## Evidence

Three identical copies of the same reading, one per listing handler:

`src/ops/list_clusters.rs:166-169`:
```
        // `maxResults` is modelled range(1, 100), so the boundary validator has already
        // refused anything outside it by the time this runs: the bound comes from the
        // model, and nothing is clamped here that would hide a change to it.
        let page_size = input.max_results.unwrap_or(state::DEFAULT_PAGE_SIZE) as usize;
```

`src/ops/list_cluster_snapshots.rs:187-190`:
```
        // `maxResults` is modelled range(20, 100), so the boundary validator has
        // already refused anything outside it by the time this runs; a request naming
        // none gets the largest page the member can ask for.
        let page_size = input.max_results.unwrap_or(state::DEFAULT_PAGE_SIZE) as usize;
```

`src/ops/list_pending_maintenance_actions.rs:163-165`:
```
        // `maxResults` is modelled range(1, 100), so the boundary validator has already
        // refused anything outside it by the time this runs.
        let page_size = input.max_results.unwrap_or(state::DEFAULT_PAGE_SIZE) as usize;
```

The constant all three read is documented for ONE of them only — `src/state.rs:1108-1112`:
```
/// The page size `ListClusters` uses when the caller names no `maxResults`.
///
/// `ListClustersInput$maxResults` is modelled `range(min: 1, max: 100)`, so the
/// largest page the member can ask for is the natural default.
pub const DEFAULT_PAGE_SIZE: i32 = 100;
```

The model confirms the three ranges are not the same, so one doc cannot describe all three readers — `smithy_query(query="operation", operation="ListClusters,ListClusterSnapshots,ListPendingMaintenanceActions")`:
- `ListClusters.maxResults`: `"range": {"min": 1, "max": 100}`
- `ListClusterSnapshots.maxResults`: `"range": {"min": 20, "max": 100}`
- `ListPendingMaintenanceActions.maxResults`: `"range": {"min": 1, "max": 100}`

Contrast with the rest of the listing rule, which this crate already states once in `state.rs` and every listing reads through:
- `src/state.rs:955` `pub fn page_start_bound(...)` — "Every list operation reads its cursor the same way, so the rule lives here once"
- `src/state.rs:1005` `pub fn page_of(...)` — "Every list operation produces its page the same way, so the rule lives here once, beside the way they all read the cursor back in ([`page_start_bound`])"

Existing test coverage of the behaviour that must not move (the absent-`maxResults` page size and both published bounds of each listing):
- `tests/all/one_page_boundary_walk_serves_every_listing.rs` (lines 56-66 name all three ranges; lines 269, 392, 439, 530 drive each listing)
- `tests/all/cluster_lifecycle.rs:554-648` ("plus the absent-maxResults case"; both published bounds)
- `tests/all/cluster_snapshot_listing.rs:39-42, 440-528`
- `tests/all/maintenance_and_restore.rs:532-538`
- `tests/all/paged_reads_settle_every_record_visited.rs:38-47`
- `tests/all/pagination_cursor_is_per_listing.rs:29-32, 215, 333`

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/list_clusters.rs` and read line 169.
2. Open `src/ops/list_cluster_snapshots.rs` and read line 190 — the identical expression, under prose naming a different modelled range (20..100).
3. Open `src/ops/list_pending_maintenance_actions.rs` and read line 165 — the third identical copy.
4. Open `src/state.rs:1108-1112` and read the doc of `DEFAULT_PAGE_SIZE`: it names `ListClusters` alone and justifies the value from `ListClustersInput$maxResults`, although two other listings read the same constant and one of them has a different modelled floor.
5. Compare with `src/state.rs:955` (`page_start_bound`) and `src/state.rs:1005` (`page_of`), where the crate states the other halves of the listing rule once and has every listing read them.
