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
Issue-Commit: a8a274c557a22e1c7956a93730c5a0a36152ff30

# ElastiCache DescribeCacheParameters serves invented parameter catalogs for every engine family

> _Note: this issue was identified against the code base at commit `a8a274c557a22e1c7956a93730c5a0a36152ff30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
This bundle carries 10 net-new causes that share ONE root fault: the ElastiCache emulator answers DescribeCacheParameters out of a hand-written per-engine-family stand-in table instead of the parameter catalog AWS publishes, and that stand-in table has NO node-type-specific parameters at all. Every cause is status 200 -> 200: nothing here is a status or error-code divergence, the response BODY content is wrong, and it is wrong in the same two ways for every engine family the corpus walks.

Smithy grounding shared by all ten causes (com.amazonaws.elasticache#AmazonElastiCacheV9): DescribeCacheParameters(DescribeCacheParametersMessage{CacheParameterGroupName required, Source, MaxRecords, Marker}) -> CacheParameterGroupDetails{Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList}; errors CacheParameterGroupNotFoundFault (404, awsQueryError CacheParameterGroupNotFound), InvalidParameterCombinationException (400), InvalidParameterValueException (400); paginated {inputToken Marker, outputToken Marker, items Parameters, pageSize MaxRecords}. Parameter{ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable: Boolean, MinimumEngineVersion, ChangeType: enum}. CacheNodeTypeSpecificParameter{ParameterName, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, CacheNodeTypeSpecificValues: CacheNodeTypeSpecificValueList, ChangeType} with CacheNodeTypeSpecificValue{CacheNodeType, Value}. The model constrains only the SHAPE of these two lists and never their CONTENT, so the content of each family's catalog is recorded behavior only: the recorded 200 response is the reference. The requirement is general - for the family a parameter group belongs to, the emulator must serve AWS's published parameter set (names, values, descriptions, data types, allowed ranges, modifiability and minimum engine versions, at AWS's own list positions) and a NON-EMPTY CacheNodeTypeSpecificParameters list carrying one CacheNodeTypeSpecificValue per cache node type AWS supports for that family. Every concrete engine version, node-type name and byte value quoted below is a value from the recording filling that template, not itself the requirement.

The two faults repeated by every cause are: (a) CacheNodeTypeSpecificParameters is served EMPTY - every index the recording carries reports `missing`; (b) the Parameters list is a different set of parameters in a different order, so a contiguous run of indices diverges across ParameterName, ParameterValue, Description, DataType, AllowedValues, IsModifiable and MinimumEngineVersion.

Cause 1 of 10: memcached-family parameter group (recorded first node-type-specific parameter has AllowedValues '1-100000', MinimumEngineVersion '1.4.5', with a per-node-type value table spanning cache.m4.*, cache.m5.*, cache.m6g.*, cache.m7g.*, cache.r4.* and friends).
  AWS: recorded behavior only - status 200 with CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0] and [1] present and Parameters[0]..[29] carrying AWS's published entries.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0] and [1] report `missing` (list served empty) and Parameters.Parameter[0] through [29] all diverge.
  Why: a client sizing a memcached node, or validating a ModifyCacheParameterGroup payload against AllowedValues/DataType, reads parameter names and ranges that do not exist in ElastiCache and gets no node-type-specific maxmemory-style value at all.
  Fix: the static per-family parameter reference table behind the DescribeCacheParameters handler, including its (currently empty) CacheNodeTypeSpecificParameters table.
  Traces: elasticache-catalog-describe-cache-parameters#task#1 (cluster also covers task#2, task#3).

Cause 2 of 10: redis 2.6 family (recorded first node-type-specific parameter: AllowedValues '0-', MinimumEngineVersion '2.6.13', value table e.g. cache.m4.large -> '689259315', cache.m5.24xlarge -> '33750056284').
  AWS: recorded behavior only - status 200 with CacheNodeTypeSpecificParameter[0]..[2] present and Parameters[0]..[29] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0], [1] and [2] report `missing`; Parameters.Parameter[0] through [29] diverge (index 16 excepted).
  Why: same as cause 1 for this family.
  Fix: same table, the redis2.6 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#4.

Cause 3 of 10: redis 2.8 family (recorded MinimumEngineVersion '2.8.6', AllowedValues '0-').
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[2] present, Parameters[0]..[34] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[2] `missing`; Parameters.Parameter[0] through [34] diverge.
  Why: same as cause 1 for this family.
  Fix: same table, the redis2.8 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#5.

Cause 4 of 10: redis 3.2 family (recorded MinimumEngineVersion '3.2.4', AllowedValues '0-').
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[2] present, Parameters[0]..[37] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[2] `missing`; Parameters.Parameter[0], [10], [13]..[16] and [21]..[37] diverge.
  Why: same as cause 1 for this family; cluster-mode parameters for this family are among the diverging entries.
  Fix: same table, the redis3.2 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#6 (cluster also covers task#7).

Cause 5 of 10: redis 4.0 family (recorded MinimumEngineVersion '4.0.9', AllowedValues '0-').
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[2] present, Parameters up to index [51] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[2] `missing`; Parameters.Parameter[2], [4]..[7] and [20]..[51] diverge.
  Why: same as cause 1 for this family.
  Fix: same table, the redis4.0 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#8 (cluster also covers task#9).

Cause 6 of 10: redis 5.0 family (recorded MinimumEngineVersion '5.0.0', AllowedValues '0-').
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[2] present, Parameters up to index [56] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[2] `missing`; Parameters.Parameter[7], [19], [21]..[24], [32] and [41]..[56] diverge.
  Why: same as cause 1 for this family.
  Fix: same table, the redis5.0 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#10 (cluster also covers task#11).

Cause 7 of 10: redis 6.x family (recorded MinimumEngineVersion '6.0.5', AllowedValues '0-', value table now spanning the cache.c7gn.* and cache.caspianr1g.* node types as well).
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[2] present, Parameters up to index [61] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[2] `missing`; Parameters.Parameter[1], [9], [10], [25]..[27], [32] and [45]..[61] diverge.
  Why: same as cause 1 for this family; the newer node-type generations are absent from the (empty) node-type-specific table entirely.
  Fix: same table, the redis6.x family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#12 (cluster also covers task#13).

Cause 8 of 10: redis 7 family (recorded MinimumEngineVersion '7.0.0', AllowedValues '0-').
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[3] present, Parameters up to index [61] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[3] `missing`; Parameters.Parameter[47] through [61] diverge.
  Why: same as cause 1 for this family. This family's engine defaults are already reported by open issue 20261223T104954Z (cause 2 there) for DescribeEngineDefaultParameters; the parameter-GROUP path exercised here is a separate, unowned cluster.
  Fix: same table, the redis7 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#14 (cluster also covers task#15, task#16, task#17).

Cause 9 of 10: valkey 8 family (recorded MinimumEngineVersion '8.0.0', AllowedValues '0-', value table now also spanning the cache.c8gn.* node types).
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[3] present, Parameters up to index [64] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[3] `missing`; Parameters.Parameter[26]..[29], [31]..[34], [42], [43] and [47]..[64] diverge.
  Why: same as cause 1 for this family.
  Fix: same table, the valkey8 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#18 (cluster also covers task#19).

Cause 10 of 10: valkey 9 family (recorded MinimumEngineVersion '9.0.0', AllowedValues '0-', value table now also spanning cache.i8ge.48xlarge).
  AWS: recorded behavior only - status 200, CacheNodeTypeSpecificParameter[0]..[3] present, Parameters up to index [65] as published.
  Emulator: status 200, CacheNodeTypeSpecificParameter[0]..[3] `missing`; Parameters.Parameter[3], [23], [27]..[34], [42], [44] and [47]..[65] diverge.
  Why: same as cause 1 for this family.
  Fix: same table, the valkey9 family entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#20 (cluster also covers task#21).

Related but NOT covering. Open issue 20261223T104954Z-elasticache-reference-catalogs-serve-invented-content-for-engine.md describes the same family of fault but is bound to DescribeEngineDefaultParameters / DescribeReservedCacheNodesOfferings / DescribeServiceUpdates and to the elasticache-cache-parameter-group-workflow fixture; the replay reports all ten clusters here with an EMPTY owned_by, so no open issue carries their replay key. The earlier issue 20261219T143700Z-elasticache-describecacheparameters-engine-family-reference-catalogs-are-invented.md, which did name this fixture, is no longer open and therefore covers nothing. A fix must close all ten causes.

## Evidence
Ten mismatch clusters from trace set simparity-wire-aws-v1, service elasticache, operation DescribeCacheParameters, fixture elasticache-catalog-describe-cache-parameters, every one expected_status 200 -> actual_status 200, verdict mismatch, stub_path empty, owned_by EMPTY.

Shared shape of the evidence, per cause (quoting the replay detail):
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[N]: missing  -> EXPECTED a populated entry, ACTUAL nothing (the list is served empty).
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[N]: missing / value_mismatch across ParameterName, ParameterValue, Description, DataType, AllowedValues, IsModifiable, MinimumEngineVersion.

Cause 1 - step task#1, affected_count 3 (task#1, task#2, task#3).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [cache.m4.10xlarge -> '158355', cache.m4.large -> '6573', cache.m5.24xlarge -> '321865', cache.m6g.8xlarge -> '107000', cache.m7g.large -> '6537', cache.r4.16xlarge -> '416776', ...]}})
  divergence_key: CacheNodeTypeSpecificParameter[0..1] plus Parameters.Parameter[0..29].

Cause 2 - step task#4, affected_count 1.
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.6.13', 'CacheNodeTypeSpecificValues': [cache.m4.large -> '689259315', cache.m5.24xlarge -> '33750056284', cache.m6g.8xlarge -> '11132555231', cache.r4.16xlarge -> '43702157312', ...]})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0..15], [17..29].

Cause 3 - step task#5, affected_count 1.
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.8.6', ...same per-node-type value table...})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0..34].

Cause 4 - step task#6, affected_count 2 (task#6, task#7).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '3.2.4', ...})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0], [10], [13..16], [21..37].

Cause 5 - step task#8, affected_count 2 (task#8, task#9).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '4.0.9', ...})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[2], [4..7], [20..23], [35..51].

Cause 6 - step task#10, affected_count 2 (task#10, task#11).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '5.0.0', ...})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[7], [19], [21..24], [32], [41..56].

Cause 7 - step task#12, affected_count 2 (task#12, task#13).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '6.0.5', 'CacheNodeTypeSpecificValues': [cache.c7gn.12xlarge -> '8435798600', cache.c7gn.large -> '331786224', cache.caspianr1g.8xlarge -> '11360986522', ...]})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[1], [9], [10], [25..27], [32], [45..61].

Cause 8 - step task#14, affected_count 4 (task#14, task#15, task#16, task#17).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '7.0.0', ...})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[47..61].

Cause 9 - step task#18, affected_count 2 (task#18, task#19).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '8.0.0', 'CacheNodeTypeSpecificValues': [cache.c8gn.12xlarge -> '8435798600', cache.c8gn.large -> '331786224', ...]})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[26..29], [31..34], [42], [43], [47..64].

Cause 10 - step task#20, affected_count 2 (task#20, task#21).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '9.0.0', 'CacheNodeTypeSpecificValues': [cache.i8ge.48xlarge -> '162942628659', cache.c8gn.16xlarge -> '11360986522', ...]})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[3], [23], [27..34], [42], [44], [47..65].

In every cause the requirement is the catalog CONTENT AWS publishes for the requested family; the specific engine versions, node-type names and byte values quoted above are the recording's values filling that template, not the requirement itself.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it, and replay trace set simparity-wire-aws-v1 (replay_wire_corpus). All ten clusters come back as DescribeCacheParameters mismatches on fixture elasticache-catalog-describe-cache-parameters with owned_by EMPTY.
2. For each engine family the fixture walks, call DescribeCacheParameters with the family's parameter group name and assert BOTH of the following against AWS's published catalog for that family:
   a. CacheParameterGroupDetails.CacheNodeTypeSpecificParameters is NON-EMPTY, and each entry carries MinimumEngineVersion, AllowedValues and one CacheNodeTypeSpecificValue (CacheNodeType / Value) per cache node type AWS supports for the family. Today the list is served empty for every family, so every expected index reports `missing`.
   b. Parameters[*].ParameterName / ParameterValue / Description / DataType / AllowedValues / IsModifiable / MinimumEngineVersion match index by index. Today a contiguous run of indices is a different set of parameters in a different order.
3. Cause 1: step task#1 (cluster covers task#2, task#3) - memcached family, recorded CacheNodeTypeSpecificParameter[0] AllowedValues '1-100000', MinimumEngineVersion '1.4.5'; Parameters[0..29] diverge.
4. Cause 2: step task#4 - redis 2.6 (MinimumEngineVersion '2.6.13'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[0..29] diverge.
5. Cause 3: step task#5 - redis 2.8 (MinimumEngineVersion '2.8.6'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[0..34] diverge.
6. Cause 4: step task#6 (covers task#7) - redis 3.2 (MinimumEngineVersion '3.2.4'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[0], [10], [13..16], [21..37] diverge.
7. Cause 5: step task#8 (covers task#9) - redis 4.0 (MinimumEngineVersion '4.0.9'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[2], [4..7], [20..23], [35..51] diverge.
8. Cause 6: step task#10 (covers task#11) - redis 5.0 (MinimumEngineVersion '5.0.0'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[7], [19], [21..24], [32], [41..56] diverge.
9. Cause 7: step task#12 (covers task#13) - redis 6.x (MinimumEngineVersion '6.0.5'); CacheNodeTypeSpecificParameter[0..2] missing, Parameters[1], [9], [10], [25..27], [32], [45..61] diverge.
10. Cause 8: step task#14 (covers task#15..task#17) - redis 7 (MinimumEngineVersion '7.0.0'); CacheNodeTypeSpecificParameter[0..3] missing, Parameters[47..61] diverge.
11. Cause 9: step task#18 (covers task#19) - valkey 8 (MinimumEngineVersion '8.0.0'); CacheNodeTypeSpecificParameter[0..3] missing, Parameters[26..29], [31..34], [42], [43], [47..64] diverge.
12. Cause 10: step task#20 (covers task#21) - valkey 9 (MinimumEngineVersion '9.0.0'); CacheNodeTypeSpecificParameter[0..3] missing, Parameters[3], [23], [27..34], [42], [44], [47..65] diverge.
13. A fix must close all ten causes: re-replay every step named in 3-12 (they are carried as this issue's trace_ids) before submitting.
