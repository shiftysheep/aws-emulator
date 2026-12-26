Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-engine-default-cluster-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-engine-default-cluster-parameters
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 676163814462287201c06122e3ca2bde8861b6b4

# DescribeEngineDefaultClusterParameters omits default ParameterValue and whole parameters from the engine-default catalog

> _Note: this issue was identified against the code base at commit `676163814462287201c06122e3ca2bde8861b6b4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters

## Description
Cause 1 of 1: the engine-default cluster parameter catalog the emulator serves for a DB parameter group family is both incomplete and value-less, so EngineDefaults.Parameters diverges from the recorded AWS response from the first Aurora-specific parameter onward.

AWS: DescribeEngineDefaultClusterParameters takes a required DBParameterGroupFamily and returns EngineDefaults.Parameters, the family's complete default cluster parameter set (Smithy: DescribeEngineDefaultClusterParameters input DBParameterGroupFamily @required, output EngineDefaults; EngineDefaults.Parameters -> ParametersList of Parameter; paginated with Marker/MaxRecords). Each Parameter entry carries the parameter's default value in ParameterValue (Smithy: Parameter.ParameterValue -> PotentiallySensitiveParameterValue, "The value of the parameter") alongside ParameterName, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable and SupportedEngineModes. The recorded 200 response for this family shows, for example, apg_write_forward.connect_timeout with Source 'system' and ParameterValue '30' at list position [4], immediately followed by apg_write_forward.consistency_mode with ParameterValue 'session' at [5]. So the requirement is: every member of the default set the family defines is present, in the order AWS returns it, and each one that has a default carries that default in ParameterValue.

Emulator: for the same request it answers 200 but serves a different list. The apg_write_forward.connect_timeout entry it returns has every other member (ParameterName, Description, Source 'system', ApplyType 'static', DataType 'integer', AllowedValues '1-2147483647', IsModifiable 'true', SupportedEngineModes member 'provisioned') but NO ParameterValue member at all, and the apg_write_forward.consistency_mode parameter is absent from the list entirely - position [5] instead holds archive_timeout. Because an entry is missing, the whole tail of the list is shifted by one, and the replay reports every index from Parameters.Parameter[4] through Parameter[128] as diverging in one cluster.

Why: a client that reads the engine defaults for a family to seed or validate a cluster parameter group sees no default value for parameters that have one (ParameterValue absent rather than the documented default), and sees parameters that exist on AWS - the apg_write_forward.* write-forwarding family among them - as not existing for that family at all. Any client that indexes or diffs the returned list against AWS's also mismatches wholesale because of the one-entry shift.

Fix: the rds DescribeEngineDefaultClusterParameters handler and the engine-default cluster-parameter catalog it reads - the catalog must contain the family's full parameter set in AWS's order, and the serializer must emit ParameterValue for every parameter that carries a default.

Traces: rds-catalog-describe-engine-default-cluster-parameters#task#1 (the only step in this cluster). No open issue claims this step - it is reported with an empty owned_by - and the related open rds catalog issue 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md covers DescribeDBEngineVersions only, not the engine-default parameter catalog.

## Evidence
Fixture rds-catalog-describe-engine-default-cluster-parameters, step task#1, DescribeEngineDefaultClusterParameters, expected 200 / actual 200, body mismatch:
- $...EngineDefaults.Parameters.Parameter[4]: expected {ParameterName: 'apg_write_forward.connect_timeout', ParameterValue: '30', Source: 'system', ApplyType: 'static', DataType: 'integer', AllowedValues: '1-2147483647', IsModifiable: 'true', SupportedEngineModes: {member: 'provisioned'}, Description: 'The max time to wait for establishing write forwarding connections to the primary before giving up'}; got the same parameter WITHOUT the ParameterValue member.
- $...EngineDefaults.Parameters.Parameter[5]: expected {ParameterName: 'apg_write_forward.consistency_mode', ParameterValue: 'session', AllowedValues: 'off,eventual,session,global', ApplyType: 'static', DataType: 'string', Source: 'system', IsModifiable: 'true', SupportedEngineModes: {member: 'provisioned'}}; got {ParameterName: 'archive_timeout', ParameterValue: '60', ...} - i.e. the consistency_mode parameter is missing and the list is shifted.
- The same cluster lists diverging keys Parameters.Parameter[4] .. Parameter[128], the consequence of the missing entry.
Fixed text of the requirement: member names and the parameter names themselves (apg_write_forward.connect_timeout, apg_write_forward.consistency_mode); the values shown (30, session, the descriptions, allowed-value ranges) are the family's documented defaults as recorded, not per-run values.

## Steps to Reproduce
1. Boot the emulator and replay fixture rds-catalog-describe-engine-default-cluster-parameters.
2. At step task#1 the client calls DescribeEngineDefaultClusterParameters for the recorded DBParameterGroupFamily.
3. Compare EngineDefaults.Parameters against the recorded response: the apg_write_forward.connect_timeout entry has no ParameterValue, apg_write_forward.consistency_mode is absent, and every subsequent list index is shifted by one.
