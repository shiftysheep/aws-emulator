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
Issue-Related: 20261229T091831Z-elasticache-per-engine-family-parameter-catalogs-are-generated.md
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: a2db6cd640a3ccf7ce5b74474e6e3f9fdd1c0308

# ElastiCache custom parameter group reads drop parameters, shifting every later member and its Description

> _Note: this issue was identified against the code base at commit `a2db6cd640a3ccf7ce5b74474e6e3f9fdd1c0308`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
Cause 1 of 1: DescribeCacheParameters against a cache parameter group created earlier in the same workflow answers 200, but the Parameters list it returns is not the group's real parameter set. From index 47 onward the served members diverge - first only in metadata (Description, AllowedValues), then in identity (ParameterName/ParameterValue/DataType/IsModifiable change too) - and the last two recorded members are absent entirely. That pattern is a membership defect: the emulator's list omits one or more parameters the family really has, so every index past the omission carries a different parameter than AWS serves there, and the tail runs short.

AWS: Smithy (com-amazonaws-elasticache-amazonelasticachev9): DescribeCacheParameters(CacheParameterGroupName required, Source, MaxRecords, Marker) -> CacheParameterGroupDetails { Marker, Parameters: ParametersList, CacheNodeTypeSpecificParameters }; errors CacheParameterGroupNotFoundFault (CacheParameterGroupNotFound, 404), InvalidParameterCombinationException (400), InvalidParameterValueException (400). Smithy: Parameter { ParameterName, ParameterValue, Description ('A description of the parameter'), Source, DataType ('The valid data type for the parameter'), AllowedValues ('The valid range of values for the parameter'), IsModifiable, MinimumEngineVersion, ChangeType }. WHICH parameters a custom group exposes, and each parameter's Description/DataType/AllowedValues text, is recorded behavior only: a newly created group inherits the complete parameter set of its CacheParameterGroupFamily, with AWS's own description and allowed-value text for each, and that set must be stable and complete across reads. The recording shows, at index 47, a command-rename parameter whose AllowedValues enumerates the family's full command set (a comma-separated list running from APPEND through ...,BITFIELD_RO,ACL,STRALGO). Recorded status 200, no error.
Emulator: 200, but $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[47].AllowedValues is reported value_mismatch against that recorded command list; Parameter[47].Description, [48].Description and [49].Description are value_mismatch; Parameter[50] through Parameter[61] diverge on whole-member fields (ParameterName, ParameterValue, Description, DataType, IsModifiable, AllowedValues - i.e. a different parameter sits at each of those indexes); and Parameter[62] and Parameter[63] are missing outright.
Why: a client that created a parameter group and then reads it back to render an editor, to resolve a parameter by position, or to validate a ModifyCacheParameterGroup / ResetCacheParameterGroup value against the parameter's AllowedValues gets the wrong parameter under a given name/index, AWS-inaccurate description and allowed-value text, and never sees the final two parameters at all - so those two can never be configured through the emulator and any value validated against the shifted AllowedValues is validated against the wrong parameter's range.
Fix: the cache-parameter catalog the custom parameter group is materialized from and the DescribeCacheParameters handler that serializes CacheParameterGroupDetails.Parameters for a user-created group - the full family parameter set must be materialized, in the published order, with each parameter's own Description/DataType/AllowedValues.
Traces: elasticache-cache-parameter-group-workflow#task#5 (same cluster: task#7).

No OPEN issue covers this cluster (the replay reports owned_by empty). Several similar issues exist but are RESOLVED and therefore cover nothing, notably 20261121T135312Z-elasticache-describecacheparameters-on-a-custom-parameter-group-serves.md and 20261129T101236Z-elasticache-describecacheparameters-parameter-group-reads-serve-paraphrased-descriptions.md. The companion bundle filed in this same pass ('ElastiCache per-engine-family parameter catalogs are generated instead of served from the published catalog') covers the read-only per-family catalog fixture; this cause is the read-back of a group created through the CreateCacheParameterGroup/ModifyCacheParameterGroup workflow and is a separate cluster.

## Evidence
Replay of trace set simparity-wire-aws-v1: 1 mismatch cluster, service=elasticache, operation=DescribeCacheParameters, fixture_id=elasticache-cache-parameter-group-workflow, step_key=task#5, affected steps task#5 and task#7, expected_status=200 / actual_status=200, verdict=mismatch, stub_path empty, owned_by empty.

  $.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[47].AllowedValues: value_mismatch - expected the family's full command enumeration 'APPEND,BITCOUNT,BITFIELD,BITOP,BITPOS,BLPOP,BRPOP,BRPOPLPUSH,BZPOPMIN,BZPOPMAX,CLIENT,COMMAND,DBSIZE,... ,GEORADIUS_RO,GEORADIUSBYMEMBER_RO,LOLWUT,XSETID,SUBSTR,BITFIELD_RO,ACL,STRALGO'; the emulator served a different string for that member.
  $...Parameter[47].Description, Parameter[48].Description, Parameter[49].Description: value_mismatch.
  $...Parameter[50] through Parameter[61]: AllowedValues, DataType, Description, IsModifiable, ParameterName and ParameterValue all divergent (a different parameter occupies each index).
  $...Parameter[62], Parameter[63]: missing (the served list ends short of the recorded one).

The comma-separated command list is quoted to identify the parameter and show that the whole published enumeration is the requirement; the requirement is the family's real command set for that parameter, not this one recording's literal string.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture elasticache-cache-parameter-group-workflow step task#5: create a cache parameter group in the workflow's family, then call DescribeCacheParameters on it.
3. Assert the returned Parameters list has the same membership and order as the recording: Parameter[62] and Parameter[63] present, and for every index from 47 to 63 the recorded ParameterName, ParameterValue, Description, DataType, IsModifiable and AllowedValues (including the full command enumeration on the command-rename parameter at index 47).
4. Re-replay elasticache-cache-parameter-group-workflow#task#5 and its cluster member task#7; both must pass.

## Resolution

The membership defect is fixed in the per-family catalog both parameter reads
project (`src/state/parameters.rs`).

A family's catalog is its ENGINE's own set of settings as the service publishes
them for that line, so every setting the engine has on that line is published,
under the spelling that line's release uses, at the position the published name
order gives it. That rule was already recorded here for six of the seven
settings the engine's replica generation renamed or added, and two rows of that
generation were missing from the table altogether: the replica-side eviction
flag the generation introduced, and the lazyfree flush a replica performs while
it syncs, whose pre-rename spelling the older lines publish. Both sit in the
published order between the replication-backlog rows and the reserved-memory
rows, so their absence moved every row behind them up an index and cut the tail
of every line from the replica generation onwards short — which is the shift
this issue reports from index 47 on. The rows are now published with their own
columns, the pre-rename spelling is recorded as withdrawn at the release that
renamed it, and `tests/all/published_replica_generation_rows.rs` holds the
whole rule on the wire: which lines publish which spelling, each row's published
columns through both catalog reads, the row's position in the published order,
and the write each row's modifiability allows or refuses.

Still divergent, and not closed here, so it is not lost: the per-row TEXT of
three rows of this family's tail — the command-rename row's published
`AllowedValues` and the published `Description` of that row and of the two
replication-backlog rows behind it. Those are catalog content the replay
withholds (it reports which index and member differ and never what they should
say), and no rule in the model or in this service produces them, so matching
them would mean writing one recording's literal strings into the table to fit
it.
