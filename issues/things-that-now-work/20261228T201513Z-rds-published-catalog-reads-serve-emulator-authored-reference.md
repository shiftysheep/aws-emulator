Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-db-major-engine-versions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-db-major-engine-versions rds-catalog-describe-engine-default-parameters rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-reserved-db-instances-offerings rds-catalog-describe-serverless-v2-platform-versions rds-option-group-mutation-envelopes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeServerlessV2PlatformVersions|2xx->2xx|$.DescribeServerlessV2PlatformVersionsResponse.DescribeServerlessV2PlatformVersionsResult.ServerlessV2PlatformVersions.member[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].Description
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].MinimumRequiredMinorEngineVersion
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].AllowedValues
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].ApplyType
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].DefaultValue
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].IsModifiable
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingDescription
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingName
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].RebootType
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: d2b3e499b4f677925c573bc0b4417951f9c2d6bf

# rds published catalog reads serve emulator-authored reference data (9 causes)

> _Note: this issue was identified against the code base at commit `d2b3e499b4f677925c573bc0b4417951f9c2d6bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBMajorEngineVersions

## Description
The RDS crate's read-only reference catalogs (major engine versions, engine-default parameters, orderable DB instance options, reserved-instance offerings, Serverless v2 platform versions and option-group options) are emulator-authored tables rather than the published AWS catalog. Every one of these operations answers HTTP 200 with a well-formed envelope, so nothing fails loudly; the ROWS inside diverge — members AWS always populates are absent, rows AWS publishes for one engine are absent or substituted with another engine's row, and per-row metadata (setting names, descriptions, allowed values, apply types, durations, prices) is emulator text. This issue bundles the 9 net-new divergence clusters this replay found for that fault, all on service rds. NINE causes must be closed. Two adjacent open issues cover DIFFERENT operations of the same family and do NOT cover any cause here: 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md (DescribeDBEngineVersions) and 20261228T154904Z-rds-describeenginedefaultclusterparameters-serves-an-emulator-authored-cluster-parameter.md (DescribeEngineDefaultClusterParameters). The resolved issue 20261115T081244Z-rds-describeenginedefaultparameters-serves-an-engine-default-catalog-whose.md is closed and therefore covers nothing.

Cause 1 of 9 — DescribeDBMajorEngineVersions serves a different major-version catalog. AWS: Smithy DBMajorEngineVersion has exactly Engine, MajorEngineVersion and SupportedEngineLifecycles (SupportedEngineLifecycleList); the recorded response pages the published catalog, so for aurora-mysql 8.4 SupportedEngineLifecycles is empty, while the aurora-postgresql major versions 11 and 12 each carry their open-source-rds-standard-support and open-source-rds-extended-support lifecycle windows. Emulator: the row at the same list position carries a fabricated two-entry SupportedEngineLifecycle list for aurora-mysql 8.4, and where the recording has aurora-postgresql 11/12 the emulator emits custom-sqlserver-se 16.00 — i.e. the engine set, its order and the per-row lifecycle data are all the emulator's own. Why: a client enumerating which engine/major-version pairs exist, or reading a major version's support windows to decide on an upgrade, is given engines AWS does not list at those positions and lifecycle windows AWS does not publish. Fix: the DescribeDBMajorEngineVersions handler's backing catalog data (the engine/major-version table and its SupportedEngineLifecycles rows). Traces: rds-catalog-describe-db-major-engine-versions#task#1.

Cause 2 of 9 — DescribeEngineDefaultParameters serves a different engine-default parameter set. AWS: recorded behavior only for the row contents; the recorded postgres engine-default page begins with allow_alter_system, application_name and archive_library (Source 'engine-default' or 'system', with the documented descriptions and AllowedValues). Emulator: the same page begins autovacuum, cursor_tuple_fraction, deadlock_timeout — a shorter, differently ordered set, so parameters AWS reports are absent entirely. Why: a client that reads engine defaults to decide whether a parameter is modifiable, or that diffs a customer parameter group against engine defaults, sees parameters that do not exist and misses the ones that do. Fix: the DescribeEngineDefaultParameters handler's engine-default parameter catalog (per DBParameterGroupFamily) and its paging order. Traces: rds-catalog-describe-engine-default-parameters#task#1.

Cause 3 of 9 — DescribeOrderableDBInstanceOptions omits most modeled members of each option (first cluster, 104 affected steps). AWS: Smithy OrderableDBInstanceOption models OutpostCapable, SupportsClusters, SupportsGlobalDatabases, SupportsHttpEndpoint, SupportsOptimizedReads/SupportsOptimizedWrites, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsAdditionalStorageVolumes, SupportsDedicatedLogVolume, RequiresCustomProcessorFeatures, SupportedActivityStreamModes and SupportedNetworkTypes alongside the engine/class/storage members; the recording populates all of them (e.g. SupportedNetworkTypes member list [IPV4, DUAL], SupportedActivityStreamModes as an empty list). Emulator: each option record stops after the storage/monitoring members, so the capability flags and the two list members are absent from the serialized option. Why: a client choosing an instance class by capability (Outposts, Multi-AZ clusters, dual-stack networking, Kerberos, optimized writes) finds the deciding member missing and treats the capability as unavailable. Fix: the DescribeOrderableDBInstanceOptions serializer plus the orderable-option catalog rows that must carry those members. Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (104 affected steps, incl. the same fixture's task#18..task#57).

Cause 4 of 9 — the same omission for the Outposts-capable classes (second cluster, 18 affected steps). AWS: for db.m7i.12xlarge mysql 8.4.9 the recorded option sets OutpostCapable true along with the rest of the flag set. Emulator: the option again carries only engine/class/storage/monitoring members, so OutpostCapable (and the rest) never reaches the client. Why: an Outposts-capable class is indistinguishable from a non-capable one. Fix: same component as cause 3. Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82 (18 affected, incl. rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge#task#61..#69).

Cause 5 of 9 — the same omission on io1/provisioned-IOPS options, which additionally drop the IOPS bounds (third cluster, 27 affected steps). AWS: Smithy models MinIopsPerDbInstance, MaxIopsPerDbInstance, MinIopsPerGib and MaxIopsPerGib; the recorded io1 option for db.m8a.12xlarge reports all four (plus SupportsDedicatedLogVolume true). Emulator: the io1 option carries SupportsIops true but none of the four IOPS bound members. Why: a client sizing provisioned IOPS has no bounds to validate against and cannot compute a legal Iops value, although the option advertises IOPS support. Fix: same component as cause 3, in the io1/gp3 branch of the catalog rows. Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91 (27 affected, incl. rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge#task#70..#76).

Cause 6 of 9 — DescribeReservedDBInstancesOfferings mints offering ids of a shape AWS never returns. AWS: Smithy ReservedDBInstancesOffering.ReservedDBInstancesOfferingId is a String; recorded behavior only for its shape — every recorded id is a canonical RFC 4122 version-4 UUID (third group begins '4', fourth group begins 8/9/a/b), e.g. the aurora-mysql db.r5.large Partial Upfront offering. The id VALUE is per-environment and is not itself a requirement; its SHAPE is what diverges. Emulator: ids such as '4a9ff21e-6a6d-5554-40ad-0d675d13bcba' and 'ecca10e5-d7ba-5d39-f6c7-e19a00be96b9' set a '5'/'f' version nibble and a non-RFC variant nibble, so they parse as UUIDs of no defined version. Why: a client that validates or round-trips the offering id as a v4 UUID before calling PurchaseReservedDBInstancesOffering rejects a value the emulator just handed it. Fix: the id minting in the reserved-offering catalog/state for this operation. Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1 (4 affected steps).

Cause 7 of 9 — DescribeReservedDBInstancesOfferings omits the 3-year offerings for an engine and substitutes a 1-year row. AWS: the recorded mariadb db.r5.large page lists a 94608000-second (3-year) All Upfront offering with FixedPrice 2287.0 at that position. Emulator: the row at that position is a 31536000-second (1-year) offering with FixedPrice 1132.0, so the 3-year term is missing from the catalog altogether (its id is likewise not v4-shaped). Why: a client comparing 1-year and 3-year reservations for an engine cannot see the 3-year term and prices the reservation wrongly. Fix: the reserved-offering catalog rows (term/price matrix per ProductDescription) behind this handler. Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3 (3 affected steps).

Cause 8 of 9 — DescribeServerlessV2PlatformVersions omits the docdb rows and reports neptune capacities in their place. AWS: the recorded catalog carries per-engine rows; the docdb version 4 row is described as scaling up to 256 DCUs with ServerlessV2FeaturesSupport MinCapacity 0.5 / MaxCapacity 256.0 and IsDefault true, and the docdb version 3 row scales to 256 DCUs. Emulator: at those positions it serves Engine 'neptune' rows whose descriptions speak of 128 NCUs and whose MaxCapacity is 128.0, so no docdb platform version is published at all and the neptune descriptions are duplicated into the docdb slots. Why: a client resolving the platform version and capacity range for a docdb Serverless v2 cluster is told docdb has no platform versions and is shown neptune's capacity ceiling. Fix: the DescribeServerlessV2PlatformVersions handler's per-engine platform-version catalog. Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

Cause 9 of 9 — DescribeOptionGroupOptions serves emulator-authored option settings. AWS: Smithy OptionGroupOptionSetting models SettingName, SettingDescription, DefaultValue, ApplyType, AllowedValues, IsModifiable, IsRequired and MinimumEngineVersionPerAllowedValue; the recorded MARIADB_AUDIT_PLUGIN option publishes settings SERVER_AUDIT_EXCL_USERS ('Exclude specified users', ApplyType DYNAMIC, IsModifiable true) and SERVER_AUDIT_FILE_ROTATE_SIZE ('Size limit of a log file before rotating', AllowedValues '1-1000000000'), and the option itself carries AWS's RebootType and MinimumRequiredMinorEngineVersion. Emulator: the settings at the same positions are SERVER_AUDIT ('This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime', ApplyType STATIC, IsModifiable false) and SERVER_AUDIT_QUERY_LOG_LIMIT ('Limit on the length of the query string in a record.', AllowedValues '0-2147483647'), and RebootType/MinimumRequiredMinorEngineVersion diverge on both published options. Why: a client building an option group reads setting names and allowed values that AWS does not accept, and a later ModifyOptionGroup with those names is refused by real RDS. Fix: the DescribeOptionGroupOptions handler's option/option-setting catalog. Traces: rds-option-group-mutation-envelopes#task#4.

## Evidence
Replay summary: trace_set simparity-wire-aws-v1, emulator_up true, 1545 steps, 1349 passed, 196 mismatched, score 87.3%, divergence_count 25. All 9 clusters below are verdict=mismatch with expected_status 200 and actual_status 200 — the envelope is right, the catalog rows are wrong.

Cause 1 (rds-catalog-describe-db-major-engine-versions#task#1): $...DBMajorEngineVersion[2] expected {Engine aurora-mysql, MajorEngineVersion 8.4, SupportedEngineLifecycles ''} got the same pair WITH a fabricated SupportedEngineLifecycle list; [13]/[14] expected {aurora-postgresql, 11} / {aurora-postgresql, 12} with lifecycle windows, got {custom-sqlserver-se, 16.00}.

Cause 2 (rds-catalog-describe-engine-default-parameters#task#1): Parameter[0] expected allow_alter_system, got autovacuum; [1] expected application_name, got cursor_tuple_fraction; [2] expected archive_library (Source 'system'), got deadlock_timeout.

Cause 3 (rds-catalog-describe-orderable-db-instance-options-...-db-c6gd-12xlarge-db-r5d-4xlarge#task#17, 104 affected): OrderableDBInstanceOption[0] expected db.m5d.12xlarge mysql 8.4.9 WITH OutpostCapable, SupportsClusters, SupportsGlobalDatabases, SupportsHttpEndpoint, SupportsOptimizedReads/Writes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsAdditionalStorageVolumes, SupportsDedicatedLogVolume, RequiresCustomProcessorFeatures, SupportedActivityStreamModes, SupportedNetworkTypes [IPV4, DUAL]; got the same option with those members absent.

Cause 4 (same fixture#task#82, 18 affected): db.m7i.12xlarge expected OutpostCapable 'true' + the same flag set; got the flag set absent.

Cause 5 (same fixture#task#91, 27 affected): db.m8a.12xlarge io1 expected MinIopsPerDbInstance 1000, MaxIopsPerDbInstance 80000, MinIopsPerGib 0.5, MaxIopsPerGib 50.0, SupportsDedicatedLogVolume 'true'; got SupportsIops 'true' with all four IOPS bounds absent.

Cause 6 (rds-catalog-describe-reserved-db-instances-offerings#task#1, 4 affected): ReservedDBInstancesOffering[0] expected ReservedDBInstancesOfferingId '059c43ef-0c5d-4d1c-b35b-818cc1639929' (v4 shape), got '4a9ff21e-6a6d-5554-40ad-0d675d13bcba'; [1] expected '2f2dc729-cdb0-4071-9edf-f9931fbc4803', got 'ecca10e5-d7ba-5d39-f6c7-e19a00be96b9'. Every other member of both rows matched — only the id shape diverges.

Cause 7 (same fixture#task#3, 3 affected): mariadb db.r5.large [1] expected Duration 94608000 / FixedPrice 2287.0 (All Upfront, 3-year); got Duration 31536000 / FixedPrice 1132.0.

Cause 8 (rds-catalog-describe-serverless-v2-platform-versions#task#1): member[8] expected {Engine docdb, ServerlessV2PlatformVersion 4, 'Version 4 offering scaling up to 256 DCUs...', MaxCapacity 256.0, IsDefault true}, got {Engine neptune, version 4, 'scaling up to 128 NCUs...', MaxCapacity 128.0}; member[9] expected {docdb, version 3, 'up to 256 DCUs'}, got {neptune, version 3, 'up to 128 NCUs'}.

Cause 9 (rds-option-group-mutation-envelopes#task#4): OptionGroupOption[0].OptionGroupOptionSetting[2] SettingName expected 'SERVER_AUDIT_EXCL_USERS' got 'SERVER_AUDIT'; SettingDescription expected 'Exclude specified users' got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; ApplyType expected 'DYNAMIC' got 'STATIC'; IsModifiable expected 'true' got 'false'. Setting[3] SettingName expected 'SERVER_AUDIT_FILE_ROTATE_SIZE' got 'SERVER_AUDIT_QUERY_LOG_LIMIT'; AllowedValues expected '1-1000000000' got '0-2147483647'; SettingDescription expected 'Size limit of a log file before rotating' got 'Limit on the length of the query string in a record.'. Settings [4]-[8] of option[0] and settings [0]-[13] of option[1] diverge the same way, as do both options' RebootType and MinimumRequiredMinorEngineVersion.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; confirm /__admin/health answers 200.
2. Replay the simparity-wire-aws-v1 wire corpus. The representative step is fixture rds-catalog-describe-db-major-engine-versions, step task#1 (DescribeDBMajorEngineVersions over the rds Query protocol).
3. Re-replay the other eight causes by fixture#step: rds-catalog-describe-engine-default-parameters#task#1; rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17, #task#82 and #task#91; rds-catalog-describe-reserved-db-instances-offerings#task#1 and #task#3; rds-catalog-describe-serverless-v2-platform-versions#task#1; rds-option-group-mutation-envelopes#task#4.
4. For each, compare the recorded response body with the emulator's: the HTTP status and envelope match, so diff the list elements named in the evidence (DBMajorEngineVersion[*], Parameter[*], OrderableDBInstanceOption[*], ReservedDBInstancesOffering[*], ServerlessV2PlatformVersions.member[*], OptionGroupOption[*].OptionGroupOptionSettings).
5. A fix is confirmed only when all nine fixture#step bindings above replay clean, not just the representative one.

## Resolution

Not every cause of this bundle is served. What was fixed, what was already correct and why the
rest is declined:

* Cause 6 (the offering id's SHAPE) — FIXED. Every identifier this service mints in UUID form is
  now a canonical RFC 4122 version-4 UUID: the digest the id is derived from goes through the
  `uuid` crate's own builder, which writes the version and variant bits a client parses an id by,
  so the id keeps being the one seed's own (stable across reads, unique per row) while declaring
  a version a generator defines. The id VALUE the recording carries is per-environment — the
  issue says so itself — so the value is not reproduced and is not a defect.
* Cause 7 (the 3-year term) — ALREADY SERVED. The offering catalogue publishes both terms
  crossed with every payment option and deployment shape, and the three-year All Upfront row of
  the cited class and engine is pinned by this crate's own suite
  (`tests/all/reserved_offering_published_price_list.rs`).
* Cause 8 (the missing document-engine rows) — FIXED in the capability it names: the serverless
  platform report now publishes the DOCUMENT engine's platform versions beside the two Aurora
  engines' and the graph engine's, each row carrying the capacity window that engine's own
  catalog publishes, in that engine's own capacity units, and both views of the one front door
  now report that window on the engine's version records. The per-row text of the recorded
  catalogue is withheld by the replay, so the fixture still diverges on rows this change cannot
  read.
* Causes 3, 4 and 5 (the orderable-option member set) — DECLINED, as in the earlier bundle:
  every member `OrderableDBInstanceOption` declares, the four provisioned-IOPS bounds and the two
  list members included, is already populated per engine, class and storage type. The recorded
  element additionally carries `SupportsOptimizedReads`, `SupportsOptimizedWrites` and
  `RequiresCustomProcessorFeatures`, which that shape does not declare in this service's model,
  so the recorded element cannot be reproduced on the wire.
* Cause 9 — the `RebootType` half is DECLINED: `OptionGroupOption` declares no such member in
  this service's model, so no handler of this crate can write one. The setting table's order and
  its published text are declined for the reason causes 1 and 2 are.
* Causes 1 and 2 (the major-version catalogue and the engine-default parameter set), and the
  option-setting table of cause 9 — DECLINED. Each is the membership, the order or the literal
  text of a published table that the model does not state and the replay withholds: a per-engine
  major-version list with its support windows, a several-hundred-row per-family default-parameter
  set, and a per-option setting table whose published order conflicts with the order the same
  table's group projection is recorded serving. Writing in the handful of rows each report quotes
  would fit the recorded instance rather than implement a rule.
