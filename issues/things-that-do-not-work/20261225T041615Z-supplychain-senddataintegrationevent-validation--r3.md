Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 95b0710a84d679846c6c7a1bfcf540afdb4b1551

# A `data` payload carrying the `connection_id` internal field is accepted for an `asc`-namespace destination, which the member documents as not allowed

_Filed: 2026-12-25T04:16:15Z_
_Operation: SendDataIntegrationEvent | Class: validation_

> _Note: this issue was identified against the code base at commit `95b0710a84d679846c6c7a1bfcf540afdb4b1551`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `data` member of `SendDataIntegrationEventRequest` carries an explicit prohibition in its own documentation: for a dataset under the `asc` namespace the payload must not carry the `connection_id` internal field, because the service populates it. The handler never applies that prohibition.

The only judgement the handler makes about `data` is `crate::state::event_data_is_well_formed`, which parses the payload with `serde_json` and asks a single question — is it an object or an array? Nothing in the crate ever looks at the KEYS the payload carries (a repo-wide grep for `connection_id` finds only two doc comments and the raw model). So a send whose payload is `{"id":"one","connection_id":"c-1"}` is answered 200, the event is recorded, and the load into the `asc`-namespace destination is reported `SUCCEEDED` with no failure message — a client is told the service accepted a record carrying a field the member says it may not provide.

The destination's namespace is in the handler's hand on BOTH branches, so nothing is missing for the check:

* an entity-type send (every `eventType` other than `scn.data.dataset`) is loaded into the dataset the service keeps in `SERVICE_DATASET_NAMESPACE` (`"asc"`) — `entity_event_dataset_load` resolves that namespace by name, so the prohibition applies to every one of the fifteen entity types unconditionally;
* a `scn.data.dataset` send resolves `target.dataset_identifier` through `store.instance_dataset(..)` to a `DataLakeDatasetRecord` whose `namespace` field is right there — and that same resolved record is already read for a sibling judgement of the request (`dataset_load_primary_key_problem` inspects `dataset.schema`), so judging the request against the destination dataset is a thing this handler already does.

The crate quotes the very sentence it does not enforce, both in the handler's own contract header and in the state constant the `asc` namespace is named by.

## Evidence

The model sentence — `smithy_query(query="doc", shape="com.amazonaws.supplychain#SendDataIntegrationEventRequest", member="data")`:
```
"The data payload of the event, should follow the data schema of the target dataset, ...
 To send single data record, use JsonObject format; to send multiple data records, use JsonArray format.
 Note that for AWS Supply Chain dataset under asc namespace, it has a connection_id internal field
 that is not allowed to be provided by client directly, they will be auto populated."
```

The crate reproduces it verbatim and enforces nothing of it — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/send_data_integration_event.rs:85-90:
```
//! * `data` (DataIntegrationEventData, len 1..1048576) **required** — The data payload of the
//!   event, should follow the data schema of the target dataset, or see Data entities
//!   supported in AWS Supply Chain. To send single data record, use JsonObject format; to
//!   send multiple data records, use JsonArray format. Note that for AWS Supply Chain dataset
//!   under asc namespace, it has a connection_id internal field that is not allowed to be
//!   provided by client directly, they will be auto populated.
```
and src/state.rs:622-626, the one hand-written comment that cites the rule, using it only to justify a namespace constant:
```
/// SOURCE: the model singles it out wherever a service-managed dataset matters — the
/// `datasetTarget` member of `DataIntegrationFlowTarget` documents that "for AWS Supply
/// Chain dataset under asc namespace, it has a connection_id internal field that is not
/// allowed to be provided by client directly", and the entity `eventType` values each
/// "Send data to" one of those datasets.
```

The WHOLE of what the handler judges about `data` — src/ops/send_data_integration_event.rs:244-254:
```
        // The payload is parsed BEFORE anything is recorded: a `data` member that is not one
        // of the two JSON forms the member documents carries no record to load, so the send
        // is refused with the modelled 400 and the event is never recorded.
        if !crate::state::event_data_is_well_formed(&input.data) {
            return Err(SendDataIntegrationEventErrorModeled::ValidationException(
                ValidationException {
                    message: Some(crate::state::MALFORMED_EVENT_DATA_MESSAGE.to_string()),
                },
            )
            .into());
        }
```
backed by src/state.rs:1097-1100, which discards the parsed document:
```
pub fn event_data_is_well_formed(data: &str) -> bool {
    ::serde_json::from_str::<::serde_json::Value>(data)
        .is_ok_and(|payload| payload.is_object() || payload.is_array())
}
```

The destination namespace is already resolved in both branches. For an entity type — src/state.rs:2364-2375 (`entity_event_dataset_load`):
```
        let dataset_name = entity_event_dataset_name(event_type)?;
        ...
        let held = self
            .namespace(instance_id, SERVICE_DATASET_NAMESPACE)
            .is_some();
```
with `SERVICE_DATASET_NAMESPACE` = `"asc"` (src/state.rs:628). For `scn.data.dataset` — src/ops/send_data_integration_event.rs:323-330, which already judges the request against the resolved dataset:
```
                let primary_key_problem = match store
                    .instance_dataset(&input.instance_id, &target.dataset_identifier)
                {
                    Some(dataset) => crate::state::dataset_load_primary_key_problem(
                        &target.operation_type,
                        &dataset.schema,
                        &target.dataset_identifier,
                    ),
```
(`DataLakeDatasetRecord` carries `namespace` — src/state.rs:709-732.)

Repo-wide grep for `connection_id` in this crate matches only src/state.rs:624 and src/ops/send_data_integration_event.rs:89 (plus the raw model) — no code path reads it.

Test coverage: tests/all/data_integration_event_send.rs:1093-1160 (`a_payload_that_is_not_the_documented_json_is_refused`) pins only the narrower rule its own header states — "a payload that is not well-formed JSON, or is JSON that is neither an object nor an array, carries no record at all". Its accepted rows are `{"id": "sim-1"}`, `{}`, `[{...},{...}]` and `[]` against `eventType: "scn.data.inventorylevel"` (an entity type, whose destination is the `asc` namespace), so no test pins the acceptance of a payload carrying `connection_id`.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. POST /api-data/data-integration/instance/{instanceId}/data-integration-events with {"eventType":"scn.data.inventorylevel","eventGroupId":"group-one","data":"{\"id\":\"one\",\"connection_id\":\"c-1\"}"}.
3. Observe HTTP 200 and an `eventId`, although the destination is the `asc`-namespace `inv_level` dataset and the `data` member documents `connection_id` as "not allowed to be provided by client directly".
4. GET /api-data/data-integration/instance/{instanceId}/data-integration-events/{eventId} and observe `datasetTargetDetails.datasetLoadExecution.status` = `SUCCEEDED` with no `message` — the load of a record carrying a client-supplied internal field is reported as having succeeded.
5. Repeat with the explicit-target form: PUT a namespace and a dataset under `asc` (e.g. .../namespaces/asc/datasets/inbound_order with a schema), then POST the event with {"eventType":"scn.data.dataset","eventGroupId":"group-two","data":"{\"id\":\"one\",\"connection_id\":\"c-1\"}","datasetTarget":{"datasetIdentifier":"arn:aws:scn:us-east-1:<account>:instance/{instanceId}/namespaces/asc/datasets/inbound_order","operationType":"APPEND"}} and observe HTTP 200 again.
