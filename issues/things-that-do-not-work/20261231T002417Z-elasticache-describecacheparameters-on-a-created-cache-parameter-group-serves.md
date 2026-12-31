Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-cache-parameter-group-workflow
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-cache-parameter-group-workflow
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].AllowedValues
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].DataType
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].Description
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].IsModifiable
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterName
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterValue
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: b038ce979634d338b50673141d245512f70379ac

# DescribeCacheParameters on a created cache parameter group serves a synthesized parameter list that diverges from the engine family catalog

> _Note: this issue was identified against the code base at commit `b038ce979634d338b50673141d245512f70379ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
THIS ISSUE CARRIES 1 CAUSE (Cause 1 of 1). The step answers HTTP 200 on both sides, so no HTTP status, no error code and no error message is involved — the divergence is wholly in the 200 body.

Cause 1 of 1 — DescribeCacheParameters on a cache parameter group the client just created returns a Parameters list whose entries diverge from the engine family's published parameter catalog from index 47 onward: the AllowedValues, Description, DataType, IsModifiable, ParameterName and ParameterValue members disagree, and the disagreement spanning consecutive ParameterName/ParameterValue pairs shows the emulator's list is not merely wrong in a value but carries a different set/ordering of parameters in its tail. Fixture elasticache-cache-parameter-group-workflow, step task#5 (also task#7 in the same cluster).
AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) com.amazonaws.elasticache#DescribeCacheParameters -> input DescribeCacheParametersMessage{CacheParameterGroupName (required), Source, MaxRecords, Marker}, output CacheParameterGroupDetails{Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList}, paginated{Marker/Marker/Parameters/MaxRecords}; errors CacheParameterGroupNotFoundFault (404, awsQueryError CacheParameterGroupNotFound), InvalidParameterCombinationException (400, InvalidParameterCombination), InvalidParameterValueException (400, InvalidParameterValue) — none is reached, both sides answer 200. com.amazonaws.elasticache#Parameter{ParameterName 'The name of the parameter', ParameterValue 'The value of the parameter', Description 'A description of the parameter', Source 'The source of the parameter', DataType 'The valid data type for the parameter', AllowedValues 'The valid range of values for the parameter', IsModifiable 'Indicates whether (true) or not (false) the parameter can be modified...', MinimumEngineVersion 'The earliest cache engine version to which the parameter can apply', ChangeType}, shape doc 'Describes an individual setting that controls some aspect of ElastiCache behavior'. The model constrains the member types but names no values, so the catalog content is 'recorded behavior only': the recording shows that a newly created cache parameter group inherits, verbatim, the parameter catalog of the CacheParameterGroupFamily it was created in — the same ParameterName set in the same order, each with the family's own Description, DataType, AllowedValues, IsModifiable and MinimumEngineVersion, and ParameterValue equal to the family default until the client modifies it. Stated as the general requirement: the Parameters a describe returns for a group are the family's published catalog, identical for every group of that family in every run; only ParameterValue (and Source) moves, and only for parameters the client has modified.
Emulator: it answers 200 with a Parameters list that agrees with the recording up to index 46 and then diverges from Parameter[47] through Parameter[61] across AllowedValues, Description, DataType, IsModifiable, ParameterName and ParameterValue — e.g. Parameter[47].AllowedValues diverges on the engine's renameable-command list, and Parameter[50]/[51]/[52] disagree on ParameterName and ParameterValue together, i.e. the tail of the list holds different parameters, not the catalog's. The divergence is in the catalog the emulator synthesizes, not in anything the fixture asked for.
Why: a client reads DescribeCacheParameters to discover which settings exist for its group, whether each is modifiable, and what range a value may take, and then drives ModifyCacheParameterGroup from that answer. Against the emulator it sees parameter names the family does not have (and misses ones it does), with AllowedValues and IsModifiable that do not describe the real engine, so a tuning step validated against the emulator's catalog is wrong on AWS — and a configuration diff or compliance check that compares a group against its family's published parameter set reports drift that does not exist.
Fix: the cache-parameter-group catalog the elasticache state seeds a group from, and the Parameters projection in the DescribeCacheParameters read path, must serve the real per-family parameter catalog rather than a synthesized tail; group creation should copy the family catalog so that an unmodified group describes exactly as the family does.
Traces: elasticache-cache-parameter-group-workflow#task#5 and #task#7.

NOT already filed. The replay reports this cluster with stub_path '' and owned_by [], so no open issue carries its replay key. Named for context: open issue 20261230T043059Z-elasticache-per-family-describecacheparameters-catalogs-are-synthesized-cachenodetypespecificparameters.md owns the SAME family of fault on the per-family catalog fixture (the replay marks every elasticache-catalog-describe-cache-parameters cluster owned_by it, keyed on the absent CacheNodeTypeSpecificParameters), and 20261228T043228Z-elasticache-catalog-describes-serve-synthesized-engine-default-offering.md owns the engine-default/offering/service-update catalogs — neither carries the keys of this step, which is a describe of a client-CREATED group and whose diffs are on Parameters[47..61] members rather than on CacheNodeTypeSpecificParameters, so a fix gated on either would never re-replay this step.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up true (detail '/__admin/health answered 200 and the :46335 data listener accepts'), bootstrap_signal false, 70 fixtures replayed, 589 steps total, 546 passed, 43 mismatched, 0 errored, 0 blocked, 23 divergence clusters, score_pct 92.7.

Cluster: service 'elasticache', operation DescribeCacheParameters, fixture elasticache-cache-parameter-group-workflow, step task#5, verdict 'mismatch', expected_status 200 / actual_status 200 (body-only), affected_count 2 (elasticache-cache-parameter-group-workflow#task#5, elasticache-cache-parameter-group-workflow#task#7), stub_path '', owned_by [].

Reported diff (first one, as the replay prints it):
- $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[47].AllowedValues: value_mismatch — expected the engine's full renameable-command list 'APPEND,BITCOUNT,BITFIELD,BITOP,BITPOS,BLPOP,...,GEORADIUS_RO,GEORADIUSBYMEMBER_RO,LOLWUT,XSETID,SUBSTR,BITFIELD_RO,ACL,STRALGO'; got a list that diverges from it.

divergence_key enumerates the full set of diverging keys for this cluster, all under $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters:
- Parameter[47].AllowedValues, Parameter[47].Description
- Parameter[48].Description, Parameter[49].Description
- Parameter[50].Description, Parameter[50].ParameterName, Parameter[50].ParameterValue
- Parameter[51].Description, Parameter[51].IsModifiable, Parameter[51].ParameterName, Parameter[51].ParameterValue
- Parameter[52].AllowedValues, Parameter[52].DataType, Parameter[52].Description, Parameter[52].IsModifiable, Parameter[52].ParameterName, Parameter[52].ParameterValue
- Parameter[53].Description
- Parameter[54].AllowedValues, Parameter[54].Description
- Parameter[55].AllowedValues, Parameter[55].Description
- Parameter[56].Description, Parameter[57].Description, Parameter[58].Description, Parameter[59].Description, Parameter[60].Description
- Parameter[61].AllowedValues, Parameter[61].Description

That ParameterName and ParameterValue diverge together at indices 50, 51 and 52 is the evidence that the emulator's tail holds a different parameter SET/ORDER, not just wrong metadata on the right parameters. Indices 0..46 match, so the head of the catalog is right and only the synthesized tail is wrong.

Model evidence (smithy_query, model_path services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): DescribeCacheParameters input DescribeCacheParametersMessage{CacheParameterGroupName (required), Source, MaxRecords, Marker} -> output CacheParameterGroupDetails{Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList}, paginated{inputToken Marker, outputToken Marker, items Parameters, pageSize MaxRecords}; errors CacheParameterGroupNotFoundFault (404 / CacheParameterGroupNotFound), InvalidParameterCombinationException (400 / InvalidParameterCombination), InvalidParameterValueException (400 / InvalidParameterValue) — none reached. Parameter{ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ChangeType} with the member docs quoted above; the model pins no values, hence 'recorded behavior only' for the catalog content.

## Steps to Reproduce
1. git clone the project repository and build/boot the emulator from that checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1) against it.
3. Replay fixture elasticache-cache-parameter-group-workflow through step task#5 (CreateCacheParameterGroup in an engine family, then DescribeCacheParameters on that group) and inspect the 200 body.
4. Walk DescribeCacheParametersResult.Parameters: entries 0..46 match the recording, then from Parameter[47] on the emulator diverges — Parameter[47].AllowedValues is not the engine's renameable-command list, Parameter[47..61].Description differ, and Parameter[50], [51] and [52] carry different ParameterName/ParameterValue pairs (with [51].IsModifiable and [52].DataType/AllowedValues differing too), i.e. the tail is a different parameter set.
5. Step task#7 of the same fixture (the describe after the group is modified) diverges identically, so the defect is in the catalog the group is seeded from / projected from, not in the modify.
6. Compare the group's Parameters against the family catalog the same emulator serves for that family: an unmodified group must describe exactly as its CacheParameterGroupFamily does.
7. The step answers HTTP 200 in both the recording and the emulator; the divergence is entirely in the body.
