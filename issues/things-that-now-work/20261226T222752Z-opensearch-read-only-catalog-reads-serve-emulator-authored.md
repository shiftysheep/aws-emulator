Issue-Source: trace-sweep-divergence
Issue-Trace: opensearch-catalog-list-instance-type-details
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearch-catalog-list-instance-type-details opensearch-catalog-get-compatible-versions opensearch-catalog-list-versions opensearch-catalog-describe-reserved-instance-offerings
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: opensearch|ListInstanceTypeDetails|2xx->2xx|$.InstanceTypeDetails[*]
Issue-Key: opensearch|GetCompatibleVersions|2xx->2xx|$.CompatibleVersions[*]
Issue-Key: opensearch|ListVersions|2xx->2xx|$.Versions[*]
Issue-Key: opensearch|DescribeReservedInstanceOfferings|2xx->2xx|$.ReservedInstanceOfferings[*]
Issue-Finder-Service: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Trace-Services: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 2573300e69955f021092ba09e463a540a7b8fb93

# opensearch read-only catalog reads serve emulator-authored data that diverges from the AWS catalogs (7 net-new causes)

> _Note: this issue was identified against the code base at commit `2573300e69955f021092ba09e463a540a7b8fb93`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInstanceTypeDetails

## Description
Every read-only catalog operation of the `opensearch` service answers 200 with a catalog the emulator authored itself instead of the catalog AWS publishes. The status line and the response shape are right; the MEMBERSHIP, ORDER and per-entry attributes of the lists are wrong, and they are wrong in the same way across four operations, which is why these are bundled as one root cause family: one shared static catalog source feeding ListInstanceTypeDetails, ListVersions, GetCompatibleVersions and DescribeReservedInstanceOfferings. 7 net-new causes follow; all are mismatch clusters on 200 -> 200, so none is masked by an error path.

Related but NOT covering issues (named for the fixer, not duplicates): `20261226T115124Z-es-listinstancetypedetails-catalog-membership-still-diverges-from-aws.md` owns the SAME defect on the legacy `es` service only (the replay marks the es clusters owned and the opensearch clusters unowned); `20261220T010351Z-cloudformation-opensearch-sns-opensearch-instance-type-catalog-offers-the-opensearch-optimized.md` covers only the or1/om2/or2/oi2 families being offered on every release; `20261225T004601Z-opensearch-package-catalog-is-emulator-authored-and-incomplete.md` covers the PACKAGE catalog, a different list. None of them carries the replay keys below.

Cause 1 of 7 - ListInstanceTypeDetails membership and per-entry flags (fixture `opensearch-catalog-list-instance-type-details`, step `task#1`; cluster also covers task#2..task#5).
AWS: Smithy: ListInstanceTypeDetails GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion}, EngineVersion @required with pattern ^Elasticsearch_[0-9]{1}\.[0-9]{1,2}$|^OpenSearch_[0-9]{1,2}\.[0-9]{1,2}$, output InstanceTypeDetails: InstanceTypeDetailsList. AWS returns, for the requested EngineVersion, exactly the instance types that release supports, each with the capability flags that type really has (InstanceType, EncryptionEnabled, CognitoEnabled, AppLogsEnabled, AdvancedSecurityEnabled, WarmEnabled, InstanceRole, AvailabilityZones). The recorded response for this step contains entries such as r3.8xlarge.search, r3.xlarge.search, r3.2xlarge.search, i4i.32xlarge.search and ultrawarm1.large.search (InstanceRole ['ultra_warm'], WarmEnabled false), and the older r3 family is reported with EncryptionEnabled false.
Emulator: at the same list positions it returns different instance types entirely (i4i.24xlarge.search, i4i.xlarge.search, c5.9xlarge.search, m5.2xlarge.search ...), omits the r3 and ultrawarm1 entries the recording asserts, and reports EncryptionEnabled true for every entry including the older families, plus InstanceRole values that differ for the same type (e.g. ['data','master','coordinator'] where the recording has ['data','master']). 36 list positions diverge in this cluster alone.
Why: a client enumerating the supported types for a release to size a domain is offered types that release does not support and is not offered the ones it does; a client gating on EncryptionEnabled/WarmEnabled per type concludes encryption-at-rest or UltraWarm is available on types where AWS says it is not, and its subsequent CreateDomain fails or silently differs.
Fix: the opensearch instance-type catalog data table and the per-EngineVersion filter that ListInstanceTypeDetails' handler reads from it (the catalog's membership and the per-entry capability flags, not the serializer - the wire shape is already correct).
Traces: opensearch-catalog-list-instance-type-details#task#1 (also task#2, task#3, task#4, task#5).

Cause 2 of 7 - ListInstanceTypeDetails for a second EngineVersion/filter combination (fixture `opensearch-catalog-list-instance-type-details`, step `task#6`).
AWS: as cause 1. The recorded response again carries r3.8xlarge.search, i4i.32xlarge.search, r3.xlarge.search and r3.2xlarge.search at the asserted positions.
Emulator: returns c7i.2xlarge.search, r3.8xlarge.search, t3.medium.search, d2.2xlarge.search ... at those positions - a different membership and a different order - across 31 diverging positions.
Why: same as cause 1; the divergence is not confined to one release, so a client cannot trust the catalog for any release.
Fix: same component as cause 1.
Traces: opensearch-catalog-list-instance-type-details#task#6.

Cause 3 of 7 - ListInstanceTypeDetails when AdvancedSecurityEnabled is false in the recorded catalog (fixture `opensearch-catalog-list-instance-type-details`, step `task#7`; cluster also covers task#8..task#12).
AWS: as cause 1; this slice of the recording asserts entries with AdvancedSecurityEnabled false and, again, r3.8xlarge.search / i4i.32xlarge.search / r3.xlarge.search / r3.2xlarge.search.
Emulator: substitutes i4i.16xlarge.search, i3.16xlarge.search, d2.4xlarge.search, m4.xlarge.search ... over 25 diverging positions.
Why: same as cause 1.
Fix: same component as cause 1.
Traces: opensearch-catalog-list-instance-type-details#task#7 (also task#8..task#12).

Cause 4 of 7 - ListInstanceTypeDetails, remaining filter combination (fixture `opensearch-catalog-list-instance-type-details`, step `task#13`; cluster also covers task#14, task#15).
AWS: as cause 1.
Emulator: 25 further diverging positions with the same substitution pattern (i4i.16xlarge.search / r3.8xlarge.search / t3.medium.search / d2.2xlarge.search for the asserted r3 and i4i.32xlarge entries), and WarmEnabled flipped on t3.medium.search.
Why: same as cause 1.
Fix: same component as cause 1.
Traces: opensearch-catalog-list-instance-type-details#task#13 (also task#14, task#15).

Cause 5 of 7 - GetCompatibleVersions returns a stale upgrade graph (fixture `opensearch-catalog-get-compatible-versions`, step `task#1`).
AWS: Smithy: GetCompatibleVersions GET /2021-01-01/opensearch/compatibleVersions, output CompatibleVersions: CompatibleVersionsList of {SourceVersion, TargetVersions}. AWS returns one entry per upgradable source release with every release it can be upgraded to. The recording asserts entries for the current OpenSearch majors - SourceVersion OpenSearch_3.1 -> [3.3, 3.5, 3.7, 3.9], OpenSearch_3.3 -> [3.5, 3.7, 3.9], OpenSearch_3.5 -> [3.7, 3.9], OpenSearch_3.7 -> [3.9], and OpenSearch_2.19 -> [3.1, 3.3, 3.5, 3.7, 3.9].
Emulator: at those positions it serves legacy Elasticsearch rows instead (Elasticsearch_6.2 -> [6.3, 6.4, 6.5, 6.7, 6.8], Elasticsearch_6.4, Elasticsearch_7.1, OpenSearch_1.0 -> [1.1, 1.2, 1.3], OpenSearch_1.2 -> [1.3]) and carries extra rows the recording does not have (Elasticsearch_5.5, Elasticsearch_7.4) while truncating OpenSearch_2.19's TargetVersions to [3.1, 3.3, 3.5, 3.7] - the newest target is absent. 9 list positions diverge.
Why: a client that calls GetCompatibleVersions to pick an upgrade target for a domain is told the newest release is not a legal target, so a correct UpgradeDomain is never attempted; conversely it is offered Elasticsearch upgrade paths that do not apply to its domain.
Fix: the compatible-version graph the GetCompatibleVersions handler reads (the catalog data, which is pinned to an older release set and still enumerates Elasticsearch sources ahead of the OpenSearch 3.x sources).
Traces: opensearch-catalog-get-compatible-versions#task#1.

Cause 6 of 7 - ListVersions omits the newest engine release (fixture `opensearch-catalog-list-versions`, step `task#1`).
AWS: Smithy: ListVersions GET /2021-01-01/opensearch/versions, output Versions: VersionList, paginated. AWS lists the supported engine versions newest first, so Versions[0] is the newest OpenSearch release - OpenSearch_3.9 in the recording.
Emulator: Versions[0] is OpenSearch_3.7; the newest release is missing from the list entirely ($.Versions[0]: missing, expected 'OpenSearch_3.9', got 'OpenSearch_3.7').
Why: a client that reads the head of ListVersions to create a domain on the current release creates it on the previous one, and a client validating a user-supplied EngineVersion against this list rejects a version AWS accepts.
Fix: the engine-version catalog the ListVersions handler reads - it needs the newest release added and the newest-first order preserved. The same table backs cause 5's source/target sets, which is why both lag by one release.
Traces: opensearch-catalog-list-versions#task#1.

Cause 7 of 7 - DescribeReservedInstanceOfferings serves a generated offering catalog (fixture `opensearch-catalog-describe-reserved-instance-offerings`, step `task#1`).
AWS: Smithy: DescribeReservedInstanceOfferings GET /2021-01-01/opensearch/reservedInstanceOfferings, ReservedInstanceOfferingId @pattern ^\p{XDigit}{8}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{12}$, output ReservedInstanceOfferings: ReservedInstanceOfferingList of {ReservedInstanceOfferingId, InstanceType, Duration, FixedPrice, UsagePrice, CurrencyCode, PaymentOption, RecurringCharges}. AWS returns the published RI offerings: each offering's id, instance type, duration (1yr/3yr), payment option and prices are fixed catalog facts, and the pricing is internally consistent with the payment option (ALL_UPFRONT -> non-zero FixedPrice and zero UsagePrice with a zero RecurringChargeAmount; NO_UPFRONT -> zero FixedPrice with a non-zero hourly RecurringChargeAmount; PARTIAL_UPFRONT -> both non-zero).
Emulator: it returns a wholly different, self-generated catalog - at every asserted position the offering id, InstanceType, Duration, PaymentOption and prices differ from the recording (e.g. position 0 recorded as c7i.xlarge.search / 94608000 / ALL_UPFRONT / FixedPrice 3602.673, served as oi2.16xlarge.search / 94608000 / NO_UPFRONT / UsagePrice 2.6624). Over 1500 list positions diverge; the ids are deterministic derivations rather than the published offering ids, so no recorded ReservedInstanceOfferingId can be looked up through the offeringId query parameter either.
Why: a client that lists offerings and then purchases one by ReservedInstanceOfferingId cannot find the offering it was shown in AWS, and any cost estimate it computes from FixedPrice/UsagePrice/RecurringCharges is for an offering that does not exist.
Fix: the reserved-instance offering catalog backing the DescribeReservedInstanceOfferings handler - it must serve the published offering set (ids, instance types, durations, payment options and the prices consistent with each payment option) instead of generating one, and resolve a known offeringId filter against it.
Traces: opensearch-catalog-describe-reserved-instance-offerings#task#1.

## Evidence
All seven clusters are verdict=mismatch with expected_status 200 and actual_status 200 - the divergence is response CONTENT only.

Cause 1 - service=opensearch|ListInstanceTypeDetails|status=200->200, 36 diverging keys. e.g. $.InstanceTypeDetails[21]: missing (expected {'InstanceType': 'r3.8xlarge.search', 'EncryptionEnabled': False, 'InstanceRole': ['data','master'], 'WarmEnabled': True, ...}, got {'InstanceType': 'i4i.24xlarge.search', 'EncryptionEnabled': True, 'InstanceRole': ['data','master'], ...}); $.InstanceTypeDetails[45]: missing (expected {'InstanceType': 'ultrawarm1.large.search', 'InstanceRole': ['ultra_warm'], 'WarmEnabled': False, ...}, got {'InstanceType': 'm5.2xlarge.search', ...}).
Cause 2 - same divergence_key family, 31 diverging keys, step task#6: $.InstanceTypeDetails[21] expected r3.8xlarge.search, got c7i.2xlarge.search; [41] expected r3.xlarge.search, got t3.medium.search (WarmEnabled False).
Cause 3 - 25 diverging keys, step task#7: $.InstanceTypeDetails[22] expected r3.8xlarge.search, got i4i.16xlarge.search; [39] expected i4i.32xlarge.search, got i3.16xlarge.search.
Cause 4 - 25 diverging keys, step task#13: $.InstanceTypeDetails[22] expected r3.8xlarge.search, got i4i.16xlarge.search; [46] expected r3.2xlarge.search, got d2.2xlarge.search.
Cause 5 - service=opensearch|GetCompatibleVersions|status=200->200, 9 diverging keys: $.CompatibleVersions[5]: missing (expected {'SourceVersion': 'OpenSearch_3.3', 'TargetVersions': ['OpenSearch_3.5','OpenSearch_3.7','OpenSearch_3.9']}, got {'SourceVersion': 'Elasticsearch_6.2', 'TargetVersions': ['Elasticsearch_6.3','Elasticsearch_6.4','Elasticsearch_6.5','Elasticsearch_6.7','Elasticsearch_6.8']}); $.CompatibleVersions[29]: extra (got {'SourceVersion': 'OpenSearch_2.19', 'TargetVersions': ['OpenSearch_3.1','OpenSearch_3.3','OpenSearch_3.5','OpenSearch_3.7']} - OpenSearch_3.9 absent).
Cause 6 - service=opensearch|ListVersions|status=200->200: $.Versions[0]: missing (expected 'OpenSearch_3.9', got 'OpenSearch_3.7').
Cause 7 - service=opensearch|DescribeReservedInstanceOfferings|status=200->200, >1500 diverging keys: $.ReservedInstanceOfferings[0]: missing (expected {'InstanceType': 'c7i.xlarge.search', 'Duration': 94608000, 'FixedPrice': 3602.673, 'UsagePrice': 0.0, 'PaymentOption': 'ALL_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 0.0, 'RecurringChargeFrequency': 'Hourly'}]}, got {'InstanceType': 'oi2.16xlarge.search', 'Duration': 94608000, 'FixedPrice': 0.0, 'UsagePrice': 2.6624, 'PaymentOption': 'NO_UPFRONT', 'RecurringCharges': [{'RecurringChargeAmount': 2.6624, 'RecurringChargeFrequency': 'Hourly'}]}); $.ReservedInstanceOfferings[2]: missing (expected r8g.16xlarge.search / 31536000 / PARTIAL_UPFRONT / FixedPrice 18367.6615, got oi2.large.search / 31536000 / NO_UPFRONT / UsagePrice 0.1248).

Note on values: the concrete instance types, offering ids, prices and version strings above are the recorded corpus' values and are quoted only to show WHICH entries diverge. The requirement is that each catalog's membership, ordering and per-entry attributes match the AWS catalog for the requested EngineVersion/filter, not that these literal rows are hard-coded.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: replay fixture `opensearch-catalog-list-instance-type-details` step `task#1` - GET /2021-01-01/opensearch/instanceTypeDetails/{EngineVersion} returns 200 with a different InstanceTypeDetails membership and different per-entry EncryptionEnabled/WarmEnabled/InstanceRole than recorded (36 keys). Same fixture steps `task#6`, `task#7`, `task#13` reproduce causes 2, 3 and 4 for the other EngineVersion/filter combinations.
4. Cause 5: replay fixture `opensearch-catalog-get-compatible-versions` step `task#1` - GET /2021-01-01/opensearch/compatibleVersions returns 200 with Elasticsearch-era rows at the positions where the recording has the OpenSearch 3.x source versions, and OpenSearch_2.19's TargetVersions omits the newest release.
5. Cause 6: replay fixture `opensearch-catalog-list-versions` step `task#1` - GET /2021-01-01/opensearch/versions returns 200 with Versions[0] one release behind the recorded newest release.
6. Cause 7: replay fixture `opensearch-catalog-describe-reserved-instance-offerings` step `task#1` - GET /2021-01-01/opensearch/reservedInstanceOfferings returns 200 with a generated offering catalog; every asserted offering id, instance type, payment option and price differs from the recording.
7. All seven re-replay green only when each catalog's membership, ordering and per-entry attributes match the recorded AWS catalogs.

## Resolution

Causes 5 and 6 (the engine-version catalog) are FIXED: the catalog stopped one release
short of the newest release the service offers, so the flat listing was headed by the
previous one and no upgrade row named the newest release as a target. The catalog now
carries it, with the build row that goes with every published release, and the two
clusters replay green.

Causes 1-4 (the instance-type catalog) are fixed as far as a RULE reaches. Four
per-entry defects of the table were derivable and are closed:

* the two encryption features are unavailable on the generation that predates them, which
  is four families and not the two the table named (the recorded entry of the
  memory-optimized family of that generation reports the pair unsupported);
* fine-grained access control is the ENGINE's capability, reported off the release that
  introduced it for every type that release offers — the table withheld it from a type
  whose family offers no encryption, while the recorded entry of such a type reports it;
* the warm tier's node role carries ONE name, the `ultra_warm` of `LimitsByRole`'s own
  documentation, in the listing as in the limit catalog;
* `WarmEnabled` reports whether UltraWarm can be ATTACHED to a cluster running on the
  type, so it is off for the warm tier's own hardware;

and the Intel storage-optimized generation's largest published size was added.

What remains open for those four clusters is the one thing no rule reaches: which of the
service's published instance SIZES each release offers, row for row. The model fixes the
row shape only, no published source states that per-release set, and the recording is its
only statement of it — so it is left rather than transcribed.

Cause 7 (DescribeReservedInstanceOfferings) — DECLINED, as the same cause was in
`20261224T013056Z-opensearch-catalog-reads-serve-generated-rows-listinstancetypedetails-and.md`.
Each row is identified by `ReservedInstanceOfferingId`, a GUID the service mints per
published offering, and priced from AWS's published price list; no rule produces either,
so matching the recorded page would mean transcribing it. Everything the model and the
documented pricing semantics DO fix is already served: one offering per published instance
type for each term and payment option, ids of the modelled GUID shape that are stable
across calls, resolvable through the `offeringId` filter and accepted by
`PurchaseReservedInstanceOffering`, and the price members each payment option implies.
