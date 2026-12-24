Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: b733c09429e2b3c431f6f4c7bd60513250822e2a

# A flow run carries out no write into the flow's target: no object is put under an S3 target's prefix and no dataset target is loaded, so a flow chained onto another flow's target dataset never runs

_Filed: 2026-12-17T03:23:24Z_
_Operation: CreateDataIntegrationFlow | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `b733c09429e2b3c431f6f4c7bd60513250822e2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A data-integration flow in this crate is a pipeline that only ever READS. `CreateDataIntegrationFlow` persists the flow's `target` (an S3 bucket+prefix, or a data-lake dataset), begins the runs the definition owes (`start_due_flow_runs`) and follows its S3 sources (`watch_written_flow`), and each run is recorded, settled to SUCCEEDED by the clock, and reported with the source it read — but nothing is ever written at the other end. The crate's own comment states this outright: "The flow's transformation and the write into its target are not carried out — no object is written under an S3 target's prefix and no dataset target is loaded".

Two consequences are observable without leaving this emulator:

1. An S3-TARGET flow produces nothing in S3. A client that creates a flow reading `s3://<bucket>/<prefix>/` and writing to `s3://<bucket>/exports`, puts an object under the source prefix, polls `ListDataIntegrationFlowExecutions` until the run reports `SUCCEEDED`, and then lists `exports/` in the S3 emulator finds it empty forever. The crate already reaches S3 in-process through the very same operation callback to LIST the source (`list_source_keys` in `follow`), so the transport the write would travel is already wired and used; only the write is absent.

2. A DATASET-TARGET flow propagates nothing to the flows reading that dataset. The crate states the rule for a dataset load itself — "every load of records into that dataset is a change at that source and begins one run of each flow reading it" — and implements it in `begin_flow_runs_for_dataset_load`. That function has exactly ONE caller in the whole crate, `SendDataIntegrationEvent`, because the crate asserts "This service's one loader of a dataset is `SendDataIntegrationEvent`". So a dataset loaded by a SEND begins the downstream flow's run, while the same dataset "loaded" by a flow whose target it is begins nothing: `DataIntegrationFlowExecutionRecord::settle` moves the run to SUCCEEDED and calls nothing. Two flows chained through one dataset (flow A: S3 -> dataset X, flow B: dataset X -> S3) therefore never chain, although the crate holds the whole mechanism for the identical change when a send makes it.

The model documents the operation as moving data, not merely as recording a definition: "Enables you to programmatically create a data pipeline to ingest data from source systems such as Amazon S3 buckets, to a predefined Amazon Web Services Supply Chain dataset (product, inbound_order) or a temporary dataset along with the data transformation query provided with the API."

This is NOT the gap closed by the fixed issue `20261210T183412Z-supplychain-createdataintegrationflow-event-propagation` (an S3-sourced flow producing no flow execution at all). That fix wired the SOURCE side — the following, the per-object run and its `arguments.s3SourceLocations` — and its own new comment is where the TARGET side is admitted as still absent.

## Evidence

The crate admitting the gap, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_s3_ingestion.rs:131-139:
```
    /// WHAT A RUN ACCOUNTS FOR: the OBJECT it read, which is what the modelled execution
    /// reports of its source (`DataIntegrationFlowS3Source`, and the locations the run's
    /// `arguments` carries). The flow's transformation and the write into its target are not
    /// carried out — no object is written under an S3 target's prefix and no dataset target is
    /// loaded — which is equally true of a run begun over a data-lake dataset
    /// ([`ServiceState::start_due_flow_runs`]): this service holds no engine that evaluates a
    /// flow's SQL, and a run reports only what is recorded here. Whatever a flow's target
    /// comes to be loaded with is its own issue, and a reader of a target reports it from the
    /// store that OWNS it rather than from a run.
```

The model sentence the operation is documented with, `smithy_query(query="doc", shape="CreateDataIntegrationFlow")`:
```
Enables you to programmatically create a data pipeline to ingest data from source systems such as Amazon S3 buckets, to a predefined Amazon Web Services Supply Chain dataset (product, inbound_order) or a temporary dataset along with the data transformation query provided with the API.
```

The rule the crate states for a load into a dataset, src/state/flow_dataset_load.rs:6-9:
```
//! RULE: a flow a caller writes runs when the data at one of its sources changes
//! ([`super::FLOW_TRIGGER_TYPE_SOURCE_CHANGE`]), and for a DATASET source the data at the
//! source is the records of the data-lake dataset it names — so every load of records into
//! that dataset is a change at that source and begins one run of each flow reading it.
```
and the sentence that limits it to one producer, src/state/flow_dataset_load.rs:16:
```
//! This service's one loader of a dataset is `SendDataIntegrationEvent`, whose accepted event
```

That `begin_flow_runs_for_dataset_load` has exactly one caller — a repo-wide grep for `begin_flow_runs_for_dataset_load|start_due_flow_runs|begin_flow_s3_runs` under this crate finds its only call site at src/ops/send_data_integration_event.rs:428-430:
```
        if let Some(dataset_arn) = loaded_dataset_arn {
            store.begin_flow_runs_for_dataset_load(&input.instance_id, &dataset_arn, now);
        }
```
while the flow writes reach only the read side, src/ops/create_data_integration_flow.rs:290 (`store.start_due_flow_runs(&output.instance_id, &output.name, now);`) and src/ops/update_data_integration_flow.rs:260.

The settlement that ends a run and propagates nothing, src/state.rs:1586-1593:
```
    /// Settle this run at `at`, the instant the clock owed it its terminal status: it
    /// SUCCEEDED, so it ends then and still carries no failure message, and nothing further
    /// is owed — which is what keeps every later read of the run identical.
    pub fn settle(&mut self, at: SystemTime) {
        self.status = Some(FLOW_EXECUTION_STATUS_SUCCEEDED.to_string());
        self.end_time = Some(at);
        self.settle_due = None;
    }
```

That the in-process S3 transport is already wired for the source listing, src/state/flow_s3_ingestion.rs:293-303 (`list_source_keys(callback, region, &Source { bucket: source.bucket_name.clone(), ... })`).

Test coverage: tests/all/flow_s3_source_ingestion.rs:256-266 builds every flow of that suite with an S3 target (`"target": { "targetType": "S3", "s3Target": { "bucketName": BUCKET, "prefix": "exports" } }`) and asserts only the runs (`assert_run_over_an_object`, :276-306, checks `sourceInfo` and `arguments.s3SourceLocations`); no test in the crate asserts anything under `exports/`. tests/all/flow_dataset_load_runs.rs:307 pins the downstream rule for the send only ("RULE: a load of records into a data-lake dataset is a change at the data of that dataset,"); no test chains two flows through one dataset.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`.
2. Create the bucket `supply-landing` in the S3 emulator.
3. PUT /api/data-integration/instance/{instanceId}/data-integration-flows/orders-export with sources = [{"sourceType":"S3","sourceName":"landing","s3Source":{"bucketName":"supply-landing","prefix":"orders/"}}], transformation = {"transformationType":"NONE"} and target = {"targetType":"S3","s3Target":{"bucketName":"supply-landing","prefix":"exports"}} — 200.
4. PUT an S3 object at `orders/2026-01-01.csv` and poll GET /api-data/data-integration/instance/{instanceId}/data-integration-flows/orders-export/executions until the run reports `status` = `SUCCEEDED` with `arguments.s3SourceLocations` = ["s3://supply-landing/orders/2026-01-01.csv"].
5. List `s3://supply-landing/exports/` in the S3 emulator — empty, and it stays empty however long the run has been SUCCEEDED: the pipeline the create documents as ingesting data wrote nothing at its target.
6. Now the dataset half: PUT /api/datalake/instance/{instanceId}/namespaces/warehouse (namespace) and PUT .../namespaces/warehouse/datasets/orders with a schema carrying primary keys.
7. PUT a flow `load-orders` with the same S3 source and target = {"targetType":"DATASET","datasetTarget":{"datasetIdentifier":"arn:aws:scn:<region>:<account>:instance/{instanceId}/namespaces/warehouse/datasets/orders"}}, and a second flow `read-orders` whose source is that same dataset and whose target is S3.
8. PUT another object under `orders/`, wait for `load-orders` to report a SUCCEEDED run, then GET .../data-integration-flows/read-orders/executions — only the one run the create of `read-orders` began over the records the dataset already held; the load `load-orders` is documented as performing begins no further run.
9. For contrast, POST /api-data/data-integration/instance/{instanceId}/data-integration-events with eventType = scn.data.dataset and datasetTarget naming the same dataset — `read-orders` immediately gains a new run, i.e. the crate propagates a dataset load made by a send and not the identical change made by a flow's own target.
