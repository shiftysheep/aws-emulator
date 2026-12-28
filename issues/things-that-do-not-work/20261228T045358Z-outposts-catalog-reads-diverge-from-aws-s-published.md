Issue-Source: trace-sweep-divergence
Issue-Trace: outposts-catalog-get-catalog-item
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: outposts-catalog-get-catalog-item outposts-catalog-list-catalog-items
Issue-Shape-Id: com.amazonaws.outposts#OutpostsOlafService
Issue-Key: outposts|GetCatalogItem|2xx->4xx|$.CatalogItem
Issue-Key: outposts|GetCatalogItem|2xx->4xx|status
Issue-Key: outposts|GetCatalogItem|2xx->2xx|$.CatalogItem.PowerKva
Issue-Key: outposts|ListCatalogItems|2xx->2xx|$.CatalogItems[*]
Issue-Finder-Service: com.amazonaws.outposts#OutpostsOlafService
Issue-Trace-Services: com.amazonaws.outposts#OutpostsOlafService
Issue-Commit: 458adc0c7e508b374089fbdf8fa0af4ca6b9a386

# outposts catalog reads diverge from AWS's published hardware catalog (3 causes)

> _Note: this issue was identified against the code base at commit `458adc0c7e508b374089fbdf8fa0af4ca6b9a386`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCatalogItem

## Description
3 net-new root causes, all in the single orderable-hardware catalog this service publishes (seeded by `crate::state::catalog_item_catalog` and read by both `ListCatalogItems` and `GetCatalogItem`): SKUs AWS publishes are absent from it, the catalog it does publish is a different list in a different order, and the one catalog item it does serve under a published SKU reports a `PowerKva` that differs in its last unit of least precision. Close all three before submitting.

Cause 1 of 3: GetCatalogItem answers 404 NotFoundException for catalog SKUs AWS publishes (fixture outposts-catalog-get-catalog-item, step task#6; same cluster at task#7..task#12 — 7 steps).
  AWS: Smithy `GetCatalogItem` — GET /catalog/item/{CatalogItemId}, success code 200, output `GetCatalogItemOutput{CatalogItem: CatalogItem}`; input `CatalogItemId: SkuCode` (@required, @httpLabel, @length 1..10, @pattern ^OR-[A-Z0-9]{7}$); modeled errors AccessDeniedException(403), InternalServerException(500), NotFoundException(404), ValidationException(400). The catalog is a fixed, service-published list of orderable rack configurations, not per-account inventory, so every SKU the catalog publishes resolves: the recording answers 200 with the whole `CatalogItem` for each SKU it asks for — e.g. the recorded item for the SKU at this step carries `ItemClass RACK`, `ItemStatus AVAILABLE`, `RackScalingType SINGLE_RACK`, `RackUnitHeight HEIGHT_42U`, `CurrentType AC`, `Dimensions OUTPOST_RACK`, `EC2Capacities [{Family m7i, MaxSize 48xlarge, Quantity 3}]`, `SupportedStorage [EBS]`, `SupportedUplinkGbps [10,40,100]`, `PowerKva` and `WeightLbs`. The requirement is that a SKU the service's own `ListCatalogItems` publishes is retrievable by `GetCatalogItem` and reports the same item; the particular SKU strings and hardware figures are the catalog's published data, not one run's values.
  Emulator: HTTP 404 instead of 200 for 7 consecutive lookups — replay reports `status: expected 200, got 404` and `$.CatalogItem: missing`. The handler resolves `store.catalog_item(&input.catalog_item_id)` and, finding nothing, raises `NotFoundException` with the identifier-echo message from `crate::state::identifier_not_found`. The SKUs are well-formed (they passed the modeled `^OR-[A-Z0-9]{7}$` boundary), so the refusal is purely that the seeded catalog does not contain them.
  Why: a client that reads the catalog and then fetches an item by SKU — an ordering/capacity-planning flow, a Terraform/CLI `get-catalog-item` after `list-catalog-items`, any inventory sync keyed on SKU — gets a 404 `NotFoundException` for hardware AWS publishes as available. Retry and error handling treat the SKU as nonexistent and the order flow dead-ends, with no way for the caller to distinguish a retired SKU from a catalog the emulator never seeded.
  Fix: the catalog seed the store is built from, not the lookup — `crate::state::catalog_item_catalog` (services/service-com-amazonaws-outposts-outpostsolafservice/src/state.rs), which must publish AWS's catalog rows under AWS's SKU codes; the `GetCatalogItem` handler itself is correct once a published SKU is present.
  Traces: outposts-catalog-get-catalog-item#task#6, plus task#7, task#8, task#9, task#10, task#11, task#12.

Cause 2 of 3: ListCatalogItems publishes a different catalog — different items in different positions — from the second row on (fixture outposts-catalog-list-catalog-items, step task#1).
  AWS: Smithy `ListCatalogItems` — GET /catalog/items, 200, output `{CatalogItems: CatalogItemListDefinition, NextToken: Token}`, @paginated(items: CatalogItems, pageSize: MaxResults); the operation "Lists the items in the catalog". A single page with no filters therefore reports the service's published catalog, in the catalog's own order, one `CatalogItem` per published configuration. The recording shows that list: position 1 is the MULTI_RACK c7i rack, position 5 the SINGLE_RACK m7i rack, and so on through at least 37 rows. The requirement is the catalog's membership and order as AWS publishes them, and that each row's `CatalogItemId`, `EC2Capacities`, `RackScalingType`, `SupportedUplinkGbps`/`SupportedUplinkGiB`, `SupportedStorage`, `PowerKva` and `WeightLbs` are that row's published hardware facts.
  Emulator: HTTP 200, but 34 of the answered rows diverge — `$.CatalogItems[0]`..`[31]`, `[35]`, `[36]` all mismatch. Each diverging index holds a different item than the recording: at index 1 the emulator answers `OR-G4Q39QN` (m7i+r7i, 13.300000190734863 kVA, 1432 lbs) where AWS publishes `OR-H2X6KJ3` (c7i, 1527 lbs), and at index 5 it answers `OR-J2D7RT6` (r5d 24xlarge, `SupportedUplinkGbps [10,40]`) where AWS publishes `OR-PDN6Z7T` (m7i 48xlarge, uplinks [10,40,100]). The emulator's catalog is its own generated list of rack rows, so both which SKUs exist and where they sit diverge.
  Why: the catalog is the entry point to ordering Outposts hardware. A client that pages it gets SKUs that do not exist at AWS and never sees the SKUs that do, so SKU-keyed code — capacity models, order templates, golden-file assertions on the catalog, any later `GetCatalogItem` or `CreateOrder` built from a listed SKU — is built on fabricated part numbers. Order-position dependence also breaks paging: a caller taking the first N rows gets the wrong hardware.
  Fix: the same catalog seed, `crate::state::catalog_item_catalog` in services/service-com-amazonaws-outposts-outpostsolafservice/src/state.rs, which must enumerate AWS's published rows in AWS's order; the paging and filter walk in src/ops/list_catalog_items.rs (`crate::state::page` over `store.catalog_items`) is correct and should keep reporting selected items whole. Note the previously RESOLVED issues 20261121T145507Z, 20261206T182602Z and 20261213T224806Z on this same catalog: a resolved issue does not cover a live divergence, and the catalog still diverges, which is why this is filed net-new.
  Traces: outposts-catalog-list-catalog-items#task#1.

Cause 3 of 3: the PowerKva of a published catalog item is serialized one ULP away from the value AWS reports (fixture outposts-catalog-get-catalog-item, step task#2).
  AWS: Smithy `CatalogItem$PowerKva` targets `CatalogItemPowerKva`, a `float` (single precision), documented "Information about the power draw of an item." — recorded behavior otherwise. For the SKU this step fetches, the recording answers 200 with `PowerKva` 14.161999702453612, i.e. the catalog's published 14.162 kVA as AWS renders that single-precision value on the wire. The requirement is that the answered number is the one AWS renders for the item's published power draw; it is a fixed catalog fact, not a per-run value.
  Emulator: HTTP 200 with every other member of the `CatalogItem` matching, but `$.CatalogItem.PowerKva: value_mismatch (expected 14.161999702453612, got 14.161999702453613)` — the stored figure is widened from 32-bit and printed at full double precision, so it lands one unit of least precision above AWS's rendering.
  Why: a client comparing the catalog against recorded/published values byte-for-byte — golden-file tests, catalog checksums, exact-equality power-budget assertions — sees the item as changed, and anything that round-trips the number through a decimal form carries the extra digit forward.
  Fix: the float serialization of `CatalogItem$PowerKva` together with the precision the catalog seed stores it at — services/service-com-amazonaws-outposts-outpostsolafservice/src/state.rs (`catalog_item_catalog`) and the `CatalogItem` serializer path; the value must be emitted as AWS renders a single-precision `float`, not as a double-widened expansion of it.
  Traces: outposts-catalog-get-catalog-item#task#2.

Not covered by anything open: the open outposts issues are 20261028T213649Z (UpdateOutpost/DeleteOutpost capacity-task gating) and 20261206T063239Z (UpdateSite Tags projection, which owns the only other cluster in this replay); the s3outposts and cloudformation entries are other services. Every prior catalog issue is RESOLVED.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (/__admin/health 200, :41321 data listener accepts), 18 fixtures replayed, 126 steps, 116 passed, 10 mismatched, 0 errored, 0 blocked, score 92.1%, 4 divergence clusters. One cluster (UpdateSite Tags) is owned by open issue 20261206T063239Z; the three below are unowned, carry no stub_path, and are all service=outposts.

Cause 1 — fixture outposts-catalog-get-catalog-item, step task#6, operation GetCatalogItem, verdict mismatch:
  expected_status 200, actual_status 404
  divergence_key: service=outposts|GetCatalogItem|status=200->404|keys=$.CatalogItem,status
  detail: status: expected 200, got 404; $.CatalogItem: missing (expected {'CatalogItemId': 'OR-PDN6Z7T', 'CurrentType': 'AC', 'Dimensions': 'OUTPOST_RACK', 'EC2Capacities': [{'Family': 'm7i', 'MaxSize': '48xlarge', 'Quantity': '3'}], 'ItemClass': 'RACK', 'ItemStatus': 'AVAILABLE', 'PowerKva': 11.239999771118164, 'RackScalingType': 'SINGLE_RACK', 'RackUnitHeight': 'HEIGHT_42U', 'SupportedStorage': ['EBS'], 'SupportedUplinkGbps': [10, 40, 100], 'SupportedUplinkGiB': [10, 40, 100], 'WeightLbs': 1639}, got None)
  affected_count 7: task#6, task#7, task#8, task#9, task#10, task#11, task#12 — seven published SKUs in a row refused.

Cause 2 — fixture outposts-catalog-list-catalog-items, step task#1, operation ListCatalogItems, verdict mismatch:
  expected_status 200, actual_status 200
  divergence_key: service=outposts|ListCatalogItems|status=200->200|keys=$.CatalogItems[0..31],$.CatalogItems[35],$.CatalogItems[36] (34 indices)
  detail (excerpt): $.CatalogItems[1]: expected {'CatalogItemId': 'OR-H2X6KJ3', 'EC2Capacities': [{'Family': 'c7i', 'MaxSize': '48xlarge', 'Quantity': '5'}], 'RackScalingType': 'MULTI_RACK', 'PowerKva': 14.161999702453612, 'WeightLbs': 1527, ...}, got {'CatalogItemId': 'OR-G4Q39QN', 'EC2Capacities': [{'Family': 'm7i', ...}, {'Family': 'r7i', ...}], 'PowerKva': 13.300000190734863, 'WeightLbs': 1432, ...}; $.CatalogItems[5]: expected 'OR-PDN6Z7T' (m7i 48xlarge x3, uplinks [10,40,100]), got 'OR-J2D7RT6' (r5d 24xlarge x3, uplinks [10,40]).

Cause 3 — fixture outposts-catalog-get-catalog-item, step task#2, operation GetCatalogItem, verdict mismatch:
  expected_status 200, actual_status 200
  divergence_key: service=outposts|GetCatalogItem|status=200->200|keys=$.CatalogItem.PowerKva
  detail: $.CatalogItem.PowerKva: value_mismatch (expected 14.161999702453612, got 14.161999702453613). No other member of that CatalogItem diverged.

Model evidence (smithy_query on services/service-com-amazonaws-outposts-outpostsolafservice/smithy-model/com-amazonaws-outposts-outpostsolafservice.json):
  query="operation", operation="GetCatalogItem" — GET /catalog/item/{CatalogItemId}, code 200, output {CatalogItem: CatalogItem}, input CatalogItemId: SkuCode (required, httpLabel, length 1..10, pattern ^OR-[A-Z0-9]{7}$), errors AccessDeniedException 403 / InternalServerException 500 / NotFoundException 404 / ValidationException 400.
  query="operation", operation="ListCatalogItems" — GET /catalog/items, code 200, output {CatalogItems, NextToken}, paginated(items=CatalogItems, pageSize=MaxResults).
  query="shape", shape="CatalogItem" — CatalogItemId: SkuCode; ItemStatus: CatalogItemStatus; EC2Capacities: EC2CapacityListDefinition; PowerKva: CatalogItemPowerKva (float) "Information about the power draw of an item."; WeightLbs (integer); SupportedUplinkGbps; SupportedStorage; RackScalingType.

Code read: src/ops/list_catalog_items.rs lines 147-210 (pages `store.catalog_items`, seeded "from crate::state::catalog_item_catalog and no operation mutates it"); src/ops/get_catalog_item.rs lines 157-169 (`store.catalog_item(&input.catalog_item_id)` -> NotFoundException with `crate::state::identifier_not_found`).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1 (representative, fixture outposts-catalog-get-catalog-item step task#6): GET /catalog/item/{CatalogItemId} for each SKU the recording fetches (the first is OR-PDN6Z7T). The emulator answers 404 NotFoundException for seven of them (task#6..task#12) where AWS answers 200 with the full CatalogItem. Confirm the cause by calling GET /catalog/items first: the refused SKUs are absent from the emulator's own listing.
3. Cause 2 (fixture outposts-catalog-list-catalog-items step task#1): GET /catalog/items with no filters and compare the answered CatalogItems list against the recording element by element. Indices 0-31, 35 and 36 hold different items than AWS publishes (index 1: OR-G4Q39QN instead of OR-H2X6KJ3; index 5: OR-J2D7RT6 instead of OR-PDN6Z7T).
4. Cause 3 (fixture outposts-catalog-get-catalog-item step task#2): GET /catalog/item/OR-H2X6KJ3 and read $.CatalogItem.PowerKva. The emulator serializes 14.161999702453613 where AWS reports 14.161999702453612; every other member of the item matches.
5. After fixing, re-replay both fixtures: outposts-catalog-get-catalog-item (task#2 and task#6..task#12) and outposts-catalog-list-catalog-items (task#1).
