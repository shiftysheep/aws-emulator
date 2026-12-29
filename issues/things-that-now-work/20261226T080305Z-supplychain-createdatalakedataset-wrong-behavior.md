Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: d695f3e7c669b72c475d4b6d70e29f86ded1191c

# Two doc references in state.rs name a helper `flow_dataset_end_identity` this crate does not have; the function is `flow_dataset_end_type`

_Filed: 2026-12-26T08:03:05Z_
_Operation: CreateDataLakeDataset | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d695f3e7c669b72c475d4b6d70e29f86ded1191c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` twice points the reader at `[`flow_dataset_end_identity`]` as the place that decides a flow dataset end's type and the place that names a dataset by its `dataset_id` — once in the doc of `SERVICE_DATASET_NAMESPACE` and once in the doc of `DataLakeDatasetRecord::dataset_id`, the field `CreateDataLakeDataset` mints. No such item exists in this crate: the function is `flow_dataset_end_type`, and the one site that links it correctly (`flow_to_wire`) spells it that way.

Both references are rustdoc intra-doc links, so they resolve to nothing and the crate's own cross-reference web is broken at exactly the two places a reader goes to learn why a dataset owns a stable `dataset_id` and what distinguishes an `asc` dataset from a customer one. The crate's whole method is to state each rule once and link to that one statement; a link naming an item that does not exist defeats that for the dataset-end identity rule.

## Evidence

The two references to a helper that does not exist:

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:627
```
/// defined, which is what [`flow_dataset_end_identity`] reports a dataset end's type from.
```

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:716-719
```
    /// RECORDED behaviour, not modelled: no member of the `DataLakeDataset` shape carries
    /// it, so no dataset read reports it — but a flow that reads or writes this dataset
    /// names it by this id ([`flow_dataset_end_identity`] and
    /// [`ComAmazonawsSupplychainGalaxypublicapigatewayState::dataset_id`]), which is why the
```

The item that actually exists, and the site that links it correctly:

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:1228
```
pub fn flow_dataset_end_type(dataset_identifier: &str) -> String {
```

services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state.rs:2522
```
    /// ([`flow_dataset_end_type`]).
```

A crate-wide grep finds `flow_dataset_end_identity` at exactly those two doc lines and nowhere else — no definition, no use.

The field whose doc carries one of the stale links is the one `CreateDataLakeDataset` mints: `src/ops/create_data_lake_dataset.rs:356-358` (`// The id the service gives this dataset, minted once here ...` / `dataset_id: crate::state::fresh_dataset_id(),`). Coverage of the behaviour both links describe: `tests/all/data_integration_flows.rs` (the flow read's `datasetId`/`datasetType` member-for-member comparison at :432-493).

## Steps to Reproduce

1. Grep the service crate for `flow_dataset_end_identity` — it appears only at src/state.rs:627 and src/state.rs:718, both inside doc comments as an intra-doc link.
2. Grep for `flow_dataset_end_type` — the function is defined at src/state.rs:1228 and linked correctly at src/state.rs:2522.
3. Observe that the two bracketed references name an item this crate does not define, so they resolve to nothing.
