Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 222f654cb267f6ee7bee2602815d7f2a3b57a2ef

# flow_wire's census of the unmodelled members a flow read reports says "three" and then names four, contradicting the same file's own count of the dataset-end pair

_Filed: 2026-12-26T06:32:08Z_
_Operation: GetDataIntegrationFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `222f654cb267f6ee7bee2602815d7f2a3b57a2ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/types/flow_wire.rs` exists to hand-write the schema and codec for the flow shapes whose wire form carries members the on-disk model does not declare, and its header states how many such members there are. It says the flow read answers "three such members" and then names four of them: `managedBy` and `triggerOptions` on the flow, plus `datasetId` and `datasetType` on each dataset end.

The same file settles the count of the second pair at two, and the code emits four member schemas, one per name. The two sibling modules written for the same reason establish the convention that the number counts member NAMES: `instance_wire.rs` says "two such members" over two names, and `flow_execution_wire.rs` says "one such member" over one name. By that convention this header should read four.

This is the census a later reader (or a model refresh that moves these members into place) works from, so a count that disagrees with the member list under it is drift in the one place that is supposed to state it.

## Evidence

The claim, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/flow_wire.rs:9-12:
```
//! the derive at all. The flow read answers three such members — `managedBy` and
//! `triggerOptions` on the flow itself, and `datasetId`/`datasetType` on each dataset end of
//! its pipeline — so the schema and the codec for the shapes that carry them are written out
//! here, exactly as the derive would emit them, from a member list that can be longer than
```

The same file counting the second pair as TWO, flow_wire.rs:31-33:
```
//! that runs on inputs. So the modelled types keep their derive and their constraints, and
//! the types below — which carry the two recorded members beside the modelled ones — are
//! used only where a flow is REPORTED.
```

The four member schemas the file actually emits — flow_wire.rs:297 and :298-305 on the dataset ends:
```
    (M_DATASET_ID, dataset_id, "datasetId", 2, opt, recorded(string)),
    (
        M_DATASET_TYPE,
        dataset_type,
        "datasetType",
        3,
        req,
        recorded(string)
    ),
```
and flow_wire.rs:558-566 on the flow itself:
```
    (M_MANAGED_BY, managed_by, "managedBy", 7, req, recorded(string)),
    (
        M_TRIGGER_OPTIONS,
        trigger_options,
        "triggerOptions",
        8,
        opt,
        recorded(struct_of(DataIntegrationFlowTriggerOptions))
    ),
```

The convention the sibling modules set — src/ops/types/instance_wire.rs:10 ("`Instance` has two such members — `primaryDomain` and `idcPortalDomain`") and src/ops/types/flow_execution_wire.rs:10 ("A recorded flow-execution response carries one such member — `arguments`"): in both, the number equals the count of member names that follow.

Test coverage: the reported member set is exercised through the flow read/listing suites (tests/all/data_integration_flows.rs, tests/all/flow_tagging.rs); correcting the count touches no schema, no response and no test.

## Steps to Reproduce

1. Open services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/ops/types/flow_wire.rs and read the header at lines 9-12: it says "three such members" and then names `managedBy`, `triggerOptions`, `datasetId` and `datasetType` — four.
2. Read line 32 of the same file: the dataset-end pair is counted there as "the two recorded members".
3. Count the `recorded(...)` member entries the file emits: flow_wire.rs:297, :298-305, :558 and :559-566 — four.
4. Compare the sibling modules written for the same reason: src/ops/types/instance_wire.rs:10 ("two such members" over two names) and src/ops/types/flow_execution_wire.rs:10 ("one such member" over one name).
