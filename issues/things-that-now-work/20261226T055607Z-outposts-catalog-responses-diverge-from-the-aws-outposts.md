Issue-Source: trace-sweep-divergence
Issue-Trace: outposts-catalog-get-catalog-item
Issue-Step: task#5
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
Issue-Commit: 08a6ebe8f08c5c418558c6338b5c37693d94905d

# Outposts catalog responses diverge from the AWS Outposts catalog

> _Note: this issue was identified against the code base at commit `08a6ebe8f08c5c418558c6338b5c37693d94905d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCatalogItem

## Description
The emulator's AWS Outposts catalog (the hard-coded set of rack/server SKUs that GetCatalogItem and ListCatalogItems serve) does not match the catalog AWS serves, and the one SKU it does share is serialized with a different PowerKva value. This bundle contains 3 causes; all three must be closed.

Cause 1 of 3 - GetCatalogItem answers NotFoundException (404) for catalog SKUs AWS serves (fixture outposts-catalog-get-catalog-item, step task#5; same cause at task#6..task#12).
AWS: GetCatalogItem GET /catalog/item/{CatalogItemId} is modelled with output member CatalogItem and HTTP success code 200 (Smithy: GetCatalogItem http {method GET, uri /catalog/item/{CatalogItemId}, code 200}; input CatalogItemId -> SkuCode, @required, @httpLabel, @length 1..10, @pattern ^OR-[A-Z0-9]{7}$; errors AccessDeniedException 403, InternalServerException 500, NotFoundException 404, ValidationException 400). The AWS catalog is a fixed, account-independent SKU catalog, so every SKU AWS publishes resolves for every caller. The recording shows well-formed SKU ids that satisfy the @pattern (e.g. OR-P4PM9LO) answering 200 with a fully populated CatalogItem (ItemClass RACK, ItemStatus AVAILABLE, CurrentType AC, Dimensions OUTPOST_RACK, RackUnitHeight HEIGHT_42U, RackScalingType MULTI_RACK, EC2Capacities, SupportedStorage, SupportedUplinkGbps/SupportedUplinkGiB, PowerKva, WeightLbs).
Emulator: the same requests answer HTTP 404 with no CatalogItem member ($.CatalogItem missing), i.e. NotFoundException, for 8 distinct SKU ids that the AWS catalog contains, because the emulator's seeded catalog holds a different (smaller/other) SKU set keyed by different ids.
Why: a client that reads a SKU id out of the AWS catalog (or has one configured from a real order) cannot look it up at all - ordering flows that call GetCatalogItem to validate a SKU before CreateOrder abort on a NotFoundException that AWS would never raise, and the 404 is indistinguishable from a genuinely retired SKU.
Fix: the Outposts catalog seed/state (the catalog SKU table the service state is initialised with) must carry the AWS catalog's SKU ids, and GetCatalogItem's handler must resolve any of them; only an id absent from the AWS catalog may answer NotFoundException 404.
Traces: outposts-catalog-get-catalog-item#task#5 (plus task#6, task#7, task#8, task#9, task#10, task#11, task#12).

Cause 2 of 3 - ListCatalogItems returns a catalog whose items are not the AWS catalog's items (fixture outposts-catalog-list-catalog-items, step task#1).
AWS: ListCatalogItems GET /catalog/items returns CatalogItems (CatalogItemListDefinition) plus NextToken, paginated with inputToken/outputToken NextToken, items CatalogItems, pageSize MaxResults (Smithy: ListCatalogItems). The listing is the AWS catalog itself: each element is a CatalogItem whose CatalogItemId is an AWS-published SKU, and GetCatalogItem on any listed id must resolve (same catalog, two views).
Emulator: the response is 200 but the element set diverges at most positions - the recorded listing's items (e.g. OR-H2X6KJ3, OR-P4PM9LO) are absent and unrelated ids (e.g. OR-G4Q39QN, OR-HUZEI16) appear in their place, with mismatching EC2Capacities, PowerKva, WeightLbs and SupportedStorage. Replay reports $.CatalogItems[0] through $.CatalogItems[32] and [35], [36] all diverging.
Why: a client that enumerates the catalog to present or select hardware sees SKUs that do not exist in AWS and cannot find the ones that do; and because the listing disagrees with Cause 1, an id discovered via ListCatalogItems is not even usable against the emulator's own GetCatalogItem.
Fix: same component as Cause 1 - the catalog seed must be the AWS catalog (ids and each item's attributes), and the ListCatalogItems handler must project that same table, in AWS's order, rather than an independently generated set.
Traces: outposts-catalog-list-catalog-items#task#1.

Cause 3 of 3 - CatalogItem.PowerKva is serialized with a value that differs from AWS's in its last digit (fixture outposts-catalog-get-catalog-item, step task#2).
AWS: CatalogItem.PowerKva targets CatalogItemPowerKva, a Smithy `float` (32-bit) (Smithy: CatalogItem.PowerKva -> CatalogItemPowerKva, type float, "Information about the power draw of an item"). AWS emits the single-precision value as a JSON number that round-trips back to the same float; the recording shows e.g. 14.161999702453612 for a 14.162 kVA rack.
Emulator: the same item's PowerKva is emitted as 14.161999702453613 - one unit in the last place away from the recorded number - so the decimal text the emulator produces for a float32 catalog value is not the text AWS produces for it. Status is 200 and every other member matches; only this number's final digit differs. Hypothesis: the value is widened from f32 to f64 and then printed with a shortest-round-trip-for-f64 formatter, which is not how AWS renders a 32-bit float.
Why: a client that compares, hashes, or asserts on the serialized catalog response (golden-file tests, response digests, exact decimal comparison of advertised power draw) sees a value that never appears in AWS. The value is deterministic, not per-run, so it is a fixed wrong rendering rather than environmental noise.
Fix: the Outposts response serializer for float members - render CatalogItemPowerKva from the 32-bit value with float32 shortest-round-trip formatting rather than widening to double first.
Traces: outposts-catalog-get-catalog-item#task#2.

None of these are covered by the open Outposts issues: 20261206T063239Z-outposts-updatesite-answers-a-site-whose-tags-map.md (UpdateSite Tags), 20261028T213649Z-outposts-updateoutpost-validation.md (UpdateOutpost/capacity tasks), 20261029T191652Z-s3outposts-resourcenotfoundexception-... (s3outposts) and 20261109T133020Z-cloudformation-outposts-... (CloudFormation resource type) all concern other operations.

## Evidence
Cause 1 (GetCatalogItem, outposts-catalog-get-catalog-item#task#5, 8 steps clustered):
  expected: HTTP 200 with $.CatalogItem = {CatalogItemId: OR-P4PM9LO, CurrentType: AC, Dimensions: OUTPOST_RACK, EC2Capacities: [{Family: m7i, MaxSize: 48xlarge, Quantity: 3}, {Family: r7i, MaxSize: 48xlarge, Quantity: 4}], ItemClass: RACK, ItemStatus: AVAILABLE, PowerKva: 13.199999809265137, RackScalingType: MULTI_RACK, RackUnitHeight: HEIGHT_42U, SupportedStorage: [EBS], SupportedUplinkGbps: [10,40,100], SupportedUplinkGiB: [10,40,100], WeightLbs: 1430}
  actual:   HTTP 404, $.CatalogItem missing (NotFoundException)
  replay detail: "status: expected 200, got 404 / $.CatalogItem: missing"
  also affected: task#6, task#7, task#8, task#9, task#10, task#11, task#12

Cause 2 (ListCatalogItems, outposts-catalog-list-catalog-items#task#1):
  expected $.CatalogItems[1] = OR-H2X6KJ3 (EC2Capacities [{c7i, 48xlarge, 5}], PowerKva 14.161999702453612, WeightLbs 1527)
  actual   $.CatalogItems[1] = OR-G4Q39QN (EC2Capacities [{m7i,48xlarge,2},{r7i,48xlarge,5}], PowerKva 13.300000190734863, WeightLbs 1432)
  expected $.CatalogItems[4] = OR-P4PM9LO (PowerKva 13.199999809265137, WeightLbs 1430)
  actual   $.CatalogItems[4] = OR-HUZEI16 (EC2Capacities [{m5,24xlarge,8},{r5,24xlarge,4}], PowerKva 14.40999984741211, WeightLbs 1662, SupportedStorage [EBS,S3])
  diverging keys: $.CatalogItems[0]..[32] and [35], [36]; status 200 -> 200

Cause 3 (GetCatalogItem, outposts-catalog-get-catalog-item#task#2):
  replay detail: "$.CatalogItem.PowerKva: value_mismatch (expected 14.161999702453612, got 14.161999702453613)"
  status 200 -> 200; all other members match.

Summary line of the replay: trace_set_id simparity-wire-aws-v1, emulator_up true, steps_total 126, steps_passed 115, steps_mismatched 11, score_pct 91.3.

## Resolution

Cause 1 — FIXED for the configuration this report identifies. A `SkuCode` is a
PUBLISHED, account-independent identity of one hardware configuration, so the catalog
now publishes OR-P4PM9LO (RACK/AVAILABLE/AC/OUTPOST_RACK/HEIGHT_42U/MULTI_RACK, EBS,
uplinks [10,40,100], 13.2 kVA, 1430 lb, three whole m7i hosts beside four whole r7i
ones) and `GetCatalogItem` resolves it with no handler change — its 404 branch was
always correct, and the catalog table it reads is what did not publish the code. It
REPLACES the stand-in this service had chosen for the mixed
general-purpose/memory-optimized multi-rack configuration of that generation
(OR-M7K2QB9), because the size of the offer is published data too: the catalog still
publishes 37 configurations (`PUBLISHED_CONFIGURATIONS`). The replayed read of it
(task#5, this report's bound step) passes.

Cause 2 — FIXED to the same extent and from the same reference data: the newly
published code is served at the position its own code puts it in, and both reads
(`ListCatalogItems` and `GetCatalogItem`) project one catalog, so an id discovered
through the listing resolves through the single read.

Cause 3 — DECLINED, as in this report's two predecessors (20261217T175654Z,
20261221T084717Z). `CatalogItem$PowerKva` targets `CatalogItemPowerKva`, a `float`, so
what a read carries is a single-precision value. The two adjacent single-precision
values around that figure widen to 14.161998748779297 and 14.161999702453613, and the
decimal this report expects lies strictly between the second and the double below it:
no value a `float` can hold renders as it, and the number the emulator serves narrows
back to exactly the same `float` the recorded one does. The rendering itself is
faithful, which every other published figure in the same fixture shows — 13.2, 13.3,
13.16 and 14.378 kVA reach the wire as 13.199999809265137, 13.300000190734863,
13.159999847412109 and 14.378000259399414 — and `tests/all/published_power_draw.rs`
pins that rule over a table of published figures.

Causes 1 and 2 — residue, unresolvable rather than declined: the published `SkuCode` of
the catalog's remaining configurations is an opaque identity no rule produces and no
source in the checkout, the model or this report names. This report identifies ONE
further entry of the 37, which is published here; a figure guessed under a code AWS
publishes would be fabricated hardware, worse than no row at all. So a replay of
`ListCatalogItems` and of the seven remaining single reads still reports them as
divergent (ten diverged steps before this change, nine after).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Cause 1: GET /catalog/item/OR-P4PM9LO against the Outposts endpoint (fixture outposts-catalog-get-catalog-item, step task#5) - the emulator answers 404/NotFoundException where the recording has 200 with a full CatalogItem. Repeats for the SKUs exercised by task#6..task#12.
3. Cause 2: GET /catalog/items (fixture outposts-catalog-list-catalog-items, step task#1) and compare the CatalogItems array element-by-element against the recorded response - the ids and attributes differ at positions 0..32, 35, 36.
4. Cause 3: GET /catalog/item/<the 14.162 kVA rack SKU> (fixture outposts-catalog-get-catalog-item, step task#2) and read $.CatalogItem.PowerKva - the emulator emits 14.161999702453613 where AWS emits 14.161999702453612.
