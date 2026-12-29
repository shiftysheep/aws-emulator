Issue-Severity: LOW
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 8ade9021dce1240ca345eb4fc9161553444179d1

# page_of claims the walk (and the store lock) is bounded by the page size, while its own filter branch walks the whole store — every ListPendingMaintenanceActions call does

_Filed: 2026-12-26T19:08:05Z_
_Operation: ListPendingMaintenanceActions | Class: pagination_

> _Note: this issue was identified against the code base at commit `8ade9021dce1240ca345eb4fc9161553444179d1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::page_of` is the one page-boundary walk every listing of this crate answers from, and its doc comment states two rules that cannot both hold:

* a record the request's filters exclude "contributes no entry and the walk carries on past it" (state.rs:993-994), and
* "Only the records up to the end of the page are visited, so the work done — and the lock held — is bounded by the page size rather than by the store." (state.rs:1003-1004)

The code under that comment implements the first and breaks the second: an excluded record hits `continue` (state.rs:1018-1020) and the walk goes on, so the records visited — and settled, and held under the store mutex — are bounded by the STORE, not by the page size. The page-size check is reached only for records the filter selects.

`ListPendingMaintenanceActions` is where the divergence is total rather than partial. Its selector is `!record.pending_maintenance_actions.is_empty()` (list_pending_maintenance_actions.rs:193), and nothing in this crate ever schedules a pending maintenance action: both cluster-minting handlers store `pending_maintenance_actions: Vec::new()` with a comment saying a maintenance action becomes pending "when the service schedules an update for the cluster, which no request does" (create_cluster.rs:383-386; restore_cluster_from_snapshot.rs:363-364). So on any store built through the API, every single call to this operation walks and settles EVERY cluster record — up to `MAX_CLUSTERS` — under the store lock, mints no cursor and answers an empty page, however small a `maxResults` the request named.

The crate repeats the false bound in its own test suite header ("The records the walk never reaches (those past the end of the page) are untouched, so the work stays bounded by the page size.", tests/all/listing_walks_settle_every_record_they_visit.rs:9-11) while that same suite's rows drive filters that select NOTHING (`snapshotType=automated`, `clusterArn` of an absent cluster) and then assert that every record in the store was settled — i.e. the suite's passing assertions are the proof that the stated bound does not hold.

The page contents, the cursor and every response stay as they are; what is wrong is that one of the two rules the walk's own doc states about itself is false of the code beneath it (and of the operation whose filter excludes everything).

## Evidence

The two contradictory halves of one doc comment — `src/state.rs:993-994` and `src/state.rs:1003-1004`:
```
/// * a record the request's filters exclude contributes no entry and the walk carries
///   on past it, because such a record is not data this request is answered with at all;
...
/// Only the records up to the end of the page are visited, so the work done — and the
/// lock held — is bounded by the page size rather than by the store.
```

The code that implements the first and breaks the second — `src/state.rs:1016-1025`:
```
    for (key, record) in records.range_mut((first, std::ops::Bound::Unbounded)) {
        record.settle_reported();
        if !selects(record) {
            continue;
        }
        if items.len() == page_size {
            next_token = Some(encode_page_token(token_key, tag, key));
            break;
        }
        items.push(project(record));
    }
```
(the `page_size` check is reached only for selected records, so excluded records are visited without limit)

The selector that excludes every record of a store built through the API — `src/ops/list_pending_maintenance_actions.rs:187-195`:
```
        } = state::page_of(
            &mut guard.clusters,
            &token_key,
            state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
            first,
            page_size,
            &|record| !record.pending_maintenance_actions.is_empty(),
            &|record| record.as_resource_pending_maintenance_action(),
        );
```

…because no request ever makes one pending — `src/ops/create_cluster.rs:383-386`:
```
                // Nothing is pending for a cluster the service has only just created: a
                // maintenance action becomes pending when the service schedules an update
                // for the cluster, which no request does.
                pending_maintenance_actions: Vec::new(),
```

The same false bound restated in the suite that covers this walk — `tests/all/listing_walks_settle_every_record_they_visit.rs:9-11`:
```
//! happens to end decides what status its next call meets. The records the walk never
//! reaches (those past the end of the page) are untouched, so the work stays bounded by
//! the page size.
```
while that suite's own rows select nothing at all — `tests/all/listing_walks_settle_every_record_they_visit.rs:435-444`:
```
        (
            "clusterArn of a cluster this store does not hold",
            |_, absent| (format!("clusterArn={}", label(absent)), Vec::new()),
        ),
...
        ("snapshotType=automated", |_, _| {
            ("snapshotType=automated".to_string(), Vec::new())
        }),
```
and then assert every stored record was settled (`assert_settled` over `stored_snapshot_arns`, lines 493-499) — which is only possible because the walk visited all of them.

Test coverage of the walk as it stands: `tests/all/listing_walks_settle_every_record_they_visit.rs`, `tests/all/one_page_boundary_walk_serves_every_listing.rs`, `tests/all/paged_reads_settle_every_record_visited.rs`, `tests/all/maintenance_and_restore.rs::listing_pending_maintenance_actions_reports_only_the_resources_with_something_pending`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` at line 993 and read the bullet: an excluded record "contributes no entry and the walk carries on past it".
2. Read lines 1003-1004 of the same comment: "Only the records up to the end of the page are visited, so the work done — and the lock held — is bounded by the page size rather than by the store."
3. Read the loop at lines 1016-1025: `if !selects(record) { continue; }` precedes `if items.len() == page_size { ... break; }`, so the page-size break is unreachable for records the filter excludes and the walk runs to the end of the map.
4. Read `src/ops/list_pending_maintenance_actions.rs:193`: the selector is `!record.pending_maintenance_actions.is_empty()`.
5. Read `src/ops/create_cluster.rs:383-386` and `src/ops/restore_cluster_from_snapshot.rs:363-364`: both minting handlers store an empty pending-action list and state that no request ever schedules one, so the selector above excludes every cluster a client can create.
6. Create N clusters, then call `GET /pending-actions?maxResults=1`: the response is an empty page with no `nextToken`, but the walk visited and called `settle_reported` on all N cluster records while holding the store lock — the work was bounded by the store, not by `maxResults`.
7. Read `tests/all/listing_walks_settle_every_record_they_visit.rs:9-11` for the same claim, then lines 435-444 and 493-499: the suite drives filters that select nothing and asserts every stored record was settled, which the stated bound forbids.
