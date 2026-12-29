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
Issue-Commit: a2db6cd640a3ccf7ce5b74474e6e3f9fdd1c0308

# ElastiCache per-engine-family parameter catalogs are generated instead of served from the published catalog

> _Note: this issue was identified against the code base at commit `a2db6cd640a3ccf7ce5b74474e6e3f9fdd1c0308`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
DescribeCacheParameters answers 200 for every cache-parameter-group family, but the body is a catalog the emulator generates at runtime rather than the catalog AWS publishes for that family. In EVERY family the entire CacheNodeTypeSpecificParameters list is served with no members, and a large, family-specific span of the Parameters list diverges member-for-member. This is TEN distinct causes - one per engine family exercised by the corpus - all in service elasticache and all rooted in the same fault: the per-family parameter catalog is synthesized rather than seeded from AWS's published parameter set. A fixer must close ALL TEN before submitting.

Note on existing issues: the open issue 'ElastiCache catalog describes serve synthesized engine-default, offering and service-update data' (20261228T043228Z-elasticache-catalog-describes-serve-synthesized-engine-default-offering.md) discusses the 9.0.0 family in prose, but its replay keys cover only DescribeEngineDefaultParameters, DescribeReservedCacheNodesOfferings and DescribeServiceUpdates - the replay reports owned_by empty for every DescribeCacheParameters cluster below, so none of them is covered by it. The several resolved issues with similar titles (e.g. 20261228T043228Z-elasticache-describecacheparameters-returns-a-synthesized-parameter-catalog-diverging.md, 20261225T043443Z-elasticache-describecacheparameters-per-family-catalogs-still-diverge-from.md) are closed and cover nothing.

General behavior required (applies to all ten causes):
AWS: Smithy (com-amazonaws-elasticache-amazonelasticachev9): DescribeCacheParameters(CacheParameterGroupName required, Source, MaxRecords, Marker) -> CacheParameterGroupDetails { Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList }; errors CacheParameterGroupNotFoundFault (CacheParameterGroupNotFound, 404), InvalidParameterCombinationException (400), InvalidParameterValueException (400); paginated inputToken Marker / outputToken Marker / items Parameters / pageSize MaxRecords. Smithy: Parameter { ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ChangeType }; CacheNodeTypeSpecificParameter { ParameterName, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, CacheNodeTypeSpecificValues: list of CacheNodeTypeSpecificValue { CacheNodeType, Value }, ChangeType } - documented as 'A parameter that has a different value for each cache node type it is applied to'. WHICH parameters a family has, their descriptions/AllowedValues/MinimumEngineVersion, and which of them are node-type-scaled is recorded behavior only; the recordings show a stable, family-specific catalog in which the memory/connection-scaled parameters appear under CacheNodeTypeSpecificParameters with one CacheNodeTypeSpecificValue per supported CacheNodeType. Recorded status 200, no error.
Emulator: 200 in every case, with CacheNodeTypeSpecificParameters empty (every expected CacheNodeTypeSpecificParameter reported missing) and a family-specific set of Parameters members diverging.
Why: a client that enumerates a family's parameters to render a parameter-group editor, validates a ModifyCacheParameterGroup value against AllowedValues/IsModifiable, diffs a custom group against its family defaults, or reads a node-type-scaled default (maxmemory, maxclients and the other per-node-type limits) to size a cluster, gets a parameter set that does not exist on AWS and sees NO node-type-scaled parameters at all. Every validation, drift calculation and sizing decision taken from it is wrong, and ModifyCacheParameterGroup calls built from it name parameters AWS would reject.
Fix: the per-engine-family cache-parameter catalog seed data for the elasticache service, and the DescribeCacheParameters handler that projects it into CacheParameterGroupDetails.Parameters and CacheParameterGroupDetails.CacheNodeTypeSpecificParameters (the node-type-scaled parameters must be emitted under CacheNodeTypeSpecificParameters with their CacheNodeTypeSpecificValues table, not dropped).

Cause 1 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 1.4.5.
Emulator: CacheNodeTypeSpecificParameter[0] and [1] missing (expected [0] with AllowedValues '1-100000', MinimumEngineVersion '1.4.5' and a CacheNodeTypeSpecificValues table holding one CacheNodeTypeSpecificValue per supported CacheNodeType), and Parameters.Parameter[0] through Parameter[29] all divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#1 (same cluster: task#2, task#3).

Cause 2 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 2.6.13.
Emulator: CacheNodeTypeSpecificParameter[0], [1] and [2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '2.6.13' and a per-CacheNodeType value table), and Parameters.Parameter[0]-[2], [10]-[15] and [17]-[28] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#4.

Cause 3 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 2.8.6.
Emulator: CacheNodeTypeSpecificParameter[0]-[2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '2.8.6'), and Parameters.Parameter[0]-[2], [10]-[18] and [20]-[34] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#5.

Cause 4 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 3.2.4.
Emulator: CacheNodeTypeSpecificParameter[0]-[2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '3.2.4'), and Parameters.Parameter[0], [10], [13]-[16] and [21]-[37] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#6 (same cluster: task#7).

Cause 5 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 4.0.9.
Emulator: CacheNodeTypeSpecificParameter[0]-[2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '4.0.9'), and Parameters.Parameter[2], [4]-[7], [20]-[23] and [35]-[51] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#8 (same cluster: task#9).

Cause 6 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 5.0.0.
Emulator: CacheNodeTypeSpecificParameter[0]-[2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '5.0.0'), and Parameters.Parameter[7], [19], [21]-[24], [32] and [41]-[56] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#10 (same cluster: task#11).

Cause 7 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 6.0.5.
Emulator: CacheNodeTypeSpecificParameter[0]-[2] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '6.0.5' and a value table that by this family also covers the cache.c7gn.* and cache.caspianr1g.* node types), and Parameters.Parameter[1], [9], [10], [25]-[27], [32] and [45]-[61] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#12 (same cluster: task#13).

Cause 8 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 7.0.0.
Emulator: CacheNodeTypeSpecificParameter[0]-[3] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '7.0.0'), and Parameters.Parameter[47]-[61] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#14 (same cluster: task#15, task#16, task#17).

Cause 9 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 8.0.0.
Emulator: CacheNodeTypeSpecificParameter[0]-[3] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '8.0.0' and a value table that by this family also covers the cache.c8gn.* node types), and Parameters.Parameter[26]-[29], [31]-[34], [42], [43] and [47]-[64] divergent.
Traces: elasticache-catalog-describe-cache-parameters#task#18 (same cluster: task#19).

Cause 10 of 10 - family whose node-type-scaled parameters carry MinimumEngineVersion 9.0.0.
Emulator: CacheNodeTypeSpecificParameter[0]-[3] missing (expected [0] with AllowedValues '0-', MinimumEngineVersion '9.0.0' and a value table that by this family also covers the newest node types, e.g. cache.i8ge.48xlarge), and Parameters.Parameter[3], [23], [27]-[34], [42], [44] and [47]-[65] divergent. This is the cluster the open issue 20261228T043228Z discusses in prose but does not carry a replay key for.
Traces: elasticache-catalog-describe-cache-parameters#task#20 (same cluster: task#21).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: 10 mismatch clusters, service=elasticache, operation=DescribeCacheParameters, expected_status=200 / actual_status=200, verdict=mismatch, stub_path empty, owned_by empty for all ten.

Cause 1 - elasticache-catalog-describe-cache-parameters#task#1:
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.large', 'Value': '6573'}, {'CacheNodeType': 'cache.m5.large', 'Value': '6537'}, {'CacheNodeType': 'cache.r4.large', 'Value': '12590'}, ...one entry per supported CacheNodeType]}}
  CacheNodeTypeSpecificParameter[1] likewise missing; Parameters.Parameter[0]..[29] divergent.
  (affected steps: task#1, task#2, task#3)

Cause 2 - elasticache-catalog-describe-cache-parameters#task#4:
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.6.13', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m5.large', 'Value': '685454275'}, {'CacheNodeType': 'cache.m6g.xlarge', 'Value': '1389192172'}, ...]}}
  CacheNodeTypeSpecificParameter[1], [2] missing; Parameters.Parameter[0]-[2],[10]-[15],[17]-[28] divergent.

Cause 3 - elasticache-catalog-describe-cache-parameters#task#5:
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.8.6', 'CacheNodeTypeSpecificValues': {...per-node-type table...}}
  CacheNodeTypeSpecificParameter[1], [2] missing; Parameters.Parameter[0]-[2],[10]-[18],[20]-[34] divergent.

Cause 4 - elasticache-catalog-describe-cache-parameters#task#6 (also task#7):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '3.2.4', ...}; [1], [2] missing.
  Parameters.Parameter[0],[10],[13]-[16],[21]-[37] divergent.

Cause 5 - elasticache-catalog-describe-cache-parameters#task#8 (also task#9):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '4.0.9', ...}; [1], [2] missing.
  Parameters.Parameter[2],[4]-[7],[20]-[23],[35]-[51] divergent.

Cause 6 - elasticache-catalog-describe-cache-parameters#task#10 (also task#11):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '5.0.0', ...}; [1], [2] missing.
  Parameters.Parameter[7],[19],[21]-[24],[32],[41]-[56] divergent.

Cause 7 - elasticache-catalog-describe-cache-parameters#task#12 (also task#13):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '6.0.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.c7gn.large', 'Value': '331786224'}, {'CacheNodeType': 'cache.caspianr1g.8xlarge', 'Value': '11360986522'}, ...]}}; [1], [2] missing.
  Parameters.Parameter[1],[9],[10],[25]-[27],[32],[45]-[61] divergent.

Cause 8 - elasticache-catalog-describe-cache-parameters#task#14 (also task#15, task#16, task#17):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '7.0.0', ...}; [1], [2], [3] missing.
  Parameters.Parameter[47]-[61] divergent.

Cause 9 - elasticache-catalog-describe-cache-parameters#task#18 (also task#19):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '8.0.0', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.c8gn.large', 'Value': '331786224'}, ...]}}; [1], [2], [3] missing.
  Parameters.Parameter[26]-[29],[31]-[34],[42],[43],[47]-[64] divergent.

Cause 10 - elasticache-catalog-describe-cache-parameters#task#20 (also task#21):
  CacheNodeTypeSpecificParameter[0]: missing - expected {'AllowedValues': '0-', 'MinimumEngineVersion': '9.0.0', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.i8ge.48xlarge', 'Value': '162942628659'}, ...]}}; [1], [2], [3] missing.
  Parameters.Parameter[3],[23],[27]-[34],[42],[44],[47]-[65] divergent.

Note on values: the concrete per-node-type numbers and node-type names above are quoted from the recording to identify WHICH parameters and which scaling table are missing. The requirement is that the served catalog be the family's published catalog (membership, ParameterName, Description, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, and the CacheNodeTypeSpecificValues table keyed by CacheNodeType), not these particular literals.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (fixture elasticache-catalog-describe-cache-parameters walks one cache-parameter-group family per step).
2. Cause 1: replay elasticache-catalog-describe-cache-parameters step task#1 and assert DescribeCacheParametersResult.CacheNodeTypeSpecificParameters is non-empty and matches the recorded node-type-scaled parameters (AllowedValues, MinimumEngineVersion 1.4.5, one CacheNodeTypeSpecificValue per CacheNodeType), and that Parameters matches the recorded list member-for-member.
3. Cause 2: same assertion for step task#4 (MinimumEngineVersion 2.6.13).
4. Cause 3: same for step task#5 (2.8.6).
5. Cause 4: same for step task#6 (3.2.4).
6. Cause 5: same for step task#8 (4.0.9).
7. Cause 6: same for step task#10 (5.0.0).
8. Cause 7: same for step task#12 (6.0.5, value table covering cache.c7gn.*/cache.caspianr1g.*).
9. Cause 8: same for step task#14 (7.0.0).
10. Cause 9: same for step task#18 (8.0.0, value table covering cache.c8gn.*).
11. Cause 10: same for step task#20 (9.0.0, value table covering the newest node types).
12. Re-replay all ten fixture#step bindings (task#1, #4, #5, #6, #8, #10, #12, #14, #18, #20) plus their cluster members (task#2, #3, #7, #9, #11, #13, #15, #16, #17, #19, #21); all must pass.
