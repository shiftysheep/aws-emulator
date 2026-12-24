Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-catalog-describe-engine-default-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-catalog-describe-engine-default-parameters elasticache-cache-parameter-group-workflow elasticache-catalog-describe-reserved-cache-nodes-offerings elasticache-catalog-describe-service-updates
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[*]
Issue-Key: elasticache|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].AllowedValues
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].DataType
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].Description
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].IsModifiable
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].MinimumEngineVersion
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterName
Issue-Key: elasticache|DescribeCacheParameters|2xx->2xx|$.DescribeCacheParametersResponse.DescribeCacheParametersResult.Parameters.Parameter[*].ParameterValue
Issue-Key: elasticache|DescribeReservedCacheNodesOfferings|2xx->2xx|$.DescribeReservedCacheNodesOfferingsResponse.DescribeReservedCacheNodesOfferingsResult.ReservedCacheNodesOfferings.ReservedCacheNodesOffering[*]
Issue-Key: elasticache|DescribeServiceUpdates|2xx->2xx|$.DescribeServiceUpdatesResponse.DescribeServiceUpdatesResult.ServiceUpdates.ServiceUpdate[*]
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 942b98dfc0f40e999d61621659ed6f0246a1311c

# elasticache: static reference catalogs are invented rather than AWS's published data

> _Note: this issue was identified against the code base at commit `942b98dfc0f40e999d61621659ed6f0246a1311c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultParameters

## Description
This bundle carries 4 causes that share ONE root fault: the emulator ships hand-written stand-ins for ElastiCache's static reference catalogs (engine default parameters, per-parameter-group parameters, reserved-node offerings, service updates) instead of AWS's published catalog data. The structures are right; the CONTENT is a paraphrase or an invention — parameter names, descriptions, data types and allowed-value ranges are rewritten in the emulator author's own words, whole parameter families are absent, and offering/service-update records are synthesised with different identities and attribute combinations. For all four causes the Smithy model constrains only the shape, not the catalog content, so this is recorded behavior only: AWS's catalog is the requirement and the recorded response is the reference.

Cause 1 of 4: DescribeEngineDefaultParameters serves a different engine-default catalog.
  AWS: $.DescribeEngineDefaultParametersResponse...EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[] is populated — a per-cache-node-type value table (maxmemory-style parameters with one CacheNodeTypeSpecificValue per cache node type, each carrying AllowedValues and MinimumEngineVersion) — and EngineDefaults.Parameters.Parameter[] carries AWS's parameter names, descriptions, DataTypes and AllowedValues verbatim.
  Emulator: CacheNodeTypeSpecificParameters is empty (the first expected entry reports `missing`), and a long run of Parameters entries (indices 42-61 in the recorded response) diverge.
  Why: a client that enumerates engine defaults to render or diff a parameter group sees no node-type-specific parameters at all and a parameter list whose descriptions, data types and allowed ranges do not match AWS, so validation built on AllowedValues/DataType is wrong.
  Fix: the engine-default parameter catalog (the static reference data behind DescribeEngineDefaultParameters).
  Traces: elasticache-catalog-describe-engine-default-parameters#task#1.

Cause 2 of 4: DescribeCacheParameters on a user-created parameter group serves paraphrased / mis-assigned parameters.
  AWS: each Parameters.Parameter entry carries AWS's own ParameterName, Description, DataType, AllowedValues and ParameterValue; e.g. the parameter at the recorded position is `proto-max-bulk-len`, DataType `integer`, AllowedValues `1048576-536870912`, Description `Max size of a single element request`.
  Emulator: at that position it serves a different parameter entirely (`propagation-error-behavior`, DataType `string`, AllowedValues `ignore,panic`), and neighbouring entries carry rewritten descriptions ("How long, in seconds, a replica may lag before it stops counting towards min-replicas-to-write." in place of AWS's "The maximum amount of replica lag in seconds beyond which the master would stop taking writes...") and shortened AllowedValues (`1-64` in place of AWS's `1-`).
  Why: the parameter list is both reordered and re-populated, so a client that looks a parameter up by index, or that validates a ModifyCacheParameterGroup value against AllowedValues/DataType, gets the wrong answer; descriptions shown to operators are not AWS's.
  Fix: the cache-parameter-group parameter catalog behind DescribeCacheParameters.
  Traces: elasticache-cache-parameter-group-workflow#task#5 (cluster also covers #task#7). Related but not covering: open issue 20261216T022932Z-elasticache-describecacheparameters-omits-cachenodetypespecificparameters-and-serves-engine-defaults.md owns the catalog clusters on fixture elasticache-catalog-describe-cache-parameters; the replay reports this cluster with an empty owned_by.

Cause 3 of 4: DescribeReservedCacheNodesOfferings serves synthesised offerings.
  AWS: each ReservedCacheNodesOffering carries AWS's catalog identity and a consistent pricing combination — a 'No Upfront' offering has FixedPrice '0.0' with a non-zero hourly RecurringCharge, an 'All Upfront' offering has a non-zero FixedPrice with RecurringChargeAmount '0.0', and decimal money fields are rendered with a decimal point.
  Emulator: emits offerings with different ReservedCacheNodesOfferingIds and the offering types/prices paired the other way round (the first offering comes back 'All Upfront' with FixedPrice '1261.44' where AWS has 'No Upfront' with FixedPrice '0.0' and RecurringChargeAmount '0.141'), and renders money as bare integers ('0' rather than '0.0').
  Why: a client pricing a reservation reads the wrong offering type for a given id and the wrong fixed/recurring split; a client parsing the decimal fields sees a different numeric rendering.
  Fix: the reserved-cache-node offerings catalog behind DescribeReservedCacheNodesOfferings (content and money formatting).
  Traces: elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (cluster also covers #task#2, #task#3).

Cause 4 of 4: DescribeServiceUpdates serves an invented service-update list.
  AWS: the ServiceUpdates list is AWS's published update catalog — current `available` engine/security updates (ServiceUpdateName like `elasticache-<month>-patch-update-<yyyymm>`, Engine 'valkey, redis', EngineVersion ranges such as 'redis 4.x and onwards', ServiceUpdateStatus 'available', ServiceUpdateSeverity, release/end/recommended-apply-by dates, AutoUpdateAfterRecommendedApplyByDate, EstimatedUpdateTime 'NN minutes per node'), many tens of entries.
  Emulator: serves its own short list of fabricated updates (e.g. a memcached 'expired' security update with ServiceUpdateName 'elasticache-memcached-security-update-001' and an EstimatedUpdateTime of '15 minutes'), so every index of the recorded list diverges.
  Why: a client that lists service updates to decide what to apply, or that filters on ServiceUpdateStatus 'available', sees updates that do not exist and misses every real one.
  Fix: the service-update catalog behind DescribeServiceUpdates.
  Traces: elasticache-catalog-describe-service-updates#task#1.

## Evidence
Four mismatch clusters from simparity-wire-aws-v1, all status 200->200:

Cause 1 — elasticache-catalog-describe-engine-default-parameters#task#1 (DescribeEngineDefaultParameters): $...EngineDefaults.CacheNodeTypeSpecificParameters.CacheNodeTypeSpecificParameter[0]: missing (expected a maxmemory-style entry with AllowedValues '0-', MinimumEngineVersion '7.0.0' and a CacheNodeTypeSpecificValue per cache node type, got nothing); divergence_key also lists CacheNodeTypeSpecificParameter[1..3] and EngineDefaults.Parameters.Parameter[42..61].
Cause 2 — elasticache-cache-parameter-group-workflow#task#5 (DescribeCacheParameters), affected_count 2: Parameter[46].ParameterName expected 'proto-max-bulk-len', got 'propagation-error-behavior'; Parameter[46].DataType expected 'integer', got 'string'; Parameter[46].AllowedValues expected '1048576-536870912', got 'ignore,panic'; Parameter[46].ParameterValue expected '536870912', got 'ignore'; Parameter[42].AllowedValues expected '1-', got '1-64'; Parameter[43].Description expected 'The maximum amount of replica lag in seconds beyond which the master would stop taking writes. A value of 0 means the master always takes writes.', got 'How long, in seconds, a replica may lag before it stops counting towards min-replicas-to-write.'; Parameter[44].Description expected 'The minimum number of replicas that must be present with lag no greater than min-replicas-max-lag for master to take writes...', got 'How many connected replicas the primary needs before it accepts writes.' (and ~50 further keys through Parameter[61]).
Cause 3 — elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 (DescribeReservedCacheNodesOfferings), affected_count 3: ReservedCacheNodesOffering[0] expected {OfferingType 'No Upfront', FixedPrice '0.0', UsagePrice '0.0', RecurringChargeAmount '0.141', ReservedCacheNodesOfferingId '27302640-2dbe-415a-9cd7-f437b57f0ee4'}, got {OfferingType 'All Upfront', FixedPrice '1261.44', UsagePrice '0', RecurringChargeAmount '0', ReservedCacheNodesOfferingId 'c02f16fe-6ebd-b685-7d85-ccce1b894c88'}; [1] expected 'All Upfront'/FixedPrice '1146.0'/RecurringChargeAmount '0.0', got 'No Upfront'/FixedPrice '0'/RecurringChargeAmount '0.18'; [2..5] likewise.
Cause 4 — elasticache-catalog-describe-service-updates#task#1 (DescribeServiceUpdates): ServiceUpdate[0] expected {ServiceUpdateName 'elasticache-dec-patch-update-202612', Engine 'valkey, redis', EngineVersion 'redis 4.x and onwards', ServiceUpdateStatus 'available', ServiceUpdateType 'engine-update', ServiceUpdateSeverity 'important', EstimatedUpdateTime '30 minutes per node'}, got {ServiceUpdateName 'elasticache-memcached-security-update-001', Engine 'memcached', EngineVersion '1.6.22', ServiceUpdateStatus 'expired', ServiceUpdateType 'security-update', ServiceUpdateSeverity 'critical', EstimatedUpdateTime '15 minutes'}; divergence_key lists ServiceUpdate[0..77].

The specific offering UUIDs and update names above are the recorded catalog's values; the requirement is that the emulator serves AWS's catalog content (names, descriptions, data types, allowed-value ranges, consistent offering pricing, real available updates) rather than invented substitutes.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: fixture elasticache-catalog-describe-engine-default-parameters, step task#1 — call DescribeEngineDefaultParameters for the engine's default parameter group family; EngineDefaults.CacheNodeTypeSpecificParameters is empty and Parameters entries 42-61 differ from AWS.
3. Cause 2: elasticache-cache-parameter-group-workflow#task#5 — create a cache parameter group and call DescribeCacheParameters on it; compare ParameterName/Description/DataType/AllowedValues/ParameterValue at each index against AWS.
4. Cause 3: elasticache-catalog-describe-reserved-cache-nodes-offerings#task#1 — call DescribeReservedCacheNodesOfferings and compare OfferingType/FixedPrice/RecurringCharges pairing and money formatting.
5. Cause 4: elasticache-catalog-describe-service-updates#task#1 — call DescribeServiceUpdates and compare the returned update list against AWS's published catalog.
