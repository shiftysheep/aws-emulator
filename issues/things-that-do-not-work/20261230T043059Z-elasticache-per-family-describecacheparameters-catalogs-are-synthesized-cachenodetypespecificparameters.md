Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-cache-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-cache-parameters
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 39f33d547d8639a0a352d8b9b48acf5e135bbc51

# ElastiCache per-family DescribeCacheParameters catalogs are synthesized: CacheNodeTypeSpecificParameters absent and members diverge

> _Note: this issue was identified against the code base at commit `39f33d547d8639a0a352d8b9b48acf5e135bbc51`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
THIS BUNDLE CARRIES 10 CAUSES (Cause 1 of 10 ... Cause 10 of 10); every one must be closed before submitting. All ten are the same defect seen on a different cache parameter group family: DescribeCacheParameters answers 200 but serves a GENERATED parameter catalog instead of the family's published one — the whole CacheNodeTypeSpecificParameters list is absent, and whole Parameters members (ParameterName/ParameterValue/Description/DataType/AllowedValues/IsModifiable) differ from the first divergent index to the end of the list.

Shared AWS grounding, cited once for all ten causes: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — DescribeCacheParameters(CacheParameterGroupName required, Source, MaxRecords, Marker) -> CacheParameterGroupDetails { Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList }; modelled errors CacheParameterGroupNotFoundFault (awsQueryError CacheParameterGroupNotFound, 404), InvalidParameterCombinationException (InvalidParameterCombination, 400), InvalidParameterValueException (InvalidParameterValue, 400). Smithy: Parameter { ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ChangeType }; CacheNodeTypeSpecificParameter { ParameterName, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, CacheNodeTypeSpecificValues: list of { CacheNodeType, Value }, ChangeType } — documented as "A parameter that has a different value for each cache node type it is applied to". WHICH parameters a family exposes, their order, their Description/DataType/AllowedValues text, and which of them are node-type-specific (maxmemory-class parameters, whose per-node-type Value is published per cache node type) is recorded behavior only; the requirement is that a read of a default parameter group returns the family's complete published parameter set — both lists, complete and in the published order — and that it is stable across reads. Recorded status is 200 with no error for every cause below. The per-node-type numbers quoted in each cause identify the parameter; the requirement is the family's real catalog, not one recording's literal numbers.

Shared Emulator behavior: status 200, but CacheNodeTypeSpecificParameters is reported `missing` at every index the recording carries (the emulator serves none at all), and a contiguous run of Parameters members is reported divergent on whole-member fields, meaning a different parameter occupies each of those indexes.

Shared Why: a client that reads a family's catalog to render a parameter editor, to resolve a parameter by name or index, or to validate a ModifyCacheParameterGroup / ResetCacheParameterGroup value against that parameter's AllowedValues gets a different parameter than AWS serves at that position and AWS-inaccurate description/allowed-value text; and because CacheNodeTypeSpecificParameters is absent entirely, node-type-sensitive parameters (e.g. the family's maxmemory parameter) cannot be discovered at all, so sizing logic keyed on CacheNodeTypeSpecificValues finds nothing locally where AWS returns a per-node-type table.

Shared Fix: the ElastiCache cache-parameter catalog the per-family default groups are materialized from, plus the DescribeCacheParameters handler that serializes CacheParameterGroupDetails — it must emit the family's complete published Parameters list in order AND populate CacheNodeTypeSpecificParameters with each node-type-specific parameter and its CacheNodeTypeSpecificValues.

Cause 1 of 10 — Memcached-era family (recorded CacheNodeTypeSpecificParameter[0] MinimumEngineVersion '1.4.5', AllowedValues '1-100000', with a CacheNodeTypeSpecificValues table over cache.m4/m5/m6g/m7g/r4/... node types). Emulator: CacheNodeTypeSpecificParameter[0] and [1] missing; Parameters[0] through [29] divergent as whole members. Fixture elasticache-catalog-describe-cache-parameters step task#1 (cluster also task#2, task#3).

Cause 2 of 10 — family whose node-type-specific parameters record MinimumEngineVersion '2.6.13' and AllowedValues '0-' (per-node-type byte values such as cache.m4.large '689259315'). Emulator: CacheNodeTypeSpecificParameter[0], [1] and [2] missing; Parameters[0] through [29] divergent. Fixture step task#4.

Cause 3 of 10 — family recording MinimumEngineVersion '2.8.6'. Emulator: three CacheNodeTypeSpecificParameters missing; Parameters[0] through [34] divergent. Fixture step task#5.

Cause 4 of 10 — family recording MinimumEngineVersion '3.2.4'. Emulator: three CacheNodeTypeSpecificParameters missing; Parameters[0] through [37] divergent. Fixture step task#6 (cluster also task#7).

Cause 5 of 10 — family recording MinimumEngineVersion '4.0.9'. Emulator: three CacheNodeTypeSpecificParameters missing; Parameters[2] and [20] through [51] divergent. Fixture step task#8 (cluster also task#9).

Cause 6 of 10 — family recording MinimumEngineVersion '5.0.0'. Emulator: three CacheNodeTypeSpecificParameters missing; Parameters[7], [19] and [21] through [56] divergent. Fixture step task#10 (cluster also task#11).

Cause 7 of 10 — family recording MinimumEngineVersion '6.0.5', whose node-type table covers the newer families too (cache.c7gn.*, cache.caspianr1g.8xlarge). Emulator: three CacheNodeTypeSpecificParameters missing; Parameters[1], [9], [10] and [25] through [61] divergent. Fixture step task#12 (cluster also task#13).

Cause 8 of 10 — family recording MinimumEngineVersion '7.0.0'. Emulator: four CacheNodeTypeSpecificParameters missing; Parameters[47] through [61] divergent. Fixture step task#14 (cluster also task#15, task#16, task#17).

Cause 9 of 10 — family recording MinimumEngineVersion '8.0.0', node-type table extended with cache.c8gn.*. Emulator: four CacheNodeTypeSpecificParameters missing; Parameters[26] through [34] and [42] through [64] divergent. Fixture step task#18 (cluster also task#19).

Cause 10 of 10 — family recording MinimumEngineVersion '9.0.0', node-type table extended with cache.i8ge.48xlarge. Emulator: four CacheNodeTypeSpecificParameters missing; Parameters[3], [23] and [27] through [65] divergent. Fixture step task#20 (cluster also task#21).

No OPEN issue covers these clusters (replay reports owned_by empty for all ten). The similar issues 20261228T043228Z-elasticache-describecacheparameters-returns-a-synthesized-parameter-catalog-diverging.md and 20261225T043443Z-elasticache-describecacheparameters-per-family-catalogs-still-diverge-from.md are RESOLVED and therefore cover nothing. The open issue 20261228T043228Z-elasticache-catalog-describes-serve-synthesized-engine-default-offering.md owns the DescribeEngineDefaultParameters / DescribeReservedCacheNodesOfferings / DescribeServiceUpdates clusters (replay marks those owned_by it) but not DescribeCacheParameters.

## Evidence
Replay of trace set simparity-wire-aws-v1 against this checkout: 589 steps, 553 passed, 36 mismatched, score 93.9%. Ten mismatch clusters, service=elasticache, operation=DescribeCacheParameters, fixture_id=elasticache-catalog-describe-cache-parameters, expected_status=200 / actual_status=200, verdict=mismatch, stub_path empty, owned_by empty.

Representative cluster (step_key task#1, affected task#1/task#2/task#3):
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing — expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '158355'}, {'CacheNodeType': 'cache.m4.2xlarge', 'Value': '30412'}, ... {'CacheNodeType': 'cache.r4.large', 'Value': '12590'}, ...]}}
  $...CacheNodeTypeSpecificParameter[1]: missing
  $...Parameters.Parameter[0] through Parameter[29]: divergent whole members

The other nine clusters are the same two defects on the other families, keyed by the MinimumEngineVersion their node-type-specific parameters record:
  task#4  -> '2.6.13', CacheNodeTypeSpecificParameter[0..2] missing, Parameter[0..29] divergent
  task#5  -> '2.8.6',  CacheNodeTypeSpecificParameter[0..2] missing, Parameter[0..34] divergent
  task#6  -> '3.2.4',  CacheNodeTypeSpecificParameter[0..2] missing, Parameter[0..37] divergent
  task#8  -> '4.0.9',  CacheNodeTypeSpecificParameter[0..2] missing, Parameter[2],[20..51] divergent
  task#10 -> '5.0.0',  CacheNodeTypeSpecificParameter[0..2] missing, Parameter[7],[19],[21..56] divergent
  task#12 -> '6.0.5',  CacheNodeTypeSpecificParameter[0..2] missing, Parameter[1],[9],[10],[25..61] divergent
  task#14 -> '7.0.0',  CacheNodeTypeSpecificParameter[0..3] missing, Parameter[47..61] divergent
  task#18 -> '8.0.0',  CacheNodeTypeSpecificParameter[0..3] missing, Parameter[26..34],[42..64] divergent
  task#20 -> '9.0.0',  CacheNodeTypeSpecificParameter[0..3] missing, Parameter[3],[23],[27..65] divergent

Expected: both lists complete, in the published order, each Parameter / CacheNodeTypeSpecificParameter carrying its own ParameterName, ParameterValue, Description, DataType, AllowedValues, IsModifiable, MinimumEngineVersion and (for node-type-specific ones) the full CacheNodeTypeSpecificValues table. Actual: CacheNodeTypeSpecificParameters empty, and a different parameter at each divergent Parameters index.

The per-node-type numbers and version strings quoted above identify which parameter and family each cluster is about; the requirement is the family's published catalog, not these literal values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay trace set simparity-wire-aws-v1.
2. Replay fixture elasticache-catalog-describe-cache-parameters step task#1: call DescribeCacheParameters(CacheParameterGroupName=<the default group of that family>).
3. Assert the response carries a non-empty CacheNodeTypeSpecificParameters list matching the recording (each entry with its ParameterName, AllowedValues, MinimumEngineVersion and full CacheNodeTypeSpecificValues table), and that every Parameters member matches the recorded ParameterName/ParameterValue/Description/DataType/AllowedValues/IsModifiable at its recorded index.
4. Repeat for steps task#4, task#5, task#6, task#8, task#10, task#12, task#14, task#18 and task#20 — one per family (engine versions 2.6.13, 2.8.6, 3.2.4, 4.0.9, 5.0.0, 6.0.5, 7.0.0, 8.0.0, 9.0.0).
5. Re-replay all ten representative steps and their cluster members (task#2, task#3, task#7, task#9, task#11, task#13, task#15, task#16, task#17, task#19, task#21); all must pass.
