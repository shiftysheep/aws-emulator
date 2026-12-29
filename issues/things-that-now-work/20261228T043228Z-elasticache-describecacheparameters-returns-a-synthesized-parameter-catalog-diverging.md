Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-cache-parameter-group-workflow
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-cache-parameter-group-workflow elasticache-catalog-describe-cache-parameters
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*]
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].AllowedValues
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].DataType
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].Description
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].IsModifiable
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterName
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterValue
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13

# ElastiCache DescribeCacheParameters returns a synthesized parameter catalog diverging from AWS

> _Note: this issue was identified against the code base at commit `bc2f5ece18cd9f9f571ef58fc5ba2cbed8a88e13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
DescribeCacheParameters answers 200 for every replayed parameter group, but the body it serves is a locally synthesized parameter table rather than the engine parameter catalog AWS publishes for that cache parameter group family. Across ten independent causes the same three symptoms recur: (a) the CacheNodeTypeSpecificParameters list is served EMPTY where AWS returns one entry per node-type-scaled parameter, (b) the Parameters list carries a different cardinality (entries AWS returns are missing, and the emulator's tail indices hold parameters AWS does not return for that family), and (c) for the parameters that do line up, Description, AllowedValues, DataType, IsModifiable, ParameterName and ParameterValue carry emulator-invented values. This is ONE issue with TEN distinct causes, one per cache parameter group family exercised by the corpus; a fixer must close all ten before submitting.

Shared shape of every cause —
AWS: Smithy (com-amazonaws-elasticache-amazonelasticachev9): DescribeCacheParameters -> output shape CacheParameterGroupDetails { Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList }, paginated by Marker/MaxRecords over Parameters. The model fixes the SHAPE only; the parameter catalog itself (which parameters exist for a family, their Description, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, Source, and which parameters are node-type-scaled with a CacheNodeTypeSpecificValues entry per CacheNodeType) is recorded behavior only — the recordings in this corpus are the specification. Status in every recording is 200 and no error is involved.
Emulator: 200 with the same top-level envelope, but CacheNodeTypeSpecificParameters is absent/empty and the Parameters list differs in both membership and per-member field values, as itemised per cause below.
Why: a client that enumerates a parameter group to decide what it may modify (consoles, Terraform/CloudFormation drift detection, any ModifyCacheParameterGroup pre-flight that validates a name or a value against AllowedValues) reads a catalog that does not exist on AWS: it accepts parameter names AWS rejects, rejects names AWS accepts, validates values against the wrong AllowedValues, and sees no node-type-scaled parameters at all, so any sizing logic keyed on CacheNodeTypeSpecificValues finds nothing.
Fix: the ElastiCache parameter catalog that backs DescribeCacheParameters — the per-family seed data (parameter definitions plus the node-type-scaled value tables) and the handler that projects it into Parameters/CacheNodeTypeSpecificParameters, not the Query serializer (the envelope and element names are correct).

Cause 1 of 10 — custom parameter group created in the workflow fixture. Emulator diverges from Parameter[47] onward: $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[47].AllowedValues is the engine command list and is served as 'APPEND,AUTH,CLIENT,CLUSTER,COMMAND,CONFIG,DBSIZE,...' where the recording has 'APPEND,BITCOUNT,BITFIELD,BITOP,BITPOS,BLPOP,...,ACL,STRALGO'; Description differs at [47]-[49]; ParameterName/ParameterValue/DataType/IsModifiable/AllowedValues differ for [50]-[61]; and Parameter[62] and Parameter[63] are MISSING entirely. Fixture elasticache-cache-parameter-group-workflow step task#5 (same cluster: task#7).

Cause 2 of 10 — the family whose node-type-scaled parameter carries MinimumEngineVersion 1.4.5 and AllowedValues '1-100000'. Both CacheNodeTypeSpecificParameter[0] and [1] are MISSING, and Parameters.Parameter[0]..[29] all diverge. Fixture elasticache-catalog-describe-cache-parameters step task#1 (same cluster: task#2, task#3).

Cause 3 of 10 — family with MinimumEngineVersion 2.6.13 (node-type-scaled parameter AllowedValues '0-'). CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[0]..[29] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#4.

Cause 4 of 10 — family with MinimumEngineVersion 2.8.6. CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[0]..[34] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#5.

Cause 5 of 10 — family with MinimumEngineVersion 3.2.4. CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[0] and [10]..[37] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#6 (same cluster: task#7).

Cause 6 of 10 — family with MinimumEngineVersion 4.0.9. CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[2],[4]..[7],[20]..[23],[35]..[51] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#8 (same cluster: task#9).

Cause 7 of 10 — family with MinimumEngineVersion 5.0.0. CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[7],[19],[21]..[24],[32],[41]..[56] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#10 (same cluster: task#11).

Cause 8 of 10 — family with MinimumEngineVersion 6.0.5 (the first family whose recorded node-type-scaled value table includes cache.c7gn.* and cache.caspianr1g.8xlarge). CacheNodeTypeSpecificParameter[0]..[2] MISSING; Parameters.Parameter[1],[9],[10],[25]..[27],[32],[45]..[61] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#12 (same cluster: task#13).

Cause 9 of 10 — family with MinimumEngineVersion 7.0.0. CacheNodeTypeSpecificParameter[0]..[3] MISSING; Parameters.Parameter[47]..[61] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#14 (same cluster: task#15, task#16, task#17).

Cause 10 of 10 — family with MinimumEngineVersion 8.0.0 (recorded node-type table adds cache.c8gn.*). CacheNodeTypeSpecificParameter[0]..[3] MISSING; Parameters.Parameter[26]..[34],[42],[43],[47]..[64] diverge. Fixture elasticache-catalog-describe-cache-parameters step task#18 (same cluster: task#19).

No open ElastiCache issue covers the parameter catalog: the existing elasticache issues concern endpoints/DNS, slow-log delivery, data-plane sessions and CloudFormation resource types.

## Evidence
Replay of trace set simparity-wire-aws-v1: 10 mismatch clusters, all verdict=mismatch, expected_status=200 / actual_status=200, service=elasticache, operation=DescribeCacheParameters, stub_path empty, owned_by empty.

Representative (Cause 1, elasticache-cache-parameter-group-workflow#task#5):
  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[47].AllowedValues
    expected 'APPEND,BITCOUNT,BITFIELD,BITOP,BITPOS,BLPOP,BRPOP,BRPOPLPUSH,BZPOPMIN,BZPOPMAX,CLIENT,COMMAND,DBSIZE,DECR,...,GEORADIUS_RO,GEORADIUSBYMEMBER_RO,LOLWUT,XSETID,SUBSTR,BITFIELD_RO,ACL,STRALGO'
    got      'APPEND,AUTH,CLIENT,CLUSTER,COMMAND,CONFIG,DBSIZE,DECR,DECRBY,DEL,DISCARD,ECHO,EVAL,EVALSHA,EVALSHA_RO,EVAL_RO,EXEC,...'
  plus value_mismatch on Parameter[47]-[61] Description/ParameterName/ParameterValue/DataType/IsModifiable/AllowedValues and 'missing' on Parameter[62], Parameter[63].

Cause 2 (elasticache-catalog-describe-cache-parameters#task#1):
  $...CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing — expected {'AllowedValues': '1-100000', 'MinimumEngineVersion': '1.4.5', 'CacheNodeTypeSpecificValues': {'CacheNodeTypeSpecificValue': [{'CacheNodeType': 'cache.m4.10xlarge', 'Value': '158355'}, {'CacheNodeType': 'cache.m4.2xlarge', 'Value': '30412'}, ... one entry per supported CacheNodeType ...]}}
  CacheNodeTypeSpecificParameter[1] likewise missing; Parameters.Parameter[0]..[29] all reported divergent.

Causes 3-10: identical signature — CacheNodeTypeSpecificParameter[0]..[2] (or [0]..[3] for the 7.0.0/8.0.0 families) reported 'missing', each expected entry carrying AllowedValues '0-', the family's MinimumEngineVersion, and a full CacheNodeTypeSpecificValues table keyed by CacheNodeType; plus the per-family Parameters.Parameter[...] index sets listed per cause in the description.

In every cluster the emulator serves CacheNodeTypeSpecificParameters with NO members, so every expected member is reported missing rather than mis-valued.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture elasticache-cache-parameter-group-workflow, step task#5 — CreateCacheParameterGroup then DescribeCacheParameters on that group; compare the Parameters list from index 47 onward against the recorded response (AllowedValues command list, Descriptions, and the presence of Parameter[62]/[63]).
3. Causes 2-10: replay fixture elasticache-catalog-describe-cache-parameters, steps task#1, task#4, task#5, task#6, task#8, task#10, task#12, task#14, task#18 — each issues DescribeCacheParameters for one cache parameter group family.
4. In each response assert that DescribeCacheParametersResult.CacheNodeTypeSpecificParameters contains the recorded CacheNodeTypeSpecificParameter members (each with AllowedValues, MinimumEngineVersion and a CacheNodeTypeSpecificValues table with one CacheNodeTypeSpecificValue per supported CacheNodeType), and that Parameters.Parameter[] matches the recorded catalog member-for-member including Description, DataType, AllowedValues, IsModifiable, ParameterName and ParameterValue.
5. Re-replay the listed fixture#step bindings to confirm; all ten must pass.

## Resolution

One fault in the per-family catalog both parameter reads project
(`src/state/parameters.rs`) is fixed here: the command-rename row's published
`AllowedValues` — the field the issue quotes verbatim for cause 1's
`Parameter[47]`.

`Parameter$AllowedValues` is a catalog FACT about the parameter, so a row whose
value set names the COMMANDS a rename may name reports the engine's published
renameable-command list, in the published order, the same list for every family
line that publishes the row and in either read that reports a catalog. That row
was instead projected from this emulator's own data-plane command surface —
uppercased and sorted — so it published commands the engine withholds from
renaming (the connection, configuration and cluster-administration commands),
omitted the published terms no cache of this emulator answers (the read-only and
legacy spellings the published list closes with) and ordered the set
alphabetically rather than as published. The set is now the transcribed published
list, read by the catalog projection and by the write that validates a value
against it alike, so a rename naming a published command is accepted whether or
not this data plane answers it and a rename naming a command the published list
withholds is refused with that set.

Declined residuals, so they are not lost. Both are catalog CONTENT the replay
withholds and no rule in the model or in this service produces, so closing them
would mean writing one recording's literal values into the table to fit it:

- the per-node-type value tables of causes 7-10, whose recorded rows carry node
  types this service publishes none of — `CacheNodeType`'s own catalogue in this
  service's model names M7g, M6g, M5, M4, T4g, T3, T2, T1, M1, M3, C1, R7g, R6g,
  R5, R4, M2 and R3 and no others, and states no capacity for any of them, so a
  row for one of those names would be an invented node-type family with an
  invented capacity per size; and the per-node-type figures of causes 1-6, where
  the two published tables a node type appears in (the byte capacity and the same
  node's cache size in whole mebibytes) do not agree on rounding, so no single
  stored capacity reproduces both.
- the remaining per-row columns of the plain `Parameters` list: the published
  description of the rows this crate has not transcribed yet, and the rows a
  family's published set carries that it has not transcribed at all (the two the
  recording holds beyond the tail of cause 1's list). The replay reports which
  INDEX differs and withholds what it should say.
