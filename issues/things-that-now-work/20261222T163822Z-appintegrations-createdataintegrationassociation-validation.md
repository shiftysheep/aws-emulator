Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: c98ffc4b987e521b996fa78c48864df999f8a9a4

# The shared ExecutionConfiguration rule validates the on-demand window's documented time format but never the ScheduleConfiguration's

_Filed: 2026-12-22T16:38:22Z_
_Operation: CreateDataIntegrationAssociation | Class: validation_

> _Note: this issue was identified against the code base at commit `c98ffc4b987e521b996fa78c48864df999f8a9a4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::execution_configuration_problem` is the ONE rule both `CreateDataIntegrationAssociation` and `UpdateDataIntegrationAssociation` apply to an `ExecutionConfiguration`. For `ExecutionMode: ON_DEMAND` it goes past presence and judges the VALUES: `OnDemandConfiguration.StartTime` and `EndTime` must parse as the "Unix/epoch string in milliseconds" their member docs describe (via the crate's own `epoch_millis` helper), and the window must not end before it starts. For `ExecutionMode: SCHEDULED` the function stops at the presence check: line 771 (`let on_demand = config.on_demand_configuration.as_ref()?;`) returns `None` immediately, because a SCHEDULED configuration is required to carry NO on-demand block — so no member of `ScheduleConfiguration` is ever looked at.

`ScheduleConfiguration.FirstExecutionFrom` carries a documented value format of exactly the same kind as the two members the helper does check ("as an Unix/epoch timestamp in milliseconds or in ISO-8601 format"). The consequence on the wire is that one half of the same request member is judged and the other is not: `{"ExecutionMode":"ON_DEMAND","OnDemandConfiguration":{"StartTime":"yesterday"}}` is refused HTTP 400 and persists nothing, while `{"ExecutionMode":"SCHEDULED","ScheduleConfiguration":{"ScheduleExpression":"rate(1 hour)","FirstExecutionFrom":"yesterday"}}` is accepted HTTP 200, persisted, and read back verbatim by `ListDataIntegrationAssociations` — a stored start date that names no instant.

Note for whoever fixes this: `FirstExecutionFrom` admits TWO documented forms (epoch milliseconds OR ISO-8601), so `epoch_millis` alone is not the whole check — a value in either documented form must stay acceptable. The same `ScheduleConfiguration` shape also arrives on `CreateDataIntegration` as `ScheduleConfig`, which calls no schedule check at all.

## Evidence

Smithy, `smithy_query(query="shape", shape="ScheduleConfiguration")` — the member's own documented format:

    "FirstExecutionFrom": {"target": "NonBlankString", ..., "doc": "<p>The start date for objects to import in the first flow run as an Unix/epoch timestamp in\n      milliseconds or in ISO-8601 format.</p>"}

the sibling members the SAME helper judges, `smithy_query(query="shape", shape="OnDemandConfiguration")`:

    "StartTime": {... "doc": "<p>The start time for data pull from the source as an Unix/epoch string in\n      milliseconds</p>"}

The helper's own doc, which states the value rule it applies and names only the on-demand block — `src/state.rs:731-734`:

    /// is never part of a configuration this service could act on. On top of that an
    /// `OnDemandConfiguration`'s `StartTime` and `EndTime` are documented as "an Unix/epoch
    /// string in milliseconds", so a value that is not one names no instant, and a window
    /// whose end precedes its start names no window.

The code that checks one block and returns before the other — `src/state.rs:771-782`:

    let on_demand = config.on_demand_configuration.as_ref()?;
    let start = epoch_millis(&on_demand.start_time).ok_or_else(|| {
        format!(
            "OnDemandConfiguration.StartTime must be a Unix/epoch time in milliseconds, got {}.",
            on_demand.start_time
        )
    });

(for `ExecutionMode: SCHEDULED` the `?` on line 771 ends the function, since `src/state.rs:765-770` has already required `on_demand_configuration` to be absent), and the parser it skips — `src/state.rs:935-939`:

    /// `value` read as the "Unix/epoch string in milliseconds" an `OnDemandConfiguration`
    /// time is documented to be, or `None` when it is not one.
    fn epoch_millis(value: &str) -> Option<u64> {
        value.parse::<u64>().ok()
    }

The handlers that call it: `src/ops/create_data_integration_association.rs:214-218` (`.and_then(crate::state::execution_configuration_problem)`) and `src/ops/update_data_integration_association.rs:193-195`.

Test coverage: the on-demand half IS pinned — `tests/all/request_judged_before_stored_state.rs:159-165` sends `("a StartTime that is no epoch time", json!({ "ExecutionMode": "ON_DEMAND", "OnDemandConfiguration": { "StartTime": "yesterday" } }))` and asserts `(400, "InvalidRequestException")`. No row of `illegal_execution_configurations()` carries a `SCHEDULED` block with a malformed `FirstExecutionFrom`, and every `FirstExecutionFrom` any test sends is a numeric epoch string (`tests/all/data_integration_associations.rs:197`, `tests/all/update_clock.rs:227,235`, `tests/all/data_integrations.rs:105`, `tests/all/server_defaulted_members.rs:414`), so nothing pins the permissive behaviour or states a reason for it.

## Steps to Reproduce

1. POST /dataIntegrations with {"Name":"sched","KmsKey":"<a resolvable key>","SourceURI":"s3://feed-bucket"} — HTTP 200; note the minted Id.
2. POST /dataIntegrations/{Id}/associations with {"ClientId":"c","ExecutionConfiguration":{"ExecutionMode":"ON_DEMAND","OnDemandConfiguration":{"StartTime":"yesterday"}}} — HTTP 400 InvalidRequestException, the refusal src/state.rs:772-777 computes.
3. Create a second integration and POST /dataIntegrations/{Id2}/associations with {"ClientId":"c","ExecutionConfiguration":{"ExecutionMode":"SCHEDULED","ScheduleConfiguration":{"ScheduleExpression":"rate(1 hour)","FirstExecutionFrom":"yesterday"}}} — observe HTTP 200 and a minted DataIntegrationAssociationId.
4. GET /dataIntegrations/{Id2}/associations — the stored association reports "FirstExecutionFrom": "yesterday", a start date in neither documented form, although the same request's on-demand equivalent is refused in step 2.
5. PATCH /dataIntegrations/{Id2}/associations/{AssociationId} with the same SCHEDULED body — observe HTTP 200 as well: src/ops/update_data_integration_association.rs:193-195 calls the same helper and reaches the same early return.
