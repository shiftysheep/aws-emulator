Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 35ef80de1f0dc52336163578e3625ff89c825ddd

# CreateDataIntegrationFlow asks its store-reading dedupe-field rule BEFORE the instance state gate, the one rule the crate says precedes every store read a write makes

_Filed: 2026-12-26T20:09:49Z_
_Operation: CreateDataIntegrationFlow | Class: error-response_

> _Note: this issue was identified against the code base at commit `35ef80de1f0dc52336163578e3625ff89c825ddd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/instance_authorization.rs` states exactly where the instance state machine (`instance_mutation_refusal`, the gate that refuses a write addressed to an instance whose deletion has been accepted) sits in a write's sequence: it is asked "once every value of the request that can be judged without reading the store has been judged … and before the handler looks the addressed resource up".

`CreateDataIntegrationFlow` breaks that split. It asks TWO of its own rules before the gate: `flow_configuration_problem`, which judges the request alone (correct, nothing is read), and `store.flow_dedupe_field_problem`, which the handler's own comment introduces as "the rest of that same rule, which needs the DATASET each end names" — it resolves each dataset end against the store's data lake and reads that dataset's schema. That is a store read placed ahead of the gate the crate says precedes store reads.

Every sibling write of this crate puts its store-reading rule AFTER the gate: `UpdateDataIntegrationFlow` asks the gate first and only then runs the very same `flow_configuration_problem` / `flow_dedupe_field_problem` pair over the configuration the flow would end up with; `SendDataIntegrationEvent` asks the gate first and only then resolves `datasetTarget` against the lake; `CreateDataLakeNamespace` and `CreateDataLakeDataset` ask the gate before their conflict and namespace lookups.

Observable effect: one request body addressed to an instance whose deletion was accepted is refused two different ways by the create and the update of the same flow. The create answers the dedupe clause (`dedupeStrategy.fieldPriority.fields.name <field> does not exist in dataset <arn>`), telling the caller to correct a value in a request that could not have been served either way; the update answers the state-machine sentence (`Instance must be in Active state to perform this operation.`) the module says that write is refused with.

## Evidence

The rule, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:44-49:
```
//! whose deletion has been accepted is refused by the instance's state machine
//! ([`instance_mutation_refusal`], `ValidationException`) rather than served and then
//! discarded. It is asked once every value of the request that can be judged without
//! reading the store has been judged — a caller whose request is itself invalid is told
//! that, exactly as the boundary walk would have told it — and before the handler looks the
//! addressed resource up, so a refused write touches nothing.
```

The create asking a STORE-READING rule first — src/ops/create_data_integration_flow.rs:229-242 (the handler's own words that it reads the store), then the gate at :250-253:
```
        // The rest of that same rule, which needs the DATASET each end names: a deduplication
        // field a dataset end's strategy ranks records by must be a field of that dataset and
        // must not be part of its primary key, so a strategy naming any other field is refused
        // with the modelled 400 rather than stored as a strategy that deduplicates by nothing.
        if let Some(problem) =
            store.flow_dedupe_field_problem(&input.instance_id, &input.sources, &input.target)
```
```
        // The instance's STATE MACHINE, asked once the address has resolved and every value
        // the request carries has been judged: ...
        if let Some(message) = crate::service::instance_authorization::instance_mutation_refusal(
            &store,
            &input.instance_id,
        ) {
```

That the helper reads the store, src/state.rs:1380-1383:
```
/// Asked of the schema of the dataset the end RESOLVES to
/// ([`ComAmazonawsSupplychainGalaxypublicapigatewayState::instance_dataset`]), exactly as the
/// event send asks [`dataset_load_primary_key_problem`] of it, so an end whose identifier
/// names no dataset of this instance's lake has no schema to judge against and is left alone.
```

The sibling that does it the other way round — src/ops/update_data_integration_flow.rs:218-219 (gate) then :255-262 (the same two checks):
```
        if let Some(message) =
            crate::service::instance_authorization::instance_mutation_refusal(&store, &instance_id)
```
```
        let problem = crate::state::flow_configuration_problem(
            effective_sources,
            transformation.as_ref().unwrap_or(&stored.transformation),
            effective_target,
        )
        .or_else(|| {
            store.flow_dedupe_field_problem(&instance_id, effective_sources, effective_target)
        });
```
and src/ops/send_data_integration_event.rs:278 (gate) ahead of its own dataset resolution at :323-330.

Test coverage: tests/all/deletion_window_writes.rs drives the gate for "the create, the update and the delete of each kind of resource an instance holds (namespace, dataset, flow)" (its header, lines 18-22), and tests/all/flow_dedupe_fields.rs pins the dedupe clauses; no row combines a deletion-window create with an invalid dedupe field, which is why the inverted order is not caught.

## Steps to Reproduce

1. Create an instance and wait for it to become Active; create a namespace and a dataset in it whose schema declares fields `qty` and a primary key `id`.
2. DELETE /api/instance/{instanceId} — the deletion is accepted and the instance moves to `Deleting` (the record stays readable for the whole window).
3. Inside that window, PUT /api/data-integration/instance/{instanceId}/data-integration-flows/flow-two with a DATASET target naming that dataset and a FIELD_PRIORITY `dedupeStrategy` whose field is `not_a_field`.
4. Observe 400 `ValidationException` with the dedupe clause `dedupeStrategy.fieldPriority.fields.name not_a_field does not exist in dataset <arn>` — a value to correct, although no create could have been served for this instance at all.
5. Send the same body as PATCH … /data-integration-flows/flow-one (an existing flow) inside the same window: 400 `ValidationException` "Instance must be in Active state to perform this operation." — the sentence src/service/instance_authorization.rs:44-49 says a write addressed to a deleting instance is refused with.
