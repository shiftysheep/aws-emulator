Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.networkflowmonitor#NetworkFlowMonitor
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# StartQueryPerformanceMonitor accepts a filterParameters.field the operation's own documentation does not list as filterable

_Filed: 2026-12-29T12:06:27Z_
_Operation: StartQueryPerformanceMonitor | Class: validation_

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartQueryPerformanceMonitor`'s `filterParameters` member documentation enumerates the fields a TOP_PATHS query may be filtered on — `local_az_id`, `remote_az_id` and `impact_level`. The handler checks nothing about `field`: `FilterParameter.field` targets a bare `String` (no `@pattern`, no enum), so the boundary validator cannot narrow it, and the handler hands the request's list straight to `performance_query_terms`, which stores it verbatim on the query record.

Consequence, on input the model admits: a start carrying `filterParameters: [{"field": "not_a_column", "operator": "EQUALS", "values": ["x"]}]` is ACCEPTED with 200 and a `queryId`, the record keeps that filter, and the later `GetQueryResultsPerformanceMonitor` answers the full TOP_PATHS column schema as though the caller had named a filterable column. A caller that misspells a field name (`local_az` for `local_az_id`) is told nothing and reads results it believes were narrowed. The refusal that is missing is the `ValidationException` (HTTP 400) this operation already models and that this crate already answers every other unacceptable member with (`state::field_validation`).

The crate is not missing the knowledge, only the check: `src/state/query_schema.rs` holds the TOP_PATHS column catalog and its header names exactly those three fields as the filterable ones, with a unit test asserting they are columns of the type — the catalog is consulted on the way OUT (`query_fields`) but never on the way IN. `operator`, the sibling member of the same structure, IS held to its enum by the boundary validator, so `field` is the one member of a filter nothing constrains.

## Evidence

The model sentence that states which fields are filterable — `smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`:

    The filters for the query, to return a subset of the top paths. For a TOP_PATHS query, you can
    filter on the following fields:
      local_az_id: The Availability Zone ID of the local end of a path
      remote_az_id: The Availability Zone ID of the remote end of a path
      impact_level: The impact level of a path

the same sentence transcribed into the handler's own header — `services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/start_query_performance_monitor.rs:67-70`:

     67: //! * `filterParameters` (FilterParameters, len 0..10) — The filters for the query, to return
     68: //!   a subset of the top paths. For a TOP_PATHS query, you can filter on the following
     69: //!   fields: local_az_id: The Availability Zone ID of the local end of a path remote_az_id:
     70: //!   The Availability Zone ID of the remote end of a path impact_level: The impact level of a

The handler, which checks the window, the owner and the store quota and then passes the filters through untouched — `src/ops/start_query_performance_monitor.rs:238-249`:

    238:         let query_id = state.start_query(
    239:             crate::state::QueryKind::PerformanceMonitor,
    240:             &input.monitor_name,
    241:             crate::state::performance_query_terms(
    242:                 &input.query_type,
    243:                 input.filter_parameters.unwrap_or_default(),
    244:             ),

and `src/state/performance_monitors.rs:327-332`, which stores the list as handed in:

    327: pub fn performance_query_terms(query_type: &str, filters: Vec<FilterParameter>) -> QueryTerms {
    328:     QueryTerms::Paths {
    329:         query_type: query_type.to_string(),
    330:         filters,
    331:     }
    332: }

The model side that makes `field` unconstrained while its sibling `operator` is an enum — `smithy_query(query="shape",shape="FilterParameter")`: `"field": {"target": "String", "required": true}` (no pattern, no length, no enum) versus `"operator": {"target": "FilterOperator", "required": true, "type": "enum"}`.

The catalog this crate already holds, naming those three fields — `src/state/query_schema.rs:23-28`:

     23: //! The three columns `StartQueryPerformanceMonitor`'s own `filterParameters`
     24: //! documentation names as the filterable fields of a top-paths query — `local_az_id`,
     25: //! `remote_az_id` and `impact_level`
     26: //! (`smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`)
     27: //! — are columns of that type's result set, which is what ties the catalog back to
     28: //! the model.

and its unit test, `src/state/query_schema.rs:180-190` (`the_filterable_fields_of_a_top_paths_query_are_columns_of_its_results`), which asserts `["local_az_id", "remote_az_id", "impact_level"]` are columns of TOP_PATHS.

Test coverage: `tests/all/performance_query_schema.rs` and `tests/all/query_lifecycle.rs` drive `StartQueryPerformanceMonitor` with filters end to end, and `src/state/query_handles.rs`'s unit tests cover "the ten filters the model allows at most" — every one of them uses a documented field name (`local_az_id`, `field_<n>` in the handle tests, which never reach a handler), so no test sends a `field` the documentation does not list and the acceptance is unobserved.

## Steps to Reproduce

1. Read `smithy_query(query="doc",shape="StartQueryPerformanceMonitorInput",member="filterParameters")`: "For a TOP_PATHS query, you can filter on the following fields: local_az_id ... remote_az_id ... impact_level".
2. Read `src/ops/start_query_performance_monitor.rs:176-249`: the handler checks `inverted_window`, the performance monitor's existence, `start_time_beyond_look_back` and `MAX_QUERIES`, then calls `state.start_query(..., performance_query_terms(&input.query_type, input.filter_parameters.unwrap_or_default()), ...)`. Nothing anywhere on the path inspects `FilterParameter::field`.
3. Boot the emulator and `CreatePerformanceMonitor(monitorName="pm", targets=[{type: "AWS::EC2::VPC", identifier: "arn:aws:ec2:us-east-1:000000000000:vpc/vpc-1"}])`.
4. `POST /performance-monitors/pm/queries` with `{"startTime": <1h ago>, "endTime": <now>, "queryType": "TOP_PATHS", "filterParameters": [{"field": "not_a_column", "operator": "EQUALS", "values": ["x"]}]}`. Observed: HTTP 200 with a `queryId`, and the off-list field persisted on the query record. Expected: the `ValidationException` (400) the operation models for a member it will not accept, naming `filterParameters`, since the documentation lists the only fields a TOP_PATHS query can be filtered on.
5. Poll `GET /performance-monitors/pm/queries/{queryId}/results`: once the query succeeds it reports the full TOP_PATHS column schema (`src/state/query_schema.rs:53-74`) as though the bogus filter had been applied, so a caller that misspelled a field name cannot tell.
