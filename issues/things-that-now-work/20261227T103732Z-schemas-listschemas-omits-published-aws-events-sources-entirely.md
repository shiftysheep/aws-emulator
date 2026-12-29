Issue-Source: trace-sweep-divergence
Issue-Trace: schemas-catalog-list-schemas
Issue-Step: task#28
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: schemas-catalog-list-schemas
Issue-Shape-Id: com.amazonaws.schemas#schemas
Issue-Key: schemas|ListSchemas|2xx->2xx|$.Schemas[*]
Issue-Finder-Service: com.amazonaws.schemas#schemas
Issue-Trace-Services: com.amazonaws.schemas#schemas
Issue-Commit: d8a25437c1bbd1786390eb1615da9fc54aab5f6b

# schemas ListSchemas omits published aws.events sources entirely from catalog

> _Note: this issue was identified against the code base at commit `d8a25437c1bbd1786390eb1615da9fc54aab5f6b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSchemas

## Description
ListSchemas on the AWS-managed registry (GET /v1/registries/name/aws.events/schemas) returns 200 with a Schemas list whose membership is missing whole published event sources: for several paging windows the emulator returns NOTHING (the comparison reports 'got None' for every expected index), i.e. the seeded managed catalog has no rows at all for those sources. Six distinct paging windows are affected, each a separate missing source group. This is a data/state defect, not a protocol one -- status and envelope match.

Shared statement of the fault:
AWS: Smithy schemas model, ListSchemas (GET /v1/registries/name/{RegistryName}/schemas, paginated inputToken=NextToken/outputToken=NextToken/items=Schemas/pageSize=Limit) returns ListSchemasResponse.Schemas as a list of SchemaSummary {SchemaName, SchemaArn, LastModified (__timestampIso8601), VersionCount (__long), Tags (jsonName 'tags')}. The model does not enumerate catalog membership, so the requirement here is recorded behavior only: the recorded aws.events registry contains a SchemaSummary row for every published AWS event source, named '<source>@<DetailType-without-spaces>', and a page requested at a given NextToken offset returns the next Limit rows of that full, name-ordered catalog.
Emulator: those rows do not exist in its seeded catalog, so the requested window comes back empty/short for the affected sources.
Why: a client enumerating the registry (console schema browser, code-binding generators, 'aws schemas list-schemas' consumers) never sees these event sources, so it cannot resolve them with DescribeSchema/ExportSchema/GetCodeBindingSource and cannot generate bindings for them. Paging also ends early, so downstream pages are shifted for every later request.
Fix: the schemas service's seeded aws.events managed-catalog state that the ListSchemas handler reads -- the catalog must carry a row per published source/detail-type; the handler's page assembly then needs no change.

Cause 1 of 6: aws.arc-zonal-shift absent. Expected window opens with aws.arc-zonal-shift@AWSAPICallviaCloudTrail plus its AutoshiftCompleted / AutoshiftInProgress / FISExperimentAutoshift* rows; emulator returns None for all 19 compared indices. Fixture schemas-catalog-list-schemas, step task#28.
Cause 2 of 6: aws.asas absent. Expected window is the aws.asas delegation/deployment family (AccountsAdded, AccountsRemoved, DelegationAccepted ... MonitoringRoleInaccessible, RenewalAccepted); emulator returns None for all 16 compared indices. Fixture schemas-catalog-list-schemas, step task#30 (cluster also covers task#80, task#95, task#137).
Cause 3 of 6: aws.coda-access and aws.coda-capability absent. Expected window is their seven CloudTrail-family rows each; emulator returns None for all 40 compared indices. Fixture schemas-catalog-list-schemas, step task#45 (cluster also covers task#101).
Cause 4 of 6: aws.cti-connect absent. Expected aws.cti-connect@AWSAPICallviaCloudTrail; emulator returns None. Fixture schemas-catalog-list-schemas, step task#55 (cluster also covers task#70, task#75, task#96).
Cause 5 of 6: aws.emr absent. Expected the whole aws.emr family (EMRApplicationHealthStateChange, EMRAutoScalingPolicyStateChange, EMRClusterStateChange, EMRClusterUpgrade, EMRCompute*, EMRConfigurationError, EMRInstanceFleet*, ...); emulator returns None for all 25 compared indices. Fixture schemas-catalog-list-schemas, step task#89 (cluster also covers task#125).
Cause 6 of 6: aws.interconnect and aws.internetmonitor absent. Expected both CloudTrail-family groups; emulator returns None for all 17 compared indices. Fixture schemas-catalog-list-schemas, step task#117 (cluster also covers task#149, task#180, task#190).

## Evidence
Replay of fixture schemas-catalog-list-schemas against the emulator: expected_status 200, actual_status 200, verdict mismatch, divergence_key 'service=schemas|ListSchemas|status=200->200|keys=$.Schemas[...]'.

task#28: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.arc-zonal-shift@AWSAPICallviaCloudTrail', 'LastModified': '2026-12-12T14:06:26Z', 'VersionCount': 2, 'tags': {}}, got None)" ... through $.Schemas[11] and beyond, every index 'got None'.
task#30: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.asas@AccountsAdded', ...}, got None)" ... $.Schemas[12] 'aws.asas@RenewalAccepted' likewise None (affected_count 4).
task#45: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.coda-access@AWSAPICallviaCloudTrail', ...}, got None)" ... through 'aws.coda-capability@...' (affected_count 2).
task#55: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.cti-connect@AWSAPICallviaCloudTrail', 'LastModified': '2026-12-05T12:54:30Z', 'VersionCount': 1, 'tags': {}}, got None)" (affected_count 4).
task#89: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.emr@EMRApplicationHealthStateChange', ...}, got None)" ... 'aws.emr@EMRInstanceFleetStateChange' VersionCount 2, all None (affected_count 2).
task#117: "$.Schemas[0]: missing (expected {'SchemaName': 'aws.interconnect@AWSAPICallviaCloudTrail', ...}, got None)" ... 'aws.internetmonitor@AWSAPICallviaCloudTrail' VersionCount 2, all None (affected_count 4).

Expected vs actual, generally: AWS returns a SchemaSummary row for each published source/detail-type pair in the requested page window; the emulator returns no row for these sources at any offset.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay wire fixture schemas-catalog-list-schemas (the aws.events catalog pagination walk) and inspect steps task#28, task#30, task#45, task#55, task#89, task#117 -- each is a GET /v1/registries/name/aws.events/schemas?limit=...&nextToken=... .
3. Compare response $.Schemas against the recorded page: the emulator's list contains no entry for aws.arc-zonal-shift, aws.asas, aws.coda-access, aws.coda-capability, aws.cti-connect, aws.emr, aws.interconnect or aws.internetmonitor at any offset, while every recorded page carries them.
4. Equivalently: walk every page to exhaustion and grep the collected SchemaName set for those source prefixes -- zero hits.
