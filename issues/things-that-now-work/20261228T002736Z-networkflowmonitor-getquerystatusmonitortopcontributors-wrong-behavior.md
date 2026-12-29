Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 8d29e9a3ecbfde59e12cc99cd28a5108e08eb253

# is_query_id's census says every operation with no absence to report refuses a malformed queryId on its form alone, while the three GetQueryStatus*TopContributors serve one

_Filed: 2026-12-28T00:27:36Z_
_Operation: GetQueryStatusMonitorTopContributors | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8d29e9a3ecbfde59e12cc99cd28a5108e08eb253`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::is_query_id` carries this crate's statement of WHICH operations examine a `queryId`'s FORM and refuse a value that is not an identifier this service mints. The census it states is "the operations that have no absence to report about an id" — i.e. every top-contributors operation whose model declares no `ResourceNotFoundException`, with only the performance-monitor plane excluded by name.

Six operations are in that set (`smithy_query(query="digest")`: none of them declares `ResourceNotFoundException`):

* `StopQueryMonitorTopContributors`, `StopQueryWorkloadInsightsTopContributors`, `StopQueryWorkloadInsightsTopContributorsData` — these DO call `is_query_id` and refuse a non-UUID with `invalid_query_id`;
* `GetQueryStatusMonitorTopContributors`, `GetQueryStatusWorkloadInsightsTopContributors`, `GetQueryStatusWorkloadInsightsTopContributorsData` — these call `is_query_id` nowhere. They hand the raw value straight to `reported_query_status`, which answers the terminal `SUCCEEDED` for anything it cannot resolve, so `queryId=not-a-query-id` is answered `200 {"status":"SUCCEEDED"}`.

Half the census therefore does the opposite of what the census says. The crate's OTHER statement of the same rule is the narrower, correct one: `invalid_query_id`'s doc scopes the form check to "an operation with an EMPTY output shape and no modelled absence", which is the three stops only (a status read has a `@required` `status`, not an empty output). Two statements of one rule in one module, and the broader one is false.

The defect is the false census, not the handler behaviour: the serving behaviour of the three status readers is pinned, with a stated reason, by `tests/all/query_lifecycle.rs`. A reader or fixer following `is_query_id`'s doc would add the form check to the three `GetQueryStatus*TopContributors` handlers and break exactly those pinned rows. The sentence has to name the operations that actually make the check — the same correction the already-fixed census issue 20261216T144058Z-networkflowmonitor-getquerystatusmonitortopcontributors-error-response.md made for `query_owner_missing`'s census in this very file.

## Evidence

The census, `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1663-1674`:

    /// Whether `value` has the FORM of a top-contributors `queryId`: the same UUID shape
    /// ([`is_uuid_shaped`]) every identifier this service generates takes, and the one
    /// [`query_id`] mints.
    ///
    /// `queryId` is a plain `String` in the model, so nothing before a handler runs
    /// narrows it; the form is still part of the request's SHAPE, and the operations that
    /// have no absence to report about an id ([`invalid_query_id`]) refuse it on that form
    /// alone. The performance-monitor plane's reads report an absence instead, and its
    /// handles are not identifiers at all, so none of them asks this.
    pub fn is_query_id(value: &str) -> bool {
        is_uuid_shaped(value)
    }

The crate's other, narrower statement of the same rule — `src/state.rs:2038-2043` (doc of `invalid_query_id`):

    /// A value that cannot be an id this service minted names no query under any state of
    /// the store, so nothing is resolved before it is refused — which is what makes it the
    /// only check an operation with an EMPTY output shape and no modelled absence has left
    /// to make: such an operation serves every well-formed id, whatever it resolves to
    /// ([`...::stop_query`]), and refuses
    /// only a value that is not an identifier at all.

The operation that DOES make the check — `src/ops/stop_query_monitor_top_contributors.rs:159-171`:

            // The FORM of the `queryId` first, and it is the ONLY identifier this
            // operation examines: a value that is not of the shape this service's
            // internally-generated ids take names no query under any state of the store,
            // so it is a fault in the request itself — the modelled 400
            // ([`crate::state::invalid_query_id`]) — decided before the store is reached.
            if !crate::state::is_query_id(&input.query_id) {

The three the census claims and that never ask — `src/ops/get_query_status_monitor_top_contributors.rs:181-192`:

            // Neither the monitor nor the query id gates this read: the operation models
            // no `ResourceNotFoundException` and its `status` is `@required`, so an
            // identifier the store cannot resolve is reported as the terminal status of
            // work nobody is running rather than as a refusal.
            let status = state.reported_query_status(
                crate::state::QueryKind::MonitorTopContributors,
                &input.monitor_name,
                &input.query_id,
            );

(verbatim counterparts at `src/ops/get_query_status_workload_insights_top_contributors.rs:214-222` and `src/ops/get_query_status_workload_insights_top_contributors_data.rs:215-223`, neither of which mentions `is_query_id`.) The helper under them, `src/state.rs:1504-1512`: `self.query(kind, owner, query_id).map_or(QueryStatus::Succeeded, |query| query.status)`.

The model side that puts all six operations in the census's set (`smithy_query(query="digest")`): `GetQueryStatusMonitorTopContributors` errors `["ServiceQuotaExceededException"]`, `GetQueryStatusWorkloadInsightsTopContributors` `["ServiceQuotaExceededException"]`, `GetQueryStatusWorkloadInsightsTopContributorsData` `["ServiceQuotaExceededException"]`, and the three `StopQuery*` likewise — none declares `ResourceNotFoundException`.

Test coverage that pins the BEHAVIOUR the census contradicts (and that a fixer following the census would break) — `tests/all/query_lifecycle.rs:916-975`:

        // Each row carries the id and whether a `StopQuery*` SERVES it: the stop models no
        // absence and has nothing to report about an id that resolves to no query, so the
        // one thing it examines is the id's FORM ...
        for (case, stop_is_served) in [
            ("00000000-0000-4000-9000-000000000000", true),
            ...
            ("not-a-query-id", false),
            ("0", false),
        ] {
            ...
                let status = plane.status(*family, case).await;
                assert_eq!(status.status, 200, ...);
                assert_eq!(status.text("status"), "SUCCEEDED", ...);

and `tests/all/stop_query_malformed_id_refusal.rs` / `tests/all/stop_query_identifier_form.rs:217` (`"String [{{{query_id}}}] is not a valid UUID"`), which pin the stops' refusal.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/state.rs:1667-1671`: the form check belongs to "the operations that have no absence to report about an id", with only the performance-monitor plane excluded.
2. List that set from the model (`smithy_query(query="digest")`): the three top-contributors `StopQuery*` AND the three `GetQueryStatus*TopContributors` — six operations, none of which declares `ResourceNotFoundException`.
3. Grep the crate for `is_query_id`: the only handler call sites are the three `stop_query_*top_contributors*.rs` files. None of the three `get_query_status_*top_contributors*.rs` handlers calls it.
4. Read `src/state.rs:2038-2043`, the doc of `invalid_query_id`: the same rule stated NARROWLY, as the check "an operation with an EMPTY output shape and no modelled absence" makes — which excludes the status readers, whose `status` member is `@required`. The two statements in one module disagree.
5. Drive the two siblings of one URI family with the same value: `GET /monitors/<name>/topContributorsQueries/not-a-query-id/status` answers 200 `{"status":"SUCCEEDED"}`, while `DELETE /monitors/<name>/topContributorsQueries/not-a-query-id` answers 400 `ValidationException` "String [{not-a-query-id}] is not a valid UUID" — the two sides of the census answering one value oppositely.
6. Confirm the behaviour is the pinned one and the doc is the defect: `tests/all/query_lifecycle.rs:920-975` asserts exactly those two answers for `"not-a-query-id"`, so adding the form check to the status readers to satisfy `is_query_id`'s census would fail that test.
