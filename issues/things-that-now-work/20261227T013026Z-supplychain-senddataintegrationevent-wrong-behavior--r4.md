Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 970936186917e9b8172a67ed4625bbb34687d6df

# The stored event's `datasetTargetDetails` is documented as set only for the DATASET event type, while the send sets it for every entity event type too

_Filed: 2026-12-27T01:30:26Z_
_Operation: SendDataIntegrationEvent | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `970936186917e9b8172a67ed4625bbb34687d6df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DataIntegrationEventRecord::dataset_target_details` carries a doc comment stating the record keeps it only for the one event type that names its own target dataset (`scn.data.dataset`, which the crate spells `DATA_INTEGRATION_EVENT_TYPE_DATASET`). The handler that writes the record does the opposite: its catch-all arm sets the field from `entity_event_dataset_load` for EVERY other event type, and that helper always answers `Some(DataIntegrationEventDatasetTargetDetails { .. })` for a type `ENTITY_EVENT_DATASETS` names — so an `scn.data.inventorylevel` send stores the member, and `GetDataIntegrationEvent` / `ListDataIntegrationEvents` report it.

The CODE is the half pinned by evidence: `entity_event_dataset_load`'s own doc cites the recording ("RECORDED: the recorded read of an entity event reports a succeeded load, and carries no `message` member at all"), and a fixed issue in this backlog (`20261209T172115Z-supplychain-senddataintegrationevent-wrong-behavior--r2`) is what put that arm there. So the defect is the stale rule on the record field, which is now the only statement in the crate saying an entity event stores no load at all — a later reader taking it at face value would delete the entity-event load the recording requires. The fix is to restate the field's rule to match what the crate stores and why; no response and no existing test changes.

## Evidence

Record field, stating the rule — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:866-868:
```
    /// Set only for the event type that targets a data-lake dataset directly; the model
    /// makes the member optional for exactly that reason.
    pub dataset_target_details: Option<DataIntegrationEventDatasetTargetDetails>,
```

The handler breaking it — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:362-367:
```
            // Every other type is loaded into the data entity the service keeps for it, which
            // no client addresses and which the instance came with, so the load is reported
            // without naming a dataset and reaches its succeeded status for every instance
            // this store holds a data lake for. The pair above has already been settled, so
            // neither mismatched pairing reaches this arm.
            _ => store.entity_event_dataset_load(&input.instance_id, &input.event_type),
```
and that helper always answers `Some(..)` for an entity type — state.rs:2451-2464:
```
        Some(DataIntegrationEventDatasetTargetDetails {
            dataset_identifier: None,
            operation_type: DATASET_LOAD_OPERATION_TYPE_APPEND.to_string(),
            dataset_load_execution: DataIntegrationEventDatasetLoadExecutionDetails {
                status: if held { ... DATASET_LOAD_STATUS_SUCCEEDED ... } else { ... },
```
with its own doc at state.rs:2408-2410 naming the evidence for that behaviour: "RECORDED: the recorded read of an entity event reports a succeeded load, and carries no `message` member at all, for an instance whose lake no caller had created a dataset in."

The record's projection copies the member straight through — state.rs:873-882 (`to_wire`): `dataset_target_details: self.dataset_target_details.clone(),`.

Test coverage of the behaviour the comment denies: tests/all/data_integration_event_send.rs and tests/all/data_integration_event_sends.rs exercise entity-type sends and their reported load; no test asserts the field is absent for an entity type, so correcting the comment leaves every test green.

## Steps to Reproduce

1. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:866-868 — the field is documented as "Set only for the event type that targets a data-lake dataset directly".
2. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:314-368 — the `_ =>` arm, reached by every `eventType` other than `scn.data.dataset`, assigns `store.entity_event_dataset_load(..)` into `dataset_target_details`.
3. Read state.rs:2434-2465 — `entity_event_dataset_load` returns `Some(DataIntegrationEventDatasetTargetDetails { .. })` for every `eventType` that `entity_event_dataset_name` resolves, i.e. all 15 entries of `ENTITY_EVENT_DATASETS`.
4. Observe the contradiction: the field is set for 16 of the 16 `DataIntegrationEventType` values, not for the one its own doc names.
