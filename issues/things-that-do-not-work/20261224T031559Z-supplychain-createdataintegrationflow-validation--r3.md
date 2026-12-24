Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 792dc16099051573fd116caccc430fba394209ce

# A FIELD_PRIORITY dedupe strategy naming a field the target dataset does not have — or one that IS a primary key — is stored and read back

_Filed: 2026-12-24T03:15:59Z_
_Operation: CreateDataIntegrationFlow | Class: validation_

> _Note: this issue was identified against the code base at commit `792dc16099051573fd116caccc430fba394209ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DataIntegrationFlowFieldPriorityDedupeField$name` is documented with an explicit requirement about the dataset the strategy's end names: "Must exist in the dataset and not be a primary key." The flow writes never ask that question.

`flow_configuration_problem` (the one rule both flow writes apply to a submitted pipeline) judges a dataset end's `dedupeStrategy` only through `dedupe_strategy_problem`, which asks a single thing: whether a strategy declaring `type: FIELD_PRIORITY` also carries a `fieldPriority` member. Nothing anywhere in the crate looks at the field NAMES that configuration carries. So `PUT`/`PATCH` of a flow whose dataset target names a dataset the instance's lake does hold, with `dedupeStrategy.fieldPriority.fields = [{"name": "no_such_field", "sortOrder": "DESC"}]` — or with the dataset's own primary-key field named there — is answered 200, the strategy is persisted, and `GetDataIntegrationFlow` reports it back verbatim, although the model says such a field name is not one the configuration may carry.

The crate already has everything the check needs and already performs the analogous judgement elsewhere: `SendDataIntegrationEvent` resolves a request-named dataset through `instance_dataset` and then refuses the call by reading that dataset's `schema` (`dataset_load_primary_key_problem`, which inspects `schema.primaryKeys`). The flow write holds the same store guard and resolves the same dataset ends (`flow_to_wire` -> `dataset_id` -> `instance_dataset`), so the dataset's `schema.fields` and `schema.primaryKeys` are there to read at the point `flow_configuration_problem` is asked — the rule is simply not asked.

(Where a dataset end's identifier resolves to no dataset of the instance's lake there is nothing to judge, which is how the crate already treats such an end — `flow_source_run_info` returns `None` for it — so this gap is only about an end whose dataset the lake does hold.)

## Evidence

The model sentence, `smithy_query(query="shape", shape="DataIntegrationFlowFieldPriorityDedupeField")`:
```
"name": {"target": "DataIntegrationFlowFieldPriorityDedupeFieldName", "required": true,
         "length": {"min": 1, "max": 100}, "pattern": "^[a-z0-9_]+$",
         "doc": "<p>The name of the deduplication field. Must exist in the dataset and not be a primary key.</p>"}
```
(and `DataIntegrationFlowDatasetOptions$dedupeStrategy`: "The deduplication strategy to dedupe the data records sharing same primary key values of the target dataset.")

The whole of what the crate judges about a strategy — services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:1307-1319:
```
fn dedupe_strategy_problem(options: Option<&DataIntegrationFlowDatasetOptions>) -> Option<String> {
    let strategy = options?.dedupe_strategy.as_ref()?;
    typed_configuration_problem(
        "dedupeStrategy.type",
        &strategy.r#type,
        DATA_INTEGRATION_FLOW_DEDUPE_STRATEGY_TYPE_VALUES,
        &[(
            "dedupeStrategy.fieldPriority",
            FLOW_DEDUPE_STRATEGY_TYPE_FIELD_PRIORITY,
            strategy.field_priority.is_some(),
        )],
    )
}
```
Its two call sites, state.rs:1353-1360 (each source's dataset options) and state.rs:1379-1386 (the target's) — neither passes the dataset, so neither can reach a schema. A repo-wide grep for the member finds no other reader: `field_priority|fieldPriority|FIELD_PRIORITY` matches only state.rs:1147-1150, 1299-1316 and src/ops/types/shared_types.rs:168, 336, 344.

The handler that asks it, src/ops/create_data_integration_flow.rs:216-227 (the update does the same at src/ops/update_data_integration_flow.rs:236-247):
```
        if let Some(problem) = crate::state::flow_configuration_problem(
            &input.sources,
            &input.transformation,
            &input.target,
        ) {
```
— called with `store` already locked (create_data_integration_flow.rs:176 `let mut store = state.lock();`), so the lake is in hand.

The sibling check that DOES judge a request against a resolved dataset's schema, src/ops/send_data_integration_event.rs:306-313:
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
with state.rs:956-968 reading `schema.primary_keys` through `dataset_schema_has_primary_keys` (state.rs:937-942), and state.rs:2288-2301 (`instance_dataset`) resolving an identifier against the addressed instance's lake.

Test coverage: tests/all/data_integration_flows.rs:1140-1298 (`a_declared_dedupe_strategy_type_without_its_configuration_is_refused`) and :1324-1440 (the update twin) pin only the narrower rule its own header states — "the `type` of a dataset end's deduplication strategy is the discriminator for the member that configures it". Its accepted rows build field names with `field_priority()` (tests/all/data_integration_flows.rs:1088-1094, `format!("field_{index}")`) against `dataset_identifier(&instance_id, "default", "orders")` (:1150), a dataset no case in that test ever creates — so no test pins the acceptance of a dedupe field name against a dataset the lake holds.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. PUT /api/datalake/instance/{instanceId}/namespaces/warehouse with {} to create a namespace.
3. PUT /api/datalake/instance/{instanceId}/namespaces/warehouse/datasets/orders with {"schema":{"name":"Orders","fields":[{"name":"id","type":"STRING","isRequired":true},{"name":"qty","type":"INT","isRequired":false}],"primaryKeys":[{"name":"id"}]}} — 200.
4. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow with sources=[{"sourceType":"S3","sourceName":"raw","s3Source":{"bucketName":"supply-landing","prefix":"raw/"}}], transformation={"transformationType":"NONE"}, and target={"targetType":"DATASET","datasetTarget":{"datasetIdentifier":"arn:aws:scn:us-east-1:<account>:instance/{instanceId}/namespaces/warehouse/datasets/orders","options":{"dedupeRecords":true,"dedupeStrategy":{"type":"FIELD_PRIORITY","fieldPriority":{"fields":[{"name":"no_such_field","sortOrder":"DESC"}]}}}}}.
5. Observe HTTP 200: the flow is created although `no_such_field` does not exist in the dataset the strategy's end names, which the member documents as a requirement.
6. Repeat step 4 with "name":"id" — the dataset's declared primary key — and observe HTTP 200 again, although the member documents that the field must "not be a primary key".
7. GET /api/data-integration/instance/{instanceId}/data-integration-flows/orders-flow and observe the stored strategy reported back verbatim.
