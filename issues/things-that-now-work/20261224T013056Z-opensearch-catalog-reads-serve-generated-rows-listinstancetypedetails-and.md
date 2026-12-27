Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-describe-reserved-instance-offerings
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-describe-reserved-instance-offerings opensearch-catalog-list-instance-type-details
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 8c2ac4336f6c30f92ccd73d973c94ea347faecc7

# opensearch catalog reads serve generated rows: ListInstanceTypeDetails and DescribeReservedInstanceOfferings diverge from AWS's published catalogs

> _Note: this issue was identified against the code base at commit `8c2ac4336f6c30f92ccd73d973c94ea347faecc7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
The two catalog reads on the `opensearch` surface — DescribeReservedInstanceOfferings and ListInstanceTypeDetails — answer the modeled status (200) with a row set the emulator GENERATES rather than the catalog AWS publishes. Every row index of the page diverges: the entity at each position is a different instance type / a different offering, with different capability flags, role attribution, durations, payment options and prices. The two operations are bundled because they are the same fault in the same place: a generated catalog table standing in for AWS's published one. 5 causes.

Cause 1 of 5: DescribeReservedInstanceOfferings serves a generated offering catalog — different offerings, in a different order, with different instance types, durations, payment options and prices than AWS's published catalog.
  AWS: Smithy (com.amazonaws.opensearch#AmazonOpenSearchService): DescribeReservedInstanceOfferings GET /2021-01-01/opensearch/reservedInstanceOfferings, code 200, output member ReservedInstanceOfferings -> ReservedInstanceOfferingList of ReservedInstanceOffering{ReservedInstanceOfferingId (GUID, @length 36/36, @pattern ^\p{XDigit}{8}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{12}$), InstanceType (enum OpenSearchPartitionInstanceType), Duration (integer, seconds), FixedPrice (double), UsagePrice (double), CurrencyCode, PaymentOption (enum ReservedInstancePaymentOption), RecurringCharges (RecurringChargeList)}; paginated NextToken/MaxResults (@range max 100). The model fixes the row SHAPE only; the catalog CONTENTS are recorded behavior only — AWS serves a FIXED published offering catalog: a stable set of offering ids, each bound to one instance type, term (Duration 31536000 = 1yr or 94608000 = 3yr) and payment option, with the pricing that payment option implies (ALL_UPFRONT: FixedPrice > 0 and UsagePrice 0 with a 0.0 Hourly recurring charge; NO_UPFRONT: FixedPrice 0 with the whole rate as an Hourly recurring charge; PARTIAL_UPFRONT: both a FixedPrice and an Hourly recurring charge). The same catalog comes back on every call, in the same order. These offering ids are catalog identity, not per-run values: a client is expected to read an id here and pass it back as PurchaseReservedInstanceOffering's ReservedInstanceOfferingId.
  Emulator: it answers 200 with an offering list whose every index holds a different offering from the recorded one — a different id, a different instance type, often a different term and a different payment option. Where AWS's row [0] is a 3-year ALL_UPFRONT offering on a current-generation type with a non-zero FixedPrice and no hourly charge, the emulator serves a NO_UPFRONT offering on an OpenSearch-optimized type with FixedPrice 0 and the whole rate as an hourly charge; where AWS's row [1] is a 3-year NO_UPFRONT offering, the emulator serves a 1-year ALL_UPFRONT one; where AWS's row [2] is a 1-year PARTIAL_UPFRONT offering, the emulator serves a 1-year NO_UPFRONT one. The divergence covers the entire page: the cluster key flags well over a thousand $.ReservedInstanceOfferings[*] indices, from [0] out past [1475].
  Why: a client that enumerates the offerings to price a reservation reads terms, payment options and prices for offerings that do not exist, and the offering id it then hands to PurchaseReservedInstanceOffering is not an id the published catalog contains. A cost/sizing tool driven off this list computes a reservation plan that the service will not sell.
  Fix: the reserved-instance offering catalog data behind the DescribeReservedInstanceOfferings handler (the published offering table: its ids, instance types, terms, payment options and the price fields each payment option implies), not the response serializer.
  Traces: opensearch-catalog-describe-reserved-instance-offerings#task#1.

Cause 2 of 5: ListInstanceTypeDetails lists a different instance type at every position of the page, with different capability flags and node-role attribution.
  AWS: Smithy: ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, code 200, output member InstanceTypeDetails -> InstanceTypeDetailsList of InstanceTypeDetails{InstanceType (enum OpenSearchPartitionInstanceType), EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole (InstanceRoleList — 'Whether the instance acts as a data node, a dedicated master node, or an UltraWarm node'), AvailabilityZones}; paginated NextToken/MaxResults (@range max 100), optional DomainName/InstanceType/RetrieveAZs query filters. The model fixes the row SHAPE only; the catalog CONTENTS are recorded behavior only — for a given EngineVersion AWS returns a fixed set of '<family>.<size>.search' types in a fixed order, each row carrying the capability flags and the InstanceRole list that that type actually supports (e.g. ['data'], ['data','master'], ['data','master','coordinator']).
  Emulator: at the same list positions it serves entirely different instance types, substituting older and OpenSearch-optimized families for the current-generation types AWS publishes, and mis-attributing node roles and UltraWarm support. Where AWS's row [1] is a current-generation compute type with InstanceRole ['data','master','coordinator'] the emulator serves a previous-generation memory type; where AWS's row [5] is a small compute type the emulator serves a previous-generation one with only ['data','master']; where AWS's row [9] is a large compute type with ['data','master'] the emulator serves a different family altogether. 63 row indices of the page (from [1] out to [9]/[87]) are flagged in the cluster key, and the same divergence repeats across all five paging/filter variants in the cluster (task#1 through task#5).
  Why: a client that enumerates the supported instance types for an engine version — to validate a sizing choice or populate a chooser — offers types the service does not support for that version, omits the ones it does, and mis-reports which node roles a type can fill and whether UltraWarm/fine-grained access control is available on it. A CreateDomain or UpdateDomainConfig built from that list is then refused by the service.
  Fix: the instance-type catalog data behind the ListInstanceTypeDetails handler (the per-engine-version table, its capability flags and its role attribution), not the response serializer.
  Traces: opensearch-catalog-list-instance-type-details#task#1 (cluster also covers task#2, task#3, task#4, task#5).

Cause 3 of 5: the same catalog divergence on the single-row/filtered read, so the fault is in the table and not in one paging path.
  AWS: same operation and the same recorded catalog for the requested engine version, filtered or paged as the request asks.
  Emulator: again generated rows — the recorded row at [1] comes back as a previous-generation memory type, [5] and [6] as previous-generation types with narrower InstanceRole lists, [9] as a different family. 58 row indices are flagged.
  Why: as cause 2, on the read a client makes when it filters the catalog rather than paging it.
  Fix: the same per-engine-version instance-type table behind ListInstanceTypeDetails.
  Traces: opensearch-catalog-list-instance-type-details#task#6.

Cause 4 of 5: the same catalog divergence on the reads taken for an engine version whose rows carry AdvancedSecurityEnabled false, so the substitution is independent of the capability profile.
  AWS: same operation; for this engine version AWS's recorded rows carry AdvancedSecurityEnabled false and the same fixed type set/order.
  Emulator: the capability flag matches but the instance type at each index does not — the recorded types at [1], [5], [6] and [9] all come back as different families/sizes. 54 row indices are flagged, and the divergence repeats across all six steps of the cluster (task#7 through task#12).
  Why: as cause 2.
  Fix: the same per-engine-version instance-type table behind ListInstanceTypeDetails.
  Traces: opensearch-catalog-list-instance-type-details#task#7 (cluster also covers task#8, task#9, task#10, task#11, task#12).

Cause 5 of 5: the same catalog divergence on the remaining catalog reads of the fixture.
  AWS: same operation and the same recorded fixed type set/order for the requested engine version.
  Emulator: the same substitutions at the same indices ([1], [5], [6], [9] and onwards); 55 row indices are flagged across the cluster's three steps (task#13 through task#15).
  Why: as cause 2.
  Fix: the same per-engine-version instance-type table behind ListInstanceTypeDetails.
  Traces: opensearch-catalog-list-instance-type-details#task#13 (cluster also covers task#14, task#15).

The instance type names, offering ids, prices and role lists quoted above are the recording's values; the requirement is each catalog's MEMBERSHIP, per-row attributes, internal pricing consistency and ORDER, not any one literal.

Related open issues that do NOT cover these clusters (none of the five carries an `owned_by` entry or a `stub_path` in the replay report): 20261221T153553Z-es-instance-type-catalog-rows-and-the-instancetype.md (the same instance-type catalog fault reported on the `es` service token and its `es-engine-version-and-instance-catalog` fixture steps — it does not carry these `opensearch` fixture steps and says nothing about the reserved-instance offering catalog), 20261220T042237Z-opensearch-package-catalog-diverges-from-aws-describepackages-and.md (the package catalog, a different table), 20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md (the or1/om2/or2/oi2 families being offered on every release — a narrower claim about which families appear, not the row-by-row membership/order/attribute divergence reported here) and 20261222T092527Z-opensearch-engine-version-catalog-omits-opensearch-3-9.md (the engine-version catalog).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200; 811 steps, 685 passed, 126 mismatched, 0 blocked, 0 errored, score 84.5%). All five clusters below report verdict `mismatch` with expected status 200 and actual status 200 — the divergence is entirely in the response body — and none carries a `stub_path` or an `owned_by` entry.

1. opensearch-catalog-describe-reserved-instance-offerings#task#1 — DescribeReservedInstanceOfferings, 200 -> 200, affected_count 1. Cluster key `service=opensearch|DescribeReservedInstanceOfferings|status=200->200` flagging $.ReservedInstanceOfferings[0] and over a thousand further indices out past [1475]. detail: '$.ReservedInstanceOfferings[0]: missing (expected {CurrencyCode USD, Duration 94608000, FixedPrice 3602.673, InstanceType c7i.xlarge.search, PaymentOption ALL_UPFRONT, RecurringCharges [{0.0, Hourly}], ReservedInstanceOfferingId 00787c52-292d-465f-81d8-beb2fca1e90b, UsagePrice 0.0}, got {ReservedInstanceOfferingId 0002502b-2194-514b-8318-652bc23750c4, InstanceType oi2.16xlarge.search, Duration 94608000, FixedPrice 0.0, UsagePrice 2.6624, CurrencyCode USD, PaymentOption NO_UPFRONT, RecurringCharges [{2.6624, Hourly}]})'; '[1]: expected {Duration 94608000, FixedPrice 0.0, InstanceType or1.12xlarge.search, PaymentOption NO_UPFRONT, RecurringCharges [{2.61, Hourly}], offeringId 007bf4aa-20f7-464d-90f4-dfb0d63174a6}, got {offeringId 000bb2ab-68a0-5cf1-ad21-4e2cc886dc32, InstanceType m4.4xlarge.search, Duration 31536000, FixedPrice 7241.67, PaymentOption ALL_UPFRONT}'; '[2]: expected {Duration 31536000, FixedPrice 18367.6615, InstanceType r8g.16xlarge.search, PaymentOption PARTIAL_UPFRONT, RecurringCharges [{2.097, Hourly}], offeringId 00c80957-10b9-4501-a42a-168630244ee2}, got {offeringId 001efaa3-b20a-5003-924c-42f428ad243f, InstanceType oi2.large.search, FixedPrice 0.0, UsagePrice 0.1248, PaymentOption NO_UPFRONT}'.

2. opensearch-catalog-list-instance-type-details#task#1 — ListInstanceTypeDetails, 200 -> 200, affected_count 5 (task#1, task#2, task#3, task#4, task#5). Cluster key `service=opensearch|ListInstanceTypeDetails|status=200->200` flagging 63 $.InstanceTypeDetails[*] indices ([1], [2], [5], [6], [8], [9], [11], [13]..[87]). detail: '$.InstanceTypeDetails[1]: missing (expected InstanceType m7i.2xlarge.search, InstanceRole [data,master,coordinator], WarmEnabled true, got InstanceType r5.24xlarge.search)'; '[5]: expected c5.large.search InstanceRole [data,master,coordinator], got i2.2xlarge.search InstanceRole [data,master]'; '[6]: expected r7i.12xlarge.search InstanceRole [data,master,coordinator], got r4.large.search InstanceRole [data,master]'; '[9]: expected c7i.16xlarge.search InstanceRole [data,master], got c5.4xlarge.search'.

3. opensearch-catalog-list-instance-type-details#task#6 — ListInstanceTypeDetails, 200 -> 200, affected_count 1. Same cluster key, 58 flagged indices ([1], [5], [6], [7], [8], [9], [10], [12]..[85]). detail: '[1]: expected m7i.2xlarge.search, got r5.24xlarge.search'; '[5]: expected c5.large.search [data,master,coordinator], got r4.large.search [data,master]'; '[6]: expected r7i.12xlarge.search, got r5.12xlarge.search'; '[9]: expected c7i.16xlarge.search [data,master], got c4.xlarge.search'.

4. opensearch-catalog-list-instance-type-details#task#7 — ListInstanceTypeDetails, 200 -> 200, affected_count 6 (task#7..task#12). Same cluster key, 54 flagged indices ([1], [5], [6], [7], [8], [9], [12]..[89]); these rows carry AdvancedSecurityEnabled false on both sides. detail: '[1]: expected m7i.2xlarge.search, got r5.24xlarge.search'; '[5]: expected c5.large.search [data,master,coordinator], got r4.large.search [data,master]'; '[6]: expected r7i.12xlarge.search, got r5.12xlarge.search'; '[9]: expected c7i.16xlarge.search [data,master], got c4.xlarge.search'.

5. opensearch-catalog-list-instance-type-details#task#13 — ListInstanceTypeDetails, 200 -> 200, affected_count 3 (task#13, task#14, task#15). Same cluster key, 55 flagged indices ([1], [5], [6], [7], [8], [9], [11]..[87]). detail: identical substitutions at [1], [5], [6] and [9].

(The replay report truncates each cluster's `detail`, so only the first flagged rows are reproduced here; diff the full page against the recorded response when confirming the fix. The literal type names, offering ids and prices are the recording's values — the requirement is the catalog membership, per-row attributes and order.)

## Steps to Reproduce
1. Boot the emulator built from this checkout (the data listener accepts and /__admin/health returns 200).
2. Replay fixture `opensearch-catalog-describe-reserved-instance-offerings`, step `task#1`: GET /2021-01-01/opensearch/reservedInstanceOfferings on the `opensearch` endpoint. The status is 200 as recorded; diff ReservedInstanceOfferings row-by-row against the recorded page — from index [0] onwards the ReservedInstanceOfferingId, InstanceType, Duration, PaymentOption, FixedPrice/UsagePrice and RecurringCharges of every row differ from the published catalog.
3. Replay fixture `opensearch-catalog-list-instance-type-details`, step `task#1` (and task#2..task#5, which replay the same cluster): GET /2021-01-01/opensearch/instanceTypeDetails/<EngineVersion>. Diff InstanceTypeDetails row-by-row: the InstanceType at index [1], [5], [6], [9] and onwards, and those rows' InstanceRole lists and WarmEnabled/AdvancedSecurityEnabled flags, diverge from the recorded page.
4. Replay step `task#6` of the same fixture (the filtered/single-page read) and diff the same way — the same substitutions appear, so the divergence is in the catalog table, not in one paging path.
5. Replay steps `task#7` (cluster task#7..task#12) and `task#13` (cluster task#13..task#15) of the same fixture and diff InstanceTypeDetails the same way — the same substitutions appear on the engine version whose rows carry AdvancedSecurityEnabled false.
6. Confirm the fix by re-replaying all five bindings: opensearch-catalog-describe-reserved-instance-offerings#task#1, opensearch-catalog-list-instance-type-details#task#1, #task#6, #task#7 and #task#13.

## Resolution (partial: causes 2-5 fixed as far as the rule goes, cause 1 declined)

Causes 2-5 (ListInstanceTypeDetails) — two defects of the per-engine-version table were
derivable and are fixed:

* a hardware family's engine-release prerequisite is the one its PROCESSOR needs. The
  catalog gated the whole current fleet on the release the Graviton line begins at, so no
  release older than that line published the current x86 generations the recorded page of
  such a release carries; those families now carry their own fleet's prerequisite instead,
  and the Graviton families keep theirs;
* the dedicated-coordinator role is published per family, so the fifth generation of the
  compute-optimized line carries it (the recorded entry of that family does) while the
  previous generation does not; it is no longer withheld from a whole instance class.

The recorded page matches rows it did not match before. What remains open is which of the
service's published instance types each release offers, row for row: the model fixes the row
shape only and no published source states that per-release set, so the recording is its only
statement of it.

Cause 1 (DescribeReservedInstanceOfferings) — DECLINED. Each row is identified, and the
whole catalog ordered, by `ReservedInstanceOfferingId`, a GUID the service mints per
published offering; no rule produces those values, so matching the recorded page would mean
transcribing them. Everything the model and the documented pricing semantics fix is already
served: one offering per published instance type for each term and payment option, ids of the
modelled GUID shape that are stable across calls and accepted by
`PurchaseReservedInstanceOffering`, the catalog in ascending id order, and the price members
each payment option implies.
