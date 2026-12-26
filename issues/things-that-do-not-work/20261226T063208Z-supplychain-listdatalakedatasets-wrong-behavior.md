Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 222f654cb267f6ee7bee2602815d7f2a3b57a2ef

# The instance-authorization census claims all five data-lake dataset routes carry BOTH name labels, contradicting its own table, its own constant doc and the crate's test census

_Filed: 2026-12-26T06:32:08Z_
_Operation: ListDataLakeDatasets | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `222f654cb267f6ee7bee2602815d7f2a3b57a2ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/instance_authorization.rs` is the module that OWNS the "which routes hold a name label back" rule, and its header enumerates those routes. It states that the data-lake dataset family is "the five data-lake dataset routes, whose URI carries BOTH the namespace the dataset lives in (`DataLakeNamespaceName`) and the dataset's own name (`DataLakeDatasetName`)". That is false of one of the five: `ListDataLakeDatasets` is addressed at `/api/datalake/instance/{instanceId}/namespaces/{namespace}/datasets` and carries only the `namespace` label — it has no dataset `name` label at all.

Three places in the crate say so, and the header contradicts every one of them: the table the header points at gives the `ListDataLakeDatasets` row a single label; the `DATA_LAKE_DATASET_NAME` constant two hundred lines below says that shape is the `name` label of the "four single-dataset data-lake routes"; and the crate's own test census spells the same set as "The four routes whose URI carries BOTH data-lake dataset labels".

The header is the single statement of the ordering rule for this whole surface — the place a later reader goes to learn which labels a route holds back and which constraint each is held to — so a census that overstates one family by one route and mis-describes its URI shape is the kind of drift the module exists to prevent. (The five-route membership itself is correct and was established by the fix for 20261206T085551Z; the defect is the "whose URI carries BOTH" clause that was attached to all five.)

## Evidence

The claim, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs:80-86:
```
//! The routes this covers are the ones that ask step 2 and address a resource of the
//! authorized instance BY NAME: the four data-integration flow routes and the two
//! flow-execution routes (`DataIntegrationFlowName`), the four data-lake namespace routes
//! (`DataLakeNamespaceName`), and the five data-lake dataset routes, whose URI carries BOTH
//! the namespace the dataset lives in (`DataLakeNamespaceName`) and the dataset's own name
//! (`DataLakeDatasetName`) — every one of them asks step 2, so every one of them judges its
//! name labels after it.
```

The table the header points at, same file, instance_authorization.rs:453-457 — one label, not both:
```
    (
        "ListDataLakeDatasets",
        crate::ops::types::LIST_DATA_LAKE_DATASETS_INPUT_SCHEMA,
        &[("namespace", &DATA_LAKE_NAMESPACE_NAME)],
    ),
```
while each of the other four dataset rows holds two, e.g. instance_authorization.rs:466-473 (`GetDataLakeDataset`): `&[("namespace", &DATA_LAKE_NAMESPACE_NAME), ("name", &DATA_LAKE_DATASET_NAME)]`.

The constant doc in the same file, instance_authorization.rs:273-275 — FOUR:
```
/// `DataLakeDatasetName`, the shape the `name` label of the four single-dataset data-lake
/// routes targets (the same query with `shape="DataLakeDatasetName"`:
/// `@length(min: 1, max: 75)` with `@pattern`).
```

The crate's own test census of the same set, tests/all/constraint_refusal_wording.rs:2502-2504 — FOUR, and it names `ListDataLakeDatasets`'s URI separately at :2497-2500:
```
/// The four routes whose URI carries BOTH data-lake dataset labels — the `namespace` the
/// dataset lives in (`DataLakeNamespaceName`) and its own `name` (`DataLakeDatasetName`) —
/// addressed at `instance_id` with those two labels.
```

The model agrees with the table, not the header: `ListDataLakeDatasets` is `GET /api/datalake/instance/{instanceId}/namespaces/{namespace}/datasets` with input members `instanceId`, `namespace`, `nextToken`, `maxResults` and no dataset `name` (OPERATIONS.md:177-179).

Test coverage: the name-label ordering is pinned by `tests/all/constraint_refusal_wording.rs` through `dataset_name_routes` (the four two-label routes) and the separate `list_datasets_path` single-label route — i.e. the tests already encode the four/one split the header denies, so correcting the header changes no response and no test.

## Steps to Reproduce

1. Open services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/instance_authorization.rs and read the header at lines 80-86: it asserts that the five data-lake dataset routes each carry BOTH the `namespace` and the dataset `name` label.
2. Read the `NAME_LABELS_KEPT_OFF_THE_WALK` row for `ListDataLakeDatasets` at lines 453-457 of the same file: it holds exactly one label, `("namespace", &DATA_LAKE_NAMESPACE_NAME)`.
3. Read the `DATA_LAKE_DATASET_NAME` doc at lines 273-275 of the same file: it says that shape is the `name` label of the "four single-dataset data-lake routes".
4. Read tests/all/constraint_refusal_wording.rs:2497-2504: `list_datasets_path` is given its own helper and `dataset_name_routes` is documented as "The four routes whose URI carries BOTH data-lake dataset labels".
5. Confirm against the model: smithy_query(query="operation", operation="ListDataLakeDatasets") lists no dataset `name` member.
