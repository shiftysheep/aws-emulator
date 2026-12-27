Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 35ef80de1f0dc52336163578e3625ff89c825ddd

# instance_wire calls `Instance` "the one structure of this service whose WIRE form carries members the on-disk model does not declare", while two sibling modules in the same crate exist for exactly that reason

_Filed: 2026-12-26T20:09:49Z_
_Operation: GetInstance | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `35ef80de1f0dc52336163578e3625ff89c825ddd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/instance_wire.rs` is the hand-written schema and codec for the `Instance` shape the instance reads answer with, and its header states the census of this crate's unmodelled wire members: it calls `Instance` "the one structure of this service whose WIRE form carries members the on-disk model does not declare".

Two sibling modules in the same directory contradict that. `flow_wire.rs` exists because `DataIntegrationFlow` and its dataset ends carry `managedBy`, `triggerOptions`, `datasetId` and `datasetType`, none of which `com.amazonaws.supplychain#DataIntegrationFlow` declares; `flow_execution_wire.rs` exists because a flow-execution response carries `arguments`, which `com.amazonaws.supplychain#DataIntegrationFlowExecution` does not declare. Both name `instance_wire.rs` as the module written for the same reason, and both append their extra members under the same `com.amazonaws.supplychain.recorded` namespace that `instance_wire.rs` invented for its two.

This header is the census a later reader — or a model refresh that has to move these members into place and put the derive back — works from, so a sentence claiming there is only one such structure sends that reader to one of three files. (`event_load_wire.rs`'s own uniqueness claim is about a different property — a structure that LEAVES OUT a `@required` member — and is not what is wrong here.)

## Evidence

The claim, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/instance_wire.rs:3-4:
```
//! The schema and the codec for [`Instance`], the one structure of this service whose WIRE
//! form carries members the on-disk model does not declare.
```

The first contradiction, src/ops/types/flow_wire.rs:3-4 and :10-14:
```
//! The `DataIntegrationFlow` shape as the flow reads answer it, with the members the WIRE
//! carries and the on-disk model does not declare.
```
```
//! derive at all. The flow read answers three such members — `managedBy` and
//! `triggerOptions` on the flow itself, and `datasetId`/`datasetType` on each dataset end of
//! its pipeline — so the schema and the codec for the shapes that carry them are written out
//! here, exactly as the derive would emit them, from a member list that can be longer than
//! the model's. The same module as `types/instance_wire.rs` does for `Instance`.
```

The second, src/ops/types/flow_execution_wire.rs:3-4 and :10-14:
```
//! The `DataIntegrationFlowExecution` shape as the flow-execution reads answer it, with the
//! member the WIRE carries and the on-disk model does not declare.
```
```
//! derive at all. A recorded flow-execution response carries one such member — `arguments`,
//! the arguments the run was carried out with — so the schema and the codec for the reported
//! shape are written out here, exactly as the derive would emit them, from a member list
//! that is longer than the model's. The same module as `types/flow_wire.rs`,
//! `types/instance_wire.rs` and `types/event_load_wire.rs` are for their shapes.
```

The model confirming both extra member sets are unmodelled — `smithy_query(query="shape", shape="DataIntegrationFlow,DataIntegrationFlowExecution")` lists `DataIntegrationFlow` as instanceId/name/sources/transformation/target/createdTime/lastModifiedTime (no `managedBy`, no `triggerOptions`) and `DataIntegrationFlowExecution` as instanceId/flowName/executionId/status/sourceInfo/message/startTime/endTime/outputMetadata (no `arguments`).

Test coverage: the reported member sets are exercised by tests/all/instance_lifecycle.rs, tests/all/data_integration_flows.rs and tests/all/flow_executions.rs; correcting this sentence touches no schema, no response and no test.

## Steps to Reproduce

1. Open services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/instance_wire.rs and read lines 3-4: `Instance` is called "the one structure of this service whose WIRE form carries members the on-disk model does not declare".
2. Open src/ops/types/flow_wire.rs lines 3-14: the same statement is made for `DataIntegrationFlow` and its dataset ends, naming instance_wire.rs as the module doing it for `Instance`.
3. Open src/ops/types/flow_execution_wire.rs lines 3-14: the same statement is made for `DataIntegrationFlowExecution`'s `arguments`, naming flow_wire.rs, instance_wire.rs and event_load_wire.rs together.
4. Ask the model for those two shapes (`smithy_query(query="shape", shape="DataIntegrationFlow,DataIntegrationFlowExecution")`): neither declares `managedBy`, `triggerOptions` or `arguments`, so three structures — not one — carry unmodelled wire members.
