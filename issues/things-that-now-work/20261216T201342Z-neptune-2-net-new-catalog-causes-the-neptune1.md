Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune.reset-db-parameter-group-restores-engine-defaults-named-then-all neptune.serverless-cluster-capacity-above-platform-version-max-rejected
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune.reset-db-parameter-group-restores-engine-defaults-named-then-all|run#6|AssertionError|assert _TIMEOUT in defaults and _CACHE in defaults, (
Issue-Key: neptune.serverless-cluster-capacity-above-platform-version-max-rejected|run#3|AssertionError|assert len(defaults) == 1, f"expected one default platform version for neptune, got {defaults!r}"
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 6d4c35c43d6f71f4dc2645834fc26d3fd9836e27

# neptune: 2 net-new catalog causes — the neptune1.4 engine-default DB parameter listing carries a single parameter, and DescribeServerlessV2PlatformVersions serves an empty catalog with no default version

> _Note: this issue was identified against the code base at commit `6d4c35c43d6f71f4dc2645834fc26d3fd9836e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultParameters

## Description
Two reference catalogs the Neptune control plane publishes are (near-)empty in the emulator, so every scenario that reads them stalls at its first assertion. THIS ISSUE HAS 2 CAUSES.

Cause 1 of 2: DescribeEngineDefaultParameters for family neptune1.4 lists only one parameter.
AWS: Smithy DescribeEngineDefaultParameters (com.amazonaws.neptune#AmazonRDSv19) takes DBParameterGroupFamily (required) plus Filters/MaxRecords/Marker and returns EngineDefaults{DBParameterGroupFamily, Marker, Parameters: ParametersList}; each Parameter carries ParameterName, ParameterValue, AllowedValues, DataType, IsModifiable, ApplyType and Source. Recorded behavior: for family neptune1.4 the engine-default listing names the family's whole DB-instance parameter set — among them neptune_query_timeout AND neptune_result_cache — each with the engine's default ParameterValue, paged over Marker. Those defaults are what ResetDBParameterGroup restores: resetting one named parameter returns exactly that parameter to its engine default (Source back to 'engine-default') while another user value stays, and ResetAllParameters=true clears every user value.
Emulator: the paginated DescribeEngineDefaultParameters answer for neptune1.4 contains exactly one parameter, ['neptune_query_timeout']; neptune_result_cache (and the rest of the family) is absent, so no second parameter exists to set, and the named-vs-all reset semantics of ResetDBParameterGroup are untestable and unusable.
Why: a client cannot discover the tunables of a Neptune parameter group family, cannot tell what a reset will restore a parameter to, and any tooling that diffs a group against its engine defaults sees a one-row catalog. (A previous fix for the empty catalog is filed as 20261104T130124Z-neptune-describeenginedefaultparameters-serves-an-empty-engine-default-parameter.md — the catalog is no longer empty, but it is still a single row, so this is the remaining gap, not that issue.)
Fix: the Neptune crate's DB-instance parameter catalog (the family -> parameter table DescribeEngineDefaultParameters, DescribeDBParameters and the ResetDBParameterGroup/ModifyDBParameterGroup gates share) must carry the full neptune1.4 (and sibling family) parameter set with its engine-default values.
Traces: neptune.reset-db-parameter-group-restores-engine-defaults-named-then-all.

Cause 2 of 2: DescribeServerlessV2PlatformVersions returns no rows, so there is no default platform version.
AWS: Smithy DescribeServerlessV2PlatformVersions (com.amazonaws.neptune#AmazonRDSv19) takes ServerlessV2PlatformVersion, Engine, Filters, DefaultOnly, IncludeAll, MaxRecords, Marker and returns ServerlessV2PlatformVersions (paged by Marker); it declares no errors. Recorded behavior: a read with Engine='neptune', DefaultOnly=true returns exactly ONE entry — Engine 'neptune', IsDefault true, Status 'enabled', and a ServerlessV2FeaturesSupport block whose MinCapacity/MaxCapacity bound what ServerlessV2ScalingConfiguration a cluster on that version may use (a create at MaxCapacity is applied, one above it is refused), and a created serverless cluster reports that same ServerlessV2PlatformVersion.
Emulator: the call succeeds (HTTP 200) but ServerlessV2PlatformVersions is an empty list, with or without DefaultOnly — the emulator serves no serverless platform-version catalog at all.
Why: a client cannot discover which serverless platform version its clusters run on nor the NCU range that version supports, and the capacity ceiling that catalog defines is unenforceable: a request above the real maximum is accepted where AWS refuses it.
Fix: the Neptune crate's serverless platform-version catalog and the DescribeServerlessV2PlatformVersions handler — publish the engine's platform versions (exactly one default, Status 'enabled', with ServerlessV2FeaturesSupport min/max capacity), honour DefaultOnly/Engine/IncludeAll filtering, stamp ServerlessV2PlatformVersion onto created serverless clusters, and gate ServerlessV2ScalingConfiguration against that version's MaxCapacity.
Traces: neptune.serverless-cluster-capacity-above-platform-version-max-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1.

Cause 1 — check neptune.reset-db-parameter-group-restores-engine-defaults-named-then-all (verdict: mismatch):
  Call: DescribeEngineDefaultParameters(DBParameterGroupFamily='neptune1.4') over every page.
  Expected: EngineDefaults.Parameters naming at least neptune_query_timeout and neptune_result_cache (the family's full parameter set, each with its engine default value).
  Actual: AssertionError: engine defaults for neptune1.4 name ['neptune_query_timeout']
  The check's ResetDBParameterGroup assertions (named reset restores one default and leaves the other user value; ResetAllParameters clears both) were never reached.

Cause 2 — check neptune.serverless-cluster-capacity-above-platform-version-max-rejected (verdict: mismatch):
  Call: DescribeServerlessV2PlatformVersions(Engine='neptune', DefaultOnly=True), paged on Marker.
  Expected: exactly one entry with Engine 'neptune', IsDefault True, Status 'enabled' and ServerlessV2FeaturesSupport{MinCapacity, MaxCapacity} with 0 < Min < Max.
  Actual: AssertionError: expected one default platform version for neptune, got []
  The follow-on create at MaxCapacity / refusal above MaxCapacity were never reached.

## Steps to Reproduce
Cause 1:
1. Boot the emulator and point a botocore 'neptune' client at it.
2. Page DescribeEngineDefaultParameters(DBParameterGroupFamily='neptune1.4').
   Observed: one parameter, neptune_query_timeout. Expected: the family's full parameter set, including neptune_result_cache.
3. CreateDBParameterGroup(family='neptune1.4'), ModifyDBParameterGroup to set two of those parameters, then ResetDBParameterGroup with one named parameter and check only it returns to its engine default; then ResetAllParameters=true clears both.

Cause 2:
4. DescribeServerlessV2PlatformVersions(Engine='neptune', DefaultOnly=True).
   Observed: {'ServerlessV2PlatformVersions': []}. Expected: one entry, IsDefault true, Status 'enabled', with ServerlessV2FeaturesSupport min/max capacity.
5. CreateDBCluster(Engine='neptune', ServerlessV2ScalingConfiguration={MinCapacity: min, MaxCapacity: max}) must be accepted and report that ServerlessV2PlatformVersion; a MaxCapacity above the version's maximum must be refused.
Or replay the behavioral checks: neptune.reset-db-parameter-group-restores-engine-defaults-named-then-all, neptune.serverless-cluster-capacity-above-platform-version-max-rejected.
