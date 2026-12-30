Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-postgresql-pgaudit-log-session-classes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-postgresql-pgaudit-log-session-classes rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.AllowedValues
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.ApplyType
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.DataType
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.Description
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.IsModifiable
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.ParameterValue
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter[*]
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# rds DescribeDBParameters omits per-parameter metadata members (4 causes)

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBParameters

## Description
DescribeDBParameters answers 200 with Parameter entries that carry only the members the caller previously wrote (ParameterName, ParameterValue, Source, ApplyMethod). The engine-supplied metadata of each parameter is absent, so a parameter read back from a customer parameter group is not describable.

AWS (Smithy: com.amazonaws.rds#Parameter members AllowedValues 'Specifies the valid range of values for the parameter', ApplyType 'engine specific parameters type', DataType 'the valid data type for the parameter', Description 'Provides a description of the parameter', IsModifiable 'Indicates whether the parameter can be modified'; DescribeDBParameters output DBParameterGroupDetails.Parameters): every Parameter in the response carries the engine's metadata for that parameter name regardless of whether the caller set a value, taken from the parameter group family's parameter catalog. For the recorded postgres pgaudit parameters the metadata is a property of the parameter, not of the request: pgaudit.log -> DataType 'list', ApplyType 'dynamic', IsModifiable 'true', AllowedValues 'ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write', Description 'Specifies which classes of statements will be logged by session audit logging.'; pgaudit.log_catalog -> DataType 'boolean', AllowedValues '0,1'; pgaudit.log_level -> DataType 'string', AllowedValues 'debug5,debug4,debug3,debug2,debug1,info,notice,warning,log'.
Emulator: the Parameter elements contain ParameterName/ParameterValue/Source/ApplyMethod only; AllowedValues, ApplyType, DataType, Description and IsModifiable are missing from every element.
Why: a client that reads a parameter group to discover what a parameter accepts (console-style forms, drift detection, any tool that validates a value against AllowedValues before writing it) sees no type, no allowed set and no modifiability, so it cannot decide whether a write is legal and cannot render the group.
Fix: the DescribeDBParameters handler/serializer must project the engine parameter catalog's metadata onto each Parameter it returns, not just the stored override. (Related but distinct from the open issue 'rds published catalog reads serve emulator-authored reference data (9 causes)' / '20261228T154904Z-rds-describeenginedefaultclusterparameters-serves-an-emulator-authored-cluster-parameter.md', which covers the DescribeEngineDefault* catalogs; neither covers DescribeDBParameters' per-parameter metadata, and replay reports these clusters as unowned.)

Cause 1 of 4: after ModifyDBParameterGroup sets pgaudit.log, DescribeDBParameters returns the pgaudit.log row with AllowedValues/ApplyType/DataType/Description/IsModifiable all absent. Traces: rds-aurora-postgresql-pgaudit-log-session-classes#task#4 (cluster also covers task#6).

Cause 2 of 4: the same read after a list-subtraction write returns the row without metadata AND with the wrong ParameterValue — expected 'ddl,role,-misc', emulator holds 'ddl,schema' (the value a request AWS refuses left behind; the refusal itself is filed separately as the Modify*ParameterGroup allowed-values bundle). Traces: rds-aurora-postgresql-pgaudit-log-session-classes#task#8.

Cause 3 of 4: DescribeDBParameters over a group holding pgaudit.log_catalog and pgaudit.log_level returns both rows stripped to ParameterName/ParameterValue/Source/ApplyMethod, where AWS returns boolean/'0,1' and string/the debug5..log set plus each parameter's Description and IsModifiable. Traces: rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets#task#3.

Cause 4 of 4: the same read later in that fixture is likewise metadata-less, and additionally shows the stored values 'maybe' (pgaudit.log_catalog) and 'fatal' (pgaudit.log_level) that AWS never admits into the group. Traces: rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets#task#7.

## Evidence
Replay, 4 clusters, all status 200 == expected 200:
- $..Parameters.Parameter.AllowedValues: missing (expected 'ddl,function,misc,read,role,write,none,all,-ddl,-function,-misc,-read,-role,-write'), .ApplyType missing (expected 'dynamic'), .DataType missing (expected 'list'), .Description missing (expected 'Specifies which classes of statements will be logged by session audit logging.'), .IsModifiable missing (expected 'true')
- same five members missing plus .ParameterValue value_mismatch (expected 'ddl,role,-misc', got 'ddl,schema')
- Parameter[0] expected {'AllowedValues': '0,1', 'ApplyType': 'dynamic', 'DataType': 'boolean', 'Description': 'Specifies that session logging should be enabled in the case where all relations in a statement are in pg_catalog.', 'ApplyMethod': 'immediate', 'Source': 'user', 'ParameterName': 'pgaudit.log_catalog', 'IsModifiable': 'true', 'ParameterValue': '0'}, got {'ParameterName': 'pgaudit.log_catalog', 'ParameterValue': '0', 'Source': 'user', 'ApplyMethod': 'immediate'}; Parameter[1] likewise for pgaudit.log_level (expected AllowedValues 'debug5,debug4,debug3,debug2,debug1,info,notice,warning,log', DataType 'string')
- the same two rows later in the fixture, with stored values 'maybe' and 'fatal'

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateDBParameterGroup on a postgres family, ModifyDBParameterGroup setting pgaudit.log (or pgaudit.log_catalog / pgaudit.log_level).
3. DescribeDBParameters on that group with Source=user.
4. Each returned Parameter carries only ParameterName/ParameterValue/Source/ApplyMethod — no AllowedValues, ApplyType, DataType, Description or IsModifiable.
5. Re-replay rds-aurora-postgresql-pgaudit-log-session-classes (task#4, task#8) and rds-pgaudit-level-and-catalog-options-refuse-values-outside-their-sets (task#3, task#7).
