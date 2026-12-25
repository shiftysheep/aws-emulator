Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-engine-default-cluster-parameters
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-engine-default-cluster-parameters
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 35aa3fd0be7fbfbc289d47194b7acca90c250a05

# rds DescribeEngineDefaultClusterParameters serves an authored cluster-parameter catalog instead of AWS's published engine defaults

> _Note: this issue was identified against the code base at commit `35aa3fd0be7fbfbc289d47194b7acca90c250a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
rds answers DescribeEngineDefaultClusterParameters with 200, but the EngineDefaults.Parameters list it publishes is a hand-authored subset of the generic (instance-level) engine defaults rather than the cluster-level engine-default parameter catalog AWS publishes for the requested DBParameterGroupFamily. The Aurora-specific cluster parameters are absent, the row order does not match, several descriptions are re-worded, and the Source='system' rows are missing. This bundle carries ONE cause (Cause 1 of 1); it must be closed before the issue is submitted.

No open issue owns this cluster: the replay reports it with an empty owned_by and no stub block. The nearest neighbour is 20261224T085654Z-rds-published-read-only-catalogs-serve-emulator-authored.md, which bundles nine catalog causes including DescribeEngineDefaultParameters (the INSTANCE-level read, fixtures rds-catalog-describe-engine-default-parameters and rds-engine-default-parameters-filtered-pages-by-marker) but carries no key, trace or cause for DescribeEngineDefaultClusterParameters; 20261217T071425Z-docdb-catalog-reads-serve-stale-metadata-engine-default.md and the two neptune catalog issues are the same defect class in OTHER services and do not cover rds. Fixing the sibling read will not close this one unless the cluster-level catalog is fixed too.

Cause 1 of 1: DescribeEngineDefaultClusterParameters publishes the wrong parameter set for the requested DB parameter group family.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): DescribeEngineDefaultClusterParameters takes a required DBParameterGroupFamily plus Filters/MaxRecords/Marker and returns EngineDefaults { DBParameterGroupFamily, Marker, Parameters }, each Parameter carrying ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion and SupportedEngineModes; it is paginated over EngineDefaults.Parameters. The exact rows are recorded behavior only: the model names the members, not the values, so the recording is the requirement for which rows exist and in what order. The recording is AWS's published cluster-level engine-default list for the requested Aurora family, alphabetically ordered, and it carries (a) Aurora cluster-only parameters such as 'apg_ccm_enabled' ("Enable or disable cluster cache management for the cluster.", AllowedValues '0,1', ApplyType dynamic, DataType boolean, Source 'engine-default', IsModifiable 'true', SupportedEngineModes ['provisioned']), (b) write-forwarding parameters whose Source is 'system' and ApplyType 'static' (e.g. the row described "The max time to wait for establishing write forwarding connections to the primary before giving up", AllowedValues '1-2147483647', DataType integer), and (c) AWS's wording for every shared row, e.g. 'ansi_qualified_update_set_target' is described "Support table and schema qualifiers in UPDATE ... SET statements."
Emulator: serves a shorter, differently ordered list built from the generic instance-level parameter table. At the recorded index of 'apg_ccm_enabled' it emits 'autovacuum_analyze_scale_factor'; the Aurora cluster-only and write-forwarding rows are absent altogether; no row carries Source='system'; and where a parameter name does coincide the Description is emulator-authored ('ansi_qualified_update_set_target' is described "Allow the target of a SET clause in an UPDATE statement to be qualified with the table or alias name." instead of AWS's sentence). Roughly 130 Parameter positions of a single response diverge (the replay's divergence key lists Parameter[2]..Parameter[9] and Parameter[100]..Parameter[128] among them); status 200 in both cases, so nothing signals the substitution.
Why: this is the catalog a client reads to discover which CLUSTER-level parameters an Aurora family exposes, their defaults, their AllowedValues, their SupportedEngineModes, and whether they are modifiable or system-owned. A client that validates a ModifyDBClusterParameterGroup change against the engine defaults rejects valid Aurora parameters as unknown (apg_ccm_enabled, the write-forwarding settings) and cannot clamp a value to its allowed range; a console-like client renders the instance-level parameter inventory under a cluster parameter group; and a client reading Source to tell engine defaults from system-managed values is told nothing is system-managed.
Fix: the DescribeEngineDefaultClusterParameters handler / its catalog data in the rds service crate must serve AWS's published CLUSTER-level engine-default parameter list per DBParameterGroupFamily - its own catalog, not the instance-level DescribeEngineDefaultParameters table - with each row's AWS Description, Source ('engine-default' vs 'system'), ApplyType, DataType, AllowedValues, IsModifiable and SupportedEngineModes, and the Marker page cut taken over that list.
Traces: rds-catalog-describe-engine-default-cluster-parameters#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 151 fixtures replayed, 1545 steps total, 1321 passed, score 85.5%, 41 divergence clusters. This cluster: service=rds, operation=DescribeEngineDefaultClusterParameters, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty, affected_count 1 (rds-catalog-describe-engine-default-cluster-parameters#task#1).

Diverging paths reported (expected = recorded AWS response, got = emulator):
  $.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[2]: missing
    expected {'ParameterName': 'ansi_qualified_update_set_target', 'Description': 'Support table and schema qualifiers in UPDATE ... SET statements.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}
    got      {'ParameterName': 'ansi_qualified_update_set_target', 'Description': 'Allow the target of a SET clause in an UPDATE statement to be qualified with the table or alias name.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}
  ...Parameter[3]: missing
    expected {'ParameterName': 'apg_ccm_enabled', 'Description': 'Enable or disable cluster cache management for the cluster.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'AllowedValues': '0,1', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}
    got      {'ParameterName': 'autovacuum_analyze_scale_factor', 'ParameterValue': '0.1', 'Description': 'Number of tuple inserts, updates, or deletes prior to analyze as a fraction of reltuples.', 'Source': 'engine-default', 'ApplyType': 'dynamic', 'DataType': 'float', 'AllowedValues': '0-100', 'IsModifiable': 'true', 'SupportedEngineModes': {'member': 'provisioned'}}
  ...Parameter[4]: missing
    expected a Source='system', ApplyType='static', DataType='integer', AllowedValues='1-2147483647' row described 'The max time to wait for establishing write forwarding connections to the primary before giving up'
  (the cluster's divergence key enumerates roughly 130 Parameter positions in this one response, including Parameter[2]-Parameter[9] and Parameter[100]-Parameter[128].)

In the same run the instance-level DescribeEngineDefaultParameters clusters ARE owned (by 20261224T085654Z-rds-published-read-only-catalogs-serve-emulator-authored.md) and are deliberately excluded here; this cluster-level read is reported with owned_by empty.

Model grounding (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  - DescribeEngineDefaultClusterParameters: input { DBParameterGroupFamily (required), Filters, MaxRecords, Marker } -> output { EngineDefaults }, paginated (inputToken Marker, outputToken EngineDefaults.Marker, items EngineDefaults.Parameters, pageSize MaxRecords), no modeled errors.
  - EngineDefaults { DBParameterGroupFamily, Marker, Parameters: ParametersList }.
  - Parameter { ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ApplyMethod, SupportedEngineModes }.
  - The row set, row order and per-row values are recorded behavior only.

## Steps to Reproduce
1. git_clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay just fixture rds-catalog-describe-engine-default-cluster-parameters.
3. Step task#1 issues DescribeEngineDefaultClusterParameters for the recorded Aurora DBParameterGroupFamily.
4. Compare EngineDefaults.Parameters against the recording: the emulator's list starts from the generic instance-level parameters (autovacuum_analyze_scale_factor at the recorded index of apg_ccm_enabled), omits the Aurora cluster-only and write-forwarding rows, carries no Source='system' row, and re-words shared descriptions (ansi_qualified_update_set_target).
5. Observe the response is 200 in both the recording and the emulator, so only a row-by-row comparison exposes the substituted catalog; ~130 Parameter positions diverge.
