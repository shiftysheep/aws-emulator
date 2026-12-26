Issue-Source: trace-sweep-divergence
Issue-Trace: docdb-catalog-describe-engine-default-cluster-parameters
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: docdb-catalog-describe-engine-default-cluster-parameters docdb-catalog-describe-event-categories
Issue-Shape-Id: com.amazonaws.docdb#AmazonRDSv19
Issue-Key: docdb|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: docdb|DescribeEventCategories|2xx->2xx|$.DescribeEventCategoriesResponse.DescribeEventCategoriesResult.EventCategoriesMapList.EventCategoriesMap[*]
Issue-Finder-Service: com.amazonaws.docdb#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# DocDB catalog reads serve stale metadata: engine-default cluster parameters and event-category map diverge from AWS

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultClusterParameters, DescribeEventCategories

## Description
TWO net-new wire divergences in the docdb (com.amazonaws.docdb#AmazonRDSv19, awsQuery) control plane, one shared fault: the service's read-only metadata catalogs are hard-coded in the emulator from a stale/invented snapshot rather than from what DocumentDB actually serves, so a 200 comes back with a well-formed envelope carrying the wrong catalog content. BOTH causes must be closed before this issue is submitted.

=== Cause 1 of 2: DescribeEngineDefaultClusterParameters serves engine-default parameters whose Source, DataType, AllowedValues and Description all differ from AWS's (fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1) ===
AWS: Smithy (services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json) models DescribeEngineDefaultClusterParameters with input DescribeEngineDefaultClusterParametersMessage{DBParameterGroupFamily (required), Filters, MaxRecords, Marker} and output DescribeEngineDefaultClusterParametersResult{EngineDefaults}; EngineDefaults is documented as 'Contains the result of a successful invocation of the DescribeEngineDefaultClusterParameters operation' with {DBParameterGroupFamily, Marker, Parameters: ParametersList}. Parameter members carry the documented meanings: Source 'Indicates the source of the parameter value', DataType 'Specifies the valid data type for the parameter', AllowedValues 'Specifies the valid range of values for the parameter', Description 'Provides a description of the parameter', MinimumEngineVersion 'The earliest engine version to which the parameter can apply'. No modeled errors. The CONTENT of the engine-default catalog is recorded behavior only: for the docdb8.0 family AWS returns each cluster parameter with Source 'system' (the engine defaults as shipped by the service, not a group-level override), a DataType that matches the parameter's actual value domain, the full AllowedValues domain, and the service's own Description wording. The recording shows, e.g., audit_logs = {Source 'system', DataType 'list', AllowedValues 'enabled,disabled,ddl,dml_read,dml_write,all,none', Description 'Enables auditing on cluster.', ApplyType 'dynamic', ParameterValue 'disabled', IsModifiable 'true', MinimumEngineVersion '8.0.0', SupportedEngineModes {member 'provisioned'}} and change_stream_log_retention_duration = {Source 'system', DataType 'integer', AllowedValues '3600-604800', Description 'Duration of time in seconds that the change stream log is retained and can be consumed.'}. These are fixed service metadata, not per-run values.
Emulator: status 200, but replay reports EVERY entry the divergence key names — EngineDefaults.Parameters.Parameter[0] through Parameter[9] — as diverging. Three systematic faults are visible in the served records: (a) Source is the constant 'engine-default' on every parameter where AWS says 'system'; (b) DataType misclassifies list-valued parameters as 'string' (audit_logs served DataType 'string', AWS 'list'); (c) AllowedValues is a different domain or a differently-ordered domain (audit_logs served 'enabled,disabled,all,ddl,dml_read,dml_write' vs AWS 'enabled,disabled,ddl,dml_read,dml_write,all,none' — note the emulator omits 'none' entirely; change_stream_log_retention_duration served '3600-86400' vs AWS '3600-604800', i.e. a maximum one seventh of the real one); and (d) Description text is paraphrased rather than AWS's wording ('Duration of time in seconds change stream log is retained and can be consumed.' vs AWS's 'Duration of time in seconds that the change stream log is retained and can be consumed.').
Why: a client that validates a ModifyDBClusterParameterGroup value against the advertised AllowedValues before sending it rejects values AWS accepts (audit_logs 'none', any change_stream_log_retention_duration above 86400) and so cannot configure a cluster the way the real service allows. A client that parses a parameter by its advertised DataType parses a comma-separated list as a scalar string. And because Source is reported as 'engine-default' rather than 'system', a tool that diffs a user parameter group against the engine defaults to show which parameters were overridden classifies every parameter wrongly.
Fix: the DescribeEngineDefaultClusterParameters handler and the static engine-default parameter catalog it reads in the docdb service crate's state — the catalog's per-parameter Source, DataType, AllowedValues and Description must match what the service publishes for the requested DBParameterGroupFamily (and the handler must keep honouring Filters and Marker/MaxRecords pagination).

=== Cause 2 of 2: DescribeEventCategories omits three source types from the event-category map (fixture docdb-catalog-describe-event-categories, step task#1) ===
AWS: Smithy models DescribeEventCategories with input DescribeEventCategoriesMessage{SourceType, Filters} and output EventCategoriesMessage{EventCategoriesMapList}; EventCategoriesMap is documented as 'An event source type, accompanied by one or more event category names' with {SourceType 'The source type that the returned categories belong to', EventCategories 'The event categories for the specified source type'}. No modeled errors. The map's membership is recorded behavior only: an unfiltered call enumerates EVERY source type the service can emit events for, and the recording carries fourteen EventCategoriesMap entries — including SourceType 'db-cluster-group' with EventCategories {notification, failure, backup}, SourceType 'integration-s3tables' with {creation, deletion, failure, notification}, and SourceType 'db-cluster-group-snapshot' with {backup, failure}.
Emulator: status 200 with an EventCategoriesMapList that stops short of the full set — replay reports EventCategoriesMap[11], [12] and [13] as 'missing (… got None)', i.e. the list simply ends after index 10, so the three source types above are absent. The entries that are served match; the catalog is truncated, not corrupted.
Why: a client that enumerates DescribeEventCategories to build the SourceType/EventCategories choices for CreateEventSubscription cannot subscribe to events on cluster parameter groups, cluster-parameter-group snapshots or S3-tables integrations at all — those source types appear not to exist. Validation layers that check a requested SourceType against the advertised map reject a SourceType AWS accepts.
Fix: the DescribeEventCategories handler and the static event-category map in the docdb service crate's state — the map must enumerate the full set of source types with their category lists, and the handler must keep filtering it by the SourceType/Filters input.

Related: open issue 20261211T013425Z-docdb-2xx-payloads-omit-the-engine-version-catalog.md reports the SAME class of fault (a 200 whose payload omits service metadata) for DescribeDBEngineVersions, and carries replay keys only for that operation plus DeleteDBCluster; neither of the two steps above is named by any open issue, so they are filed here.

Traces: docdb-catalog-describe-engine-default-cluster-parameters#task#1 (cause 1); docdb-catalog-describe-event-categories#task#1 (cause 2).

## Evidence
Cause 1 — fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1, DescribeEngineDefaultClusterParameters, expected status 200 / actual 200. Divergence key: service=docdb|DescribeEngineDefaultClusterParameters|status=200->200|keys=$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[0] .. Parameter[9].
  Expected (AWS, recorded) Parameter[0]: {ParameterName 'audit_logs', ParameterValue 'disabled', Description 'Enables auditing on cluster.', Source 'system', ApplyType 'dynamic', DataType 'list', AllowedValues 'enabled,disabled,ddl,dml_read,dml_write,all,none', IsModifiable 'true', MinimumEngineVersion '8.0.0', SupportedEngineModes {member 'provisioned'}}.
  Actual (emulator)  Parameter[0]: {ParameterName 'audit_logs', ParameterValue 'disabled', Description 'Enables auditing on cluster.', Source 'engine-default', ApplyType 'dynamic', DataType 'string', AllowedValues 'enabled,disabled,all,ddl,dml_read,dml_write', IsModifiable 'true', MinimumEngineVersion '8.0.0', SupportedEngineModes {member 'provisioned'}}  ->  Source wrong ('engine-default' vs 'system'), DataType wrong ('string' vs 'list'), AllowedValues wrong (reordered AND missing 'none').
  Expected Parameter[1]: {ParameterName 'change_stream_log_retention_duration', ParameterValue '10800', Description 'Duration of time in seconds that the change stream log is retained and can be consumed.', Source 'system', ApplyType 'dynamic', DataType 'integer', AllowedValues '3600-604800', IsModifiable 'true', MinimumEngineVersion '8.0.0', SupportedEngineModes {member 'provisioned'}}.
  Actual   Parameter[1]: same name/value but Description 'Duration of time in seconds change stream log is retained and can be consumed.', Source 'engine-default', AllowedValues '3600-86400'  ->  Description reworded, Source wrong, AllowedValues upper bound 86400 instead of 604800.
  The same Source='engine-default' substitution is reported across all ten entries the divergence key names.
  Which parts are fixed text vs values: ParameterName, Source, ApplyType, DataType, AllowedValues and Description are FIXED service metadata for a given DBParameterGroupFamily (here docdb8.0) — none of them is a per-run value; ParameterValue and MinimumEngineVersion are likewise catalog constants for the family. Only Marker (pagination) varies per call.

Cause 2 — fixture docdb-catalog-describe-event-categories, step task#1, DescribeEventCategories, expected status 200 / actual 200. Divergence key: service=docdb|DescribeEventCategories|status=200->200|keys=$...EventCategoriesMapList.EventCategoriesMap[11],[12],[13].
  Expected (AWS, recorded): EventCategoriesMap[11] = {SourceType 'db-cluster-group', EventCategories {EventCategory ['notification','failure','backup']}}; [12] = {SourceType 'integration-s3tables', EventCategories {EventCategory ['creation','deletion','failure','notification']}}; [13] = {SourceType 'db-cluster-group-snapshot', EventCategories {EventCategory ['backup','failure']}}.
  Actual (emulator): replay reports each of the three as 'missing (expected {...}, got None)' — the served EventCategoriesMapList contains only indices 0..10.
  SourceType tokens and their category names are fixed service metadata, not per-run values.

Model grounding (services/service-com-amazonaws-docdb-amazonrdsv19/smithy-model/com-amazonaws-docdb-amazonrdsv19.json): DescribeEngineDefaultClusterParameters -> input {DBParameterGroupFamily required, Filters, MaxRecords, Marker}, output DescribeEngineDefaultClusterParametersResult{EngineDefaults{DBParameterGroupFamily, Marker, Parameters: ParametersList}}, errors []; Parameter{ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, ApplyMethod} with the member docs quoted above. DescribeEventCategories -> input {SourceType, Filters}, output EventCategoriesMessage{EventCategoriesMapList}, errors []; EventCategoriesMap{SourceType, EventCategories: EventCategoriesList}. The model constrains the SHAPE only — the catalog membership and per-parameter metadata above are recorded behavior.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Cause 1 — replay fixture docdb-catalog-describe-engine-default-cluster-parameters, step task#1: call DescribeEngineDefaultClusterParameters with DBParameterGroupFamily='docdb8.0'. Read EngineDefaults.Parameters.Parameter[*]: every entry reports Source 'engine-default' (AWS: 'system'), audit_logs reports DataType 'string' (AWS: 'list') and AllowedValues 'enabled,disabled,all,ddl,dml_read,dml_write' (AWS: 'enabled,disabled,ddl,dml_read,dml_write,all,none'), and change_stream_log_retention_duration reports AllowedValues '3600-86400' (AWS: '3600-604800') with a reworded Description.
3. Cause 2 — replay fixture docdb-catalog-describe-event-categories, step task#1: call DescribeEventCategories with no SourceType filter. The response carries only eleven EventCategoriesMap entries; the source types 'db-cluster-group', 'integration-s3tables' and 'db-cluster-group-snapshot' are absent. Expected: fourteen entries including those three with the category lists given in the evidence.
4. Equivalently, replay the whole simparity-wire-aws-v1 corpus and read the docdb divergence clusters for DescribeEngineDefaultClusterParameters (Parameter[0..9]) and DescribeEventCategories (EventCategoriesMap[11..13]).

## Resolution

Cause 2 — closed. The shared event-category catalogue
(`services/common/src/rds_event_categories.rs`) enumerates the full set of source types, the
three this issue named among them, and the fixture replays clean.

Cause 1 — the four faults this report states are closed: a cluster parameter of this engine is
now reported under the source its published value comes from (`system`: every entry of the
catalogue bounds a facility the managed service runs around the engine), `audit_logs` publishes
`list` with the domain `enabled,disabled,ddl,dml_read,dml_write,all,none`, and
`change_stream_log_retention_duration` publishes `3600-604800` with the service's own sentence.
The recorded report for `docdb8.0` also carries entries from `Parameter[2]` onward that this
front door publishes no record of; their names and metadata are recorded behaviour this report
does not state and no source in this repository names, so the catalogue's MEMBERSHIP for that
family is still short and the replay key
`docdb|DescribeEngineDefaultClusterParameters|2xx->2xx|…Parameter[*]` still diverges there.
Publishing invented parameter names and domains to close the index would be worse than a short
catalogue; a later report naming those entries can extend
`service_common::rds_cluster_parameters::DOCDB_CLUSTER_PARAMETERS` (per-family narrowing already
exists, keyed on each entry's `minimum_engine_version`).
