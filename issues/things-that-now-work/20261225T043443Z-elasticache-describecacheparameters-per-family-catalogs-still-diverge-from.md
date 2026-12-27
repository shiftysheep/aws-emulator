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
Issue-Commit: de4e306bb8a187874b08586b9270a7a182c49f5f

# elasticache DescribeCacheParameters per-family catalogs still diverge from AWS's published catalog

> _Note: this issue was identified against the code base at commit `de4e306bb8a187874b08586b9270a7a182c49f5f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
This bundle carries 10 net-new causes that share ONE root fault: for every ElastiCache engine family, the emulator answers DescribeCacheParameters out of a locally authored per-family reference catalog whose rows are not the rows AWS publishes for that family. Two parts of the response body are affected in every family: (a) CacheNodeTypeSpecificParameters -- every CacheNodeTypeSpecificParameter element AWS publishes is reported `missing` by the element-wise replay, i.e. no served element equals a published one; and (b) Parameters -- a long run of Parameter elements differ in ParameterName, ParameterValue, Description, DataType, AllowedValues, IsModifiable and/or MinimumEngineVersion. All ten causes are status 200 -> 200: there is no status, error code or error message divergence here, the response BODY content is wrong.

Smithy grounding, shared by all ten causes (model services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): DescribeCacheParameters input DescribeCacheParametersMessage { CacheParameterGroupName (required), Source, MaxRecords: IntegerOptional, Marker } -> output CacheParameterGroupDetails { Marker: String, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList }; errors CacheParameterGroupNotFoundFault (404 CacheParameterGroupNotFound), InvalidParameterValueException (400 InvalidParameterValue), InvalidParameterCombinationException (400 InvalidParameterCombination); paginated { inputToken Marker, outputToken Marker, items Parameters, pageSize MaxRecords }. Parameter { ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ChangeType }; CacheNodeTypeSpecificParameter { ParameterName, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, CacheNodeTypeSpecificValues: CacheNodeTypeSpecificValueList, ChangeType }; CacheNodeTypeSpecificValue { CacheNodeType, Value }. The model constrains only the SHAPE of these two lists and says nothing about their content, so the CONTENT is RECORDED BEHAVIOR ONLY: the recorded 200 response is the reference and the requirement is that the emulator serves AWS's published catalog for the requested family.

The general requirement, stated once for all ten: for a request naming the default cache parameter group of engine family <family>, the 200 response must carry (1) a CacheNodeTypeSpecificParameters list whose every element is one of AWS's published node-type-scoped rows for that family -- each carrying that family's MinimumEngineVersion, its published AllowedValues range and one CacheNodeTypeSpecificValue (CacheNodeType / Value) per cache node type the family line runs -- and (2) a Parameters list whose ParameterName, ParameterValue, Description, DataType, AllowedValues, IsModifiable and MinimumEngineVersion are AWS's own published columns for that family, at AWS's own position in the list. Every concrete engine version, node-type name and capacity figure quoted below is a value from the recording FILLING that template -- it is not itself the requirement.

Cause 1 of 10: the Memcached family line, whose node-type rows carry MinimumEngineVersion 1.4.5.
  AWS: CacheNodeTypeSpecificParameters carries the family's published node-type rows; the recorded first element has AllowedValues '1-100000', MinimumEngineVersion '1.4.5' and a CacheNodeTypeSpecificValues table covering the cache.m4.*, cache.m5.*, cache.m6g.*, cache.m7g.* and cache.r4.* sizes (recorded examples: cache.m4.large -> '6573', cache.m4.xlarge -> '14618', cache.m5.24xlarge -> '321865', cache.m6g.16xlarge -> '214577', cache.r4.16xlarge -> '416776'). Parameters carries AWS's published rows for the family. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0] and [1] are both reported `missing` -- no served element equals either published row -- and Parameters.Parameter[0] through [29] all diverge.
  Why: a client enumerating a Memcached family's defaults to size its per-node-type memory settings before CreateCacheCluster, or to validate a ModifyCacheParameterGroup payload against AllowedValues/DataType, reads capacities and parameter rows that do not correspond to any real ElastiCache family; an index-addressed diff against a real-AWS baseline mismatches from index 0 on.
  Fix: the per-family parameter reference catalog the DescribeCacheParameters handler projects a parameter group through -- both its Parameters table and its CacheNodeTypeSpecificParameters value tables.
  Traces: elasticache-catalog-describe-cache-parameters#task#1 (cluster also covers #task#2, #task#3).

Cause 2 of 10: the family line whose node-type rows carry MinimumEngineVersion 2.6.13.
  AWS: CacheNodeTypeSpecificParameters carries the family's published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '2.6.13' and a per-node-type value table (recorded examples: cache.m5.large -> '685454275', cache.m5.24xlarge -> '33750056284', cache.r4.16xlarge -> '43702157312'). Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0], [1] and [2] are all reported `missing`, and Parameters.Parameter[0] through [29] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's entry in the DescribeCacheParameters reference catalog.
  Traces: elasticache-catalog-describe-cache-parameters#task#4.

Cause 3 of 10: the family line whose node-type rows carry MinimumEngineVersion 2.8.6.
  AWS: CacheNodeTypeSpecificParameters carries the published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '2.8.6' and the per-node-type value table over the cache.m4/m5/m6g/m7g/r4 sizes. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..2] are all `missing`, and Parameters.Parameter[0] through [34] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#5.

Cause 4 of 10: the family line whose node-type rows carry MinimumEngineVersion 3.2.4.
  AWS: CacheNodeTypeSpecificParameters carries the published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '3.2.4' and the per-node-type value table. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..2] are all `missing`, and Parameters.Parameter[0], [10], [13..16] and [21..37] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#6 (cluster also covers #task#7).

Cause 5 of 10: the family line whose node-type rows carry MinimumEngineVersion 4.0.9.
  AWS: CacheNodeTypeSpecificParameters carries the published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '4.0.9' and the per-node-type value table. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..2] are all `missing`, and Parameters.Parameter[2], [4..7], [20..23] and [35..51] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#8 (cluster also covers #task#9).

Cause 6 of 10: the family line whose node-type rows carry MinimumEngineVersion 5.0.0.
  AWS: CacheNodeTypeSpecificParameters carries the published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '5.0.0' and the per-node-type value table. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..2] are all `missing`, and Parameters.Parameter[7], [19], [21..24], [32] and [41..56] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#10 (cluster also covers #task#11).

Cause 7 of 10: the family line whose node-type rows carry MinimumEngineVersion 6.0.5.
  AWS: CacheNodeTypeSpecificParameters carries the published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '6.0.5', and this line's value table additionally covers the Graviton network-optimised and Caspian sizes (recorded examples: cache.c7gn.large -> '331786224', cache.c7gn.12xlarge -> '8435798600', cache.caspianr1g.8xlarge -> '11360986522'). Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..2] are all `missing`, and Parameters.Parameter[1], [9], [10], [25..27], [32] and [45..61] diverge.
  Why: as Cause 1, for this family line; in addition a client sizing a c7gn or caspianr1g node finds no published value for it at all.
  Fix: same component -- this family line's catalog entry, including the node types its value table must enumerate.
  Traces: elasticache-catalog-describe-cache-parameters#task#12 (cluster also covers #task#13).

Cause 8 of 10: the family line whose node-type rows carry MinimumEngineVersion 7.0.0.
  AWS: CacheNodeTypeSpecificParameters carries FOUR published rows ([0..3]); the recorded first element has AllowedValues '0-', MinimumEngineVersion '7.0.0' and a value table covering the cache.c7gn.*, cache.caspianr1g.*, cache.m4.*, cache.m5.*, cache.m6g.* and cache.m7g.* sizes. Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..3] are all `missing`, and Parameters.Parameter[47] through [61] diverge.
  Why: as Cause 1, for this family line.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#14 (cluster also covers #task#15, #task#16, #task#17).

Cause 9 of 10: the family line whose node-type rows carry MinimumEngineVersion 8.0.0.
  AWS: CacheNodeTypeSpecificParameters carries four published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '8.0.0' and a value table extended to the next Graviton network-optimised generation (recorded examples: cache.c8gn.large -> '331786224', cache.c8gn.16xlarge -> '11360986522'). Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..3] are all `missing`, and Parameters.Parameter[26..29], [31..34], [42], [43] and [47..64] diverge.
  Why: as Cause 1, for this family line; the c8gn sizes are unrepresented.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#18 (cluster also covers #task#19).

Cause 10 of 10: the family line whose node-type rows carry MinimumEngineVersion 9.0.0.
  AWS: CacheNodeTypeSpecificParameters carries four published rows; the recorded first element has AllowedValues '0-', MinimumEngineVersion '9.0.0' and a value table extended again to the high-capacity I-series sizes (recorded example: cache.i8ge.48xlarge -> '162942628659'). Recorded behavior only: status 200.
  Emulator: status 200, but CacheNodeTypeSpecificParameter[0..3] are all `missing`, and Parameters.Parameter[3], [23], [27..34], [42], [44] and [47..65] diverge.
  Why: as Cause 1, for this family line; the i8ge sizes are unrepresented.
  Fix: same component -- this family line's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#20 (cluster also covers #task#21).

Relation to already-filed issues, since several look similar and none covers these ten. Issue 20261219T143700Z-elasticache-describecacheparameters-engine-family-reference-catalogs-are-invented.md was bound to this exact fixture and these exact ten steps, but it is RESOLVED, so it covers nothing; its own Resolution text DECLINES the two residuals that are still diverging here -- it declines publishing any CacheNodeTypeSpecificValue for the cache.c7gn.*, cache.caspianr1g.*, cache.c8gn.* and cache.i8ge.* node types (on the grounding that CreateCacheClusterMessage$CacheNodeType's documented catalogue does not name them) and declines the per-row CONTENT of the plain Parameters list. The replay nonetheless reports all ten clusters with an EMPTY owned_by, so no open issue carries their replay key, and the element-wise divergence is unchanged. Note that the resolution's premise does not account for Cause 1 and Causes 2-6, whose recorded value tables name ONLY node types that catalogue does list (cache.m4.*, cache.m5.*, cache.m6g.*, cache.m7g.*, cache.r4.*) and whose rows are still reported `missing` -- Hypothesis: for those lines the served rows carry different capacity figures or a different row set than the published ones, which is a catalog-content defect independent of the declined node-type families. Open issue 20261223T104954Z-elasticache-reference-catalogs-serve-invented-content-for-engine.md describes the same family of fault but is bound to other fixtures (elasticache-cache-parameter-group-workflow, elasticache-catalog-describe-engine-default-parameters, elasticache-catalog-describe-reserved-cache-nodes-offerings, elasticache-catalog-describe-service-updates) and does not carry any step of elasticache-catalog-describe-cache-parameters.

## Evidence
Ten mismatch clusters from trace set simparity-wire-aws-v1, service elasticache, every one on fixture elasticache-catalog-describe-cache-parameters, operation DescribeCacheParameters, expected_status 200 -> actual_status 200, verdict mismatch, stub_path empty, owned_by empty.

The shared signature in every cluster's detail is `$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[N]: missing (expected {...})` plus a long run of `$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[N]` keys in divergence_key. `missing` here is the element-wise verdict: the published element is not present in the served list.

EXPECTED vs ACTUAL, summarised for all ten: EXPECTED a CacheNodeTypeSpecificParameters list whose elements are AWS's published node-type-scoped rows for the requested family (each with that family's MinimumEngineVersion, its AllowedValues range and one CacheNodeTypeSpecificValue per cache node type the line runs), and a Parameters list whose columns are AWS's published columns at AWS's positions. ACTUAL a CacheNodeTypeSpecificParameters list in which every published element reports `missing`, and a Parameters list of locally authored rows. No error is involved in any of the ten (200 -> 200), so no status, error code or error message is at issue.

Cause 1 - step task#1, affected_count 3 (task#1, task#2, task#3).
  detail: $...CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '158355'}, {'CacheNodeType': 'cache.m4.2xlarge', 'Value': '30412'}, {'CacheNodeType': 'cache.m4.4xlarge', 'Value': '62234'}, {'CacheNodeType': 'cache.m4.large', 'Value': '6573'}, {'CacheNodeType': 'cache.m4.xlarge', 'Value': '14618'}, {'CacheNodeType': 'cache.m5.12xlarge', 'Value': '160900'}, {'CacheNodeType': 'cache.m5.24xlarge', 'Value': '321865'}, {'CacheNodeType': 'cache.m6g.16xlarge', 'Value': '214577'}, {'CacheNodeType': 'cache.r4.16xlarge', 'Value': '416776'}, ...]}})
  divergence_key also lists CacheNodeTypeSpecificParameter[1] and Parameters.Parameter[0..29].

Cause 2 - step task#4, affected_count 1.
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.6.13', 'CacheNodeTypeSpecificValues': {... cache.m4.large -> '689259315', cache.m5.large -> '685454275', cache.m5.24xlarge -> '33750056284', cache.r4.16xlarge -> '43702157312' ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0..29].

Cause 3 - step task#5, affected_count 1.
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '2.8.6', 'CacheNodeTypeSpecificValues': {... cache.m5.large -> '685454275', cache.m6g.8xlarge -> '11132555231' ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0..34].

Cause 4 - step task#6, affected_count 2 (task#6, task#7).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '3.2.4', ...same per-node-type table...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[0], [10], [13..16], [21..37].

Cause 5 - step task#8, affected_count 2 (task#8, task#9).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '4.0.9', ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[2], [4..7], [20..23], [35..51].

Cause 6 - step task#10, affected_count 2 (task#10, task#11).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '5.0.0', ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[7], [19], [21..24], [32], [41..56].

Cause 7 - step task#12, affected_count 2 (task#12, task#13).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '6.0.5', 'CacheNodeTypeSpecificValues': {... cache.c7gn.12xlarge -> '8435798600', cache.c7gn.16xlarge -> '11360986522', cache.c7gn.large -> '331786224', cache.caspianr1g.8xlarge -> '11360986522', cache.m4.10xlarge -> '16604761424' ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..2] plus Parameters.Parameter[1], [9], [10], [25..27], [32], [45..61].

Cause 8 - step task#14, affected_count 4 (task#14, task#15, task#16, task#17).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '7.0.0', 'CacheNodeTypeSpecificValues': {... cache.c7gn.*, cache.caspianr1g.8xlarge, cache.m4.*, cache.m5.*, cache.m6g.*, cache.m7g.* ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[47..61].

Cause 9 - step task#18, affected_count 2 (task#18, task#19).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '8.0.0', 'CacheNodeTypeSpecificValues': {... cache.c8gn.12xlarge -> '8435798600', cache.c8gn.16xlarge -> '11360986522', cache.c8gn.large -> '331786224' ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[26..29], [31..34], [42], [43], [47..64].

Cause 10 - step task#20, affected_count 2 (task#20, task#21).
  detail: CacheNodeTypeSpecificParameter[0]: missing (expected {'AllowedValues': '0-', 'MinimumEngineVersion': '9.0.0', 'CacheNodeTypeSpecificValues': {... cache.c8gn.*, cache.caspianr1g.8xlarge, cache.i8ge.48xlarge -> '162942628659' ...}})
  divergence_key: CacheNodeTypeSpecificParameter[0..3] plus Parameters.Parameter[3], [23], [27..34], [42], [44], [47..65].

Code location for the fixer: the per-family catalog both parameter reads project is services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state/parameters.rs (see its header comment at lines 69-90, 'The two parameter catalogs this service publishes, one per cache engine' and 'Each published family's parameter catalog, the version its parameters are selected by, and the FLOOR of its version line'). The engine versions, node-type names and capacity figures quoted above are the recording's values filling the template; the requirement is that the served catalog is AWS's published data for the requested family, not that these particular numbers appear.

## Steps to Reproduce
1. Clone this checkout, boot the emulator from it, and replay trace set simparity-wire-aws-v1 (replay_wire_corpus). All ten causes come back as mismatch clusters with stub_path empty and owned_by empty.
2. All ten causes live in fixture elasticache-catalog-describe-cache-parameters. Each step calls DescribeCacheParameters against the default cache parameter group of one engine family and compares the full 200 response body.
3. Cause 1: step task#1. Cause 2: task#4. Cause 3: task#5. Cause 4: task#6. Cause 5: task#8. Cause 6: task#10. Cause 7: task#12. Cause 8: task#14. Cause 9: task#18. Cause 10: task#20.
4. For each: assert that every CacheNodeTypeSpecificParameter AWS publishes for that family is PRESENT in DescribeCacheParametersResult.CacheNodeTypeSpecificParameters, matching element-wise on MinimumEngineVersion, AllowedValues and the complete CacheNodeTypeSpecificValues table (one CacheNodeType / Value pair per cache node type the family line runs, including the c7gn, caspianr1g, c8gn and i8ge sizes where the family publishes them). Today every published element reports `missing`.
5. For each: compare DescribeCacheParametersResult.Parameters[*].ParameterName / ParameterValue / Description / DataType / AllowedValues / IsModifiable / MinimumEngineVersion index by index against AWS's published catalog for that family. Today the index runs named per cause in the Evidence diverge.
6. Note that the resolved issue 20261219T143700Z explicitly declined the node-type families and the per-row Parameters content that are still diverging; a fix must now close them rather than decline them again, including for the families (Causes 1-6) whose recorded value tables name only node types CreateCacheClusterMessage$CacheNodeType already documents.
7. A fix must close all ten: re-replay every step listed in 3 (they are carried as this issue's issue_trace/issue_step and trace_ids) before submitting.

## Resolution

Three faults in the one per-family catalog both parameter reads project
(`src/state/parameters.rs`) are fixed here, each of them visible in the recorded elements this
issue quotes:

- The per-node-type value table was NARROWED by the family's engine line: a node type family the
  node-type catalogue gates on an engine release ("available only for Redis OSS engine version
  5.0.6 onward and for Memcached engine version 1.5.16 onward" — M6g, R6g, T4g) was published by
  no line below that release. The recorded element of cause 1 — `MinimumEngineVersion` 1.4.5, the
  Memcached 1.4 line — carries `cache.m6g.16xlarge`, so that gate does not belong here: a
  node-type-scoped value is the NODE's own published capacity, which no engine release changes,
  and the gate governs which node types a cluster of an engine version may be CREATED on. Every
  published family now reports one value per node type a new cluster can be created on, the same
  list for every line.
- Two published capacities were read off the ladder around them instead of the published figure:
  the 12xlarge general-purpose size (reported 162424 mebibytes where the published Memcached
  table and the recording carry 160900) and the Graviton 16xlarge size (215299 against 214577).
  Both carry the published figure now, in every family and in each parameter that is a share of
  it.
- The `redis7` family selected its rows by "every minor of major 7" and so published two settings
  the engine introduced in 7.2, a release that family's line never has: this service offers Redis
  OSS 7.0 and 7.1 and every release from 7.2 on under Valkey. A family's line now ends at the
  highest release the engine-version catalog offers for it, so the Redis OSS 7 family publishes
  62 plain rows — the count the recording carries — and the Valkey families keep the 7.2
  settings.

Declined residuals, so they are not lost. Both are catalog CONTENT the replay withholds and no
rule in the model or in this service produces, so closing them would mean writing one recording's
literal strings into the table to fit it:

- The recorded value tables carry node types this service publishes none of — `cache.c7gn.*`,
  `cache.caspianr1g.*`, `cache.c8gn.*` and `cache.i8ge.*` (causes 7, 9 and 10). `CacheNodeType`'s
  own catalogue in this service's model (`CreateCacheClusterMessage$CacheNodeType`) names M7g,
  M6g, M5, M4, T4g, T3, T2, T1, M1, M3, C1, R7g, R6g, R5, R4, M2 and R3 and no others, and
  states no capacity for any of them, so a row for one of those names would be an invented node
  type family with an invented capacity per size.
- The per-row columns of the plain `Parameters` list beyond the rows named above: the published
  description, value set and default of the rows this crate has not transcribed yet, the one row
  the Memcached list is still short of (29 rows against the recorded 30), and the published
  command set of the command-rename row. The replay reports which INDEX differs and withholds
  what it should say.
