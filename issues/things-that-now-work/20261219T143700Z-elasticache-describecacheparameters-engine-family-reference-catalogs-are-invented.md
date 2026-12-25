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
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# elasticache: DescribeCacheParameters engine-family reference catalogs are invented and omit node-type parameters

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCacheParameters

## Description
This bundle carries 10 net-new causes that share ONE root fault: for every ElastiCache engine family the emulator ships a hand-written stand-in for the DescribeCacheParameters reference catalog instead of AWS's published catalog for that family. Two things go wrong in every family: (a) the CacheNodeTypeSpecificParameters list is served EMPTY, so no node-type-specific parameter (the maxmemory-style parameters that carry one CacheNodeTypeSpecificValue per cache node type) is published at all; and (b) the Parameters list carries the emulator author's own parameter names, descriptions, data types, allowed-value ranges and values, so entries are paraphrased, re-ordered and in places replaced by a different parameter entirely.

Smithy grounding, shared by all ten causes: DescribeCacheParameters -> output CacheParameterGroupDetails { Marker: String, Parameters: ParametersList, CacheNodeTypeSpecificParameters: CacheNodeTypeSpecificParametersList }; Parameter { ParameterName, ParameterValue, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ChangeType }; CacheNodeTypeSpecificParameter { ParameterName, Description, Source, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, CacheNodeTypeSpecificValues: CacheNodeTypeSpecificValueList, ChangeType }; CacheNodeTypeSpecificValue { CacheNodeType, Value }. The model constrains only the SHAPE of these lists, never their content, and it does not permit CacheNodeTypeSpecificParameters to be empty for a family whose catalog has node-type-specific parameters. The catalog content is therefore RECORDED BEHAVIOR ONLY: AWS's published per-family catalog is the requirement and the recorded 200 response is the reference. All ten causes are status 200 -> 200, so nothing here is a status or error-code divergence.

The general requirement, stated once for all ten: for a request naming the default parameter group of engine family <family>, AWS returns (1) a non-empty CacheNodeTypeSpecificParameters list in which each CacheNodeTypeSpecificParameter carries that family's MinimumEngineVersion, its AllowedValues range and one CacheNodeTypeSpecificValue per supported cache node type (CacheNodeType / Value pairs covering the cache.m4/m5/m6g/m7g/r4/r6g/c7gn/c8gn/caspianr1g/i8ge families that the family supports), and (2) a Parameters list whose ParameterName, Description, DataType, AllowedValues, IsModifiable, MinimumEngineVersion and ParameterValue are AWS's own published values for that family. The concrete engine versions, node-type names and byte counts quoted below are the recorded catalog's values filling that template; they are examples, not the requirement.

Cause 1 of 10: engine family whose node-type parameters carry MinimumEngineVersion 1.4.5 (memcached family).
  AWS: CacheNodeTypeSpecificParameters is populated - the recorded first entry has AllowedValues '1-100000', MinimumEngineVersion '1.4.5' and a CacheNodeTypeSpecificValues table (e.g. cache.m4.large -> '6573', cache.m5.24xlarge -> '321865', cache.r4.16xlarge -> '416776'); the Parameters list carries AWS's published entries for this family.
  Emulator: CacheNodeTypeSpecificParameter[0] and [1] come back `missing` (the list is empty), and Parameters entries [0] through [29] all diverge.
  Why: a client enumerating this family's defaults sees no node-type-specific parameters at all, so it cannot size maxmemory-style settings per node type, and any validation it builds on AllowedValues/DataType is wrong.
  Fix: the per-engine-family parameter reference catalog behind the DescribeCacheParameters handler (its static reference data, both the Parameters table and the CacheNodeTypeSpecificParameters table).
  Traces: elasticache-catalog-describe-cache-parameters#task#1 (cluster also covers #task#2, #task#3).

Cause 2 of 10: engine family whose node-type parameters carry MinimumEngineVersion 2.6.13.
  AWS: CacheNodeTypeSpecificParameters is populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '2.6.13', with a per-node-type value table (e.g. cache.m5.large -> '685454275', cache.m5.24xlarge -> '33750056284').
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [0..29] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's entry in the DescribeCacheParameters reference catalog.
  Traces: elasticache-catalog-describe-cache-parameters#task#4.

Cause 3 of 10: engine family whose node-type parameters carry MinimumEngineVersion 2.8.6.
  AWS: CacheNodeTypeSpecificParameters populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '2.8.6', with the per-node-type value table.
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [0..34] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#5.

Cause 4 of 10: engine family whose node-type parameters carry MinimumEngineVersion 3.2.4.
  AWS: CacheNodeTypeSpecificParameters populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '3.2.4', with the per-node-type value table.
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [0], [10], [13..16], [21..37] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#6 (cluster also covers #task#7).

Cause 5 of 10: engine family whose node-type parameters carry MinimumEngineVersion 4.0.9.
  AWS: CacheNodeTypeSpecificParameters populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '4.0.9', with the per-node-type value table.
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [2], [4..7], [20..23], [34..51] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#8 (cluster also covers #task#9).

Cause 6 of 10: engine family whose node-type parameters carry MinimumEngineVersion 5.0.0.
  AWS: CacheNodeTypeSpecificParameters populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '5.0.0', with the per-node-type value table.
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [7], [19], [21..24], [32], [36..38], [40..56] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#10 (cluster also covers #task#11).

Cause 7 of 10: engine family whose node-type parameters carry MinimumEngineVersion 6.0.5.
  AWS: CacheNodeTypeSpecificParameters populated - recorded first entry AllowedValues '0-', MinimumEngineVersion '6.0.5', and this family's value table additionally covers the c7gn and caspianr1g node types (e.g. cache.c7gn.large -> '331786224', cache.caspianr1g.8xlarge -> '11360986522').
  Emulator: CacheNodeTypeSpecificParameter[0..2] `missing`; Parameters entries [1], [9], [10], [25..27], [32], [40..42], [44..61] diverge.
  Why: as Cause 1, for this family; the newer node types are entirely unrepresented.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#12 (cluster also covers #task#13).

Cause 8 of 10: engine family whose node-type parameters carry MinimumEngineVersion 7.0.0.
  AWS: CacheNodeTypeSpecificParameters populated with four entries ([0..3]) - recorded first entry AllowedValues '0-', MinimumEngineVersion '7.0.0', c7gn/caspianr1g node types included.
  Emulator: CacheNodeTypeSpecificParameter[0..3] `missing`; Parameters entries [42..44], [46..61] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#14 (cluster also covers #task#15, #task#16, #task#17).

Cause 9 of 10: engine family whose node-type parameters carry MinimumEngineVersion 8.0.0.
  AWS: CacheNodeTypeSpecificParameters populated with four entries - recorded first entry AllowedValues '0-', MinimumEngineVersion '8.0.0', value table extended to the c8gn node types (e.g. cache.c8gn.large -> '331786224').
  Emulator: CacheNodeTypeSpecificParameter[0..3] `missing`; Parameters entries [26..29], [31..34], [43..64] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#18 (cluster also covers #task#19).

Cause 10 of 10: engine family whose node-type parameters carry MinimumEngineVersion 9.0.0.
  AWS: CacheNodeTypeSpecificParameters populated with four entries - recorded first entry AllowedValues '0-', MinimumEngineVersion '9.0.0', value table extended again to the i8ge node types (e.g. cache.i8ge.48xlarge -> '162942628659').
  Emulator: CacheNodeTypeSpecificParameter[0..3] `missing`; Parameters entries [3], [23], [27..34], [43..65] diverge.
  Why: as Cause 1, for this family.
  Fix: same component - this family's catalog entry.
  Traces: elasticache-catalog-describe-cache-parameters#task#20 (cluster also covers #task#21).

Related but NOT covering. Open issue 20261217T083454Z-elasticache-static-reference-catalogs-are-invented-rather-than.md describes the same family of fault but is bound to other fixtures (elasticache-catalog-describe-engine-default-parameters, elasticache-cache-parameter-group-workflow, elasticache-catalog-describe-reserved-cache-nodes-offerings, elasticache-catalog-describe-service-updates); its own text states that the elasticache-catalog-describe-cache-parameters clusters are owned elsewhere, and the issue it names - 20261216T022932Z-elasticache-describecacheparameters-omits-cachenodetypespecificparameters-and-serves-engine-defaults.md - is RESOLVED, as are every other prior DescribeCacheParameters catalog issue (20261030T130325Z, 20261119T140017Z, 20261121T135312Z, 20261128T223857Z, 20261129T101236Z x2, 20261206T201956Z, 20261208T133103Z). The replay accordingly reports all ten clusters below with an EMPTY owned_by, so no open issue carries their replay key.

## Evidence
Ten mismatch clusters from trace set simparity-wire-aws-v1, every one on fixture elasticache-catalog-describe-cache-parameters, operation DescribeCacheParameters, expected_status 200 -> actual_status 200, verdict mismatch, stub_path empty, owned_by empty.

The shared signature in each cluster's detail is `$.DescribeCacheParametersResponse.DescribeCacheParametersResult.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[N]: missing (expected {...}, got nothing)` plus a long run of `$...Parameters.Parameter[N]` keys in divergence_key.

Cause 1 - #task#1 (affected_count 3: task#1, task#2, task#3): CacheNodeTypeSpecificParameter[0] missing, expected {AllowedValues '1-100000', MinimumEngineVersion '1.4.5', CacheNodeTypeSpecificValues: [cache.m4.large -> '6573', cache.m4.xlarge -> '14618', cache.m5.24xlarge -> '321865', cache.r4.16xlarge -> '416776', ...]}; divergence_key also lists CacheNodeTypeSpecificParameter[1] and Parameters.Parameter[0..29].
Cause 2 - #task#4 (affected_count 1): CacheNodeTypeSpecificParameter[0] missing, expected {AllowedValues '0-', MinimumEngineVersion '2.6.13', values cache.m5.large -> '685454275', cache.m5.24xlarge -> '33750056284', cache.r4.16xlarge -> '43702157312', ...}; also CacheNodeTypeSpecificParameter[1..2] and Parameters.Parameter[0..29].
Cause 3 - #task#5 (affected_count 1): same shape, MinimumEngineVersion '2.8.6'; CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[0..34].
Cause 4 - #task#6 (affected_count 2: task#6, task#7): MinimumEngineVersion '3.2.4'; CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[0], [10], [13..16], [21..37].
Cause 5 - #task#8 (affected_count 2: task#8, task#9): MinimumEngineVersion '4.0.9'; CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[2], [4..7], [20..23], [34..51].
Cause 6 - #task#10 (affected_count 2: task#10, task#11): MinimumEngineVersion '5.0.0'; CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[7], [19], [21..24], [32], [36..38], [40..56].
Cause 7 - #task#12 (affected_count 2: task#12, task#13): MinimumEngineVersion '6.0.5', value table includes cache.c7gn.large -> '331786224' and cache.caspianr1g.8xlarge -> '11360986522'; CacheNodeTypeSpecificParameter[0..2] missing; Parameters.Parameter[1], [9], [10], [25..27], [32], [40..42], [44..61].
Cause 8 - #task#14 (affected_count 4: task#14..task#17): MinimumEngineVersion '7.0.0'; CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[42..44], [46..61].
Cause 9 - #task#18 (affected_count 2: task#18, task#19): MinimumEngineVersion '8.0.0', value table extended with cache.c8gn.* (cache.c8gn.large -> '331786224'); CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[26..29], [31..34], [43..64].
Cause 10 - #task#20 (affected_count 2: task#20, task#21): MinimumEngineVersion '9.0.0', value table extended with cache.i8ge.48xlarge -> '162942628659'; CacheNodeTypeSpecificParameter[0..3] missing; Parameters.Parameter[3], [23], [27..34], [43..65].

Expected vs actual, summarised: EXPECTED a non-empty CacheNodeTypeSpecificParameters list carrying the family's per-node-type value table, and a Parameters list matching AWS's published catalog for that family. ACTUAL an empty CacheNodeTypeSpecificParameters list (every expected entry reports `missing`) and a Parameters list of emulator-authored entries. The engine versions, node-type names and byte counts quoted are the recorded catalog's values and fill the template; the requirement is that the served catalog is AWS's published data for the requested family, not that these particular numbers appear.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. All ten causes live in fixture elasticache-catalog-describe-cache-parameters. Each step calls DescribeCacheParameters against the default cache parameter group of one engine family and compares the full 200 response.
3. Cause 1: step task#1. Cause 2: task#4. Cause 3: task#5. Cause 4: task#6. Cause 5: task#8. Cause 6: task#10. Cause 7: task#12. Cause 8: task#14. Cause 9: task#18. Cause 10: task#20.
4. For each: assert that DescribeCacheParametersResult.CacheNodeTypeSpecificParameters is NON-EMPTY and that each CacheNodeTypeSpecificParameter carries that family's MinimumEngineVersion, AllowedValues and a CacheNodeTypeSpecificValues entry per supported cache node type - today the list is empty and every expected index reports `missing`.
5. For each: compare DescribeCacheParametersResult.Parameters[*].ParameterName / Description / DataType / AllowedValues / IsModifiable / MinimumEngineVersion / ParameterValue index by index against AWS's published catalog for that family - today the entries are paraphrased, shifted and in places a different parameter.
6. A fix must close all ten: re-replay every step listed in 3 (they are carried as this issue's trace_ids) before submitting.

## Resolution

The premise that `CacheNodeTypeSpecificParameters` is served EMPTY no longer holds: every family
already reports the node-type-scoped rows the issue's own counts expect (two for the Memcached
family, three for the Redis OSS 2.6 through 6.0.5 lines, four for the 7.0.0 and the Valkey lines),
each with the family's `MinimumEngineVersion`, the published `AllowedValues` and one
`CacheNodeTypeSpecificValue` per cache node type the line runs — that part was fixed by the earlier
issues this one lists as resolved.

Fixed here, in the one per-family catalog both parameter reads project
(`src/state/parameters.rs`):

- The Redis OSS-compatible catalog published NO row at all for the command-rename setting, so every
  row that follows its place in the published order sat one ordinal early for every line from the
  release that introduced it onward — the tail divergence each of causes 5 to 10 reports. The row is
  published now, with the engine's own command surface as its `AllowedValues` and the command /
  new-name pairs it takes held to that set.
- The write-quorum COUNT row stated its condition in this crate's own wording ("A value of 0 means
  …") where the published row reads "Setting this to 0 means …"; the published sentence is
  transcribed now, under both of the spellings the replica rename gave the row.
- The node-type-scoped rows reported an interpolated capacity for the Graviton 8xlarge sizes (the M5
  family they are read against has no 8xlarge); they carry the published figure for that size now.

Declined residuals, so they are not lost:

- The recorded value tables additionally carry node types this service publishes none of —
  `cache.c7gn.*`, `cache.caspianr1g.*`, `cache.c8gn.*` and `cache.i8ge.*`. `CacheNodeType`'s own
  catalogue in this service's model (`CreateCacheClusterMessage$CacheNodeType`) names M7g, M6g, M5,
  M4, T4g, T3, T2, T1, M1, M3, C1, R7g, R6g, R5, R4, M2 and R3 and no others, so a value for one of
  those names would mean inventing a node-type family and a capacity per size to fit one recording.
  The element-level replay key therefore still reports a difference on that account.
- The per-row CONTENT of the plain `Parameters` list beyond the rows named above — the published
  description, value set and default of each remaining row, and the one row the Memcached family's
  recorded list carries that this crate has not identified — needs the published columns for those
  rows, which the replay withholds and the model states nothing about; writing them would be
  authoring the catalog this issue is about. Those keys are shared with
  `20261223T104954Z-elasticache-reference-catalogs-serve-invented-content-for-engine.md`, which is
  open and carries them.
