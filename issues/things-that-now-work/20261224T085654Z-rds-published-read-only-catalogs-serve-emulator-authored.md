Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-db-major-engine-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-db-major-engine-versions rds-catalog-describe-engine-default-parameters rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-serverless-v2-platform-versions rds-engine-default-parameters-filtered-pages-by-marker rds-option-group-mutation-envelopes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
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
Issue-Commit: a9f8bb26b8d10bece3ac90469cb065d36ae16c12

# rds published read-only catalogs serve emulator-authored rows: major engine versions, engine defaults, orderable options, serverless platform versions and option-group options (9 causes)

> _Note: this issue was identified against the code base at commit `a9f8bb26b8d10bece3ac90469cb065d36ae16c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBMajorEngineVersions

## Description
Five of rds's read-only catalog operations answer 200 but publish rows the emulator authored rather than the rows AWS publishes: the row set, the row ordering, the engine a row is attributed to, and the member set on each row all diverge. This bundle carries NINE causes (Cause 1 of 9 .. Cause 9 of 9); all nine must be closed before the issue is submitted, and each names its own fixture and step.

No open issue owns these clusters (the replay reports every one with an empty owned_by and no stub block). The nearest neighbours: 20261219T075126Z-rds-read-only-describe-catalogs-serve-emulator-authored.md is RESOLVED, so it covers none of these; 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md owns the DescribeDBEngineVersions clusters only (excluded here); 20261223T213007Z-rds-the-db-engine-version-catalogue-publishes-no.md is about CreateDBCluster refusing aurora-mysql 8.4, not about the catalog reads below; 20261224T000000Z-era 20261223T224730Z-rds-describereserveddbinstancesofferings-... is a different catalog operation.

Cause 1 of 9: DescribeDBMajorEngineVersions publishes a different major-version catalog than AWS.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json): DBMajorEngineVersion carries Engine, MajorEngineVersion and SupportedEngineLifecycles (a list of lifecycle records, each with LifecycleSupportName, LifecycleSupportStartDate, LifecycleSupportEndDate). The recorded catalog lists AWS's published engine/major-version pairs in AWS's order -- e.g. an 'aurora-mysql' / '8.4' row with an empty SupportedEngineLifecycles, and an 'aurora-postgresql' / '11' row carrying the open-source-rds-standard-support and open-source-rds-extended-support lifecycles with their published start/end dates.
Emulator: serves a differently composed and differently ordered list: at the position where the recording has aurora-mysql 8.4 it has aurora-postgresql 11, it publishes rows AWS's catalog does not carry at those positions (e.g. 'custom-sqlserver-web' / '15.00'), it omits rows AWS carries, and several of its rows have no SupportedEngineLifecycles at all. 38 row positions diverge in one response; status 200.
Why: this catalog is how a client discovers which engines and major versions exist and when each leaves standard support. A client that enumerates it to choose an engine version, or that reads LifecycleSupportEndDate to plan an upgrade or to price extended support, is given engines that do not exist and misses ones that do.
Fix: the DescribeDBMajorEngineVersions handler in the rds service crate must serve AWS's published major-engine-version catalog (including each row's SupportedEngineLifecycles) rather than deriving rows from the emulator's internal engine table.
Traces: rds-catalog-describe-db-major-engine-versions#task#1.

Cause 2 of 9: DescribeEngineDefaultParameters serves a short, authored parameter set for the postgres family.
AWS: recorded behavior only for the row contents -- Smithy: EngineDefaults carries Parameters, each Parameter having ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues and IsModifiable. The recording for the postgres family is AWS's published engine-default parameter list, alphabetically ordered, starting 'allow_alter_system' (AllowedValues '0,1', ApplyType dynamic, DataType boolean, Source 'engine-default', IsModifiable 'false'), then 'application_name', then 'archive_library' (Source 'system', ParameterValue 'rds_archive', IsModifiable 'false'), and running to several hundred parameters.
Emulator: serves a much shorter hand-authored subset in a different order, beginning 'autovacuum', 'cursor_tuple_fraction', 'deadlock_timeout', so essentially every index diverges (over 300 Parameter positions reported in a single response) and most of AWS's parameters are absent entirely; status 200.
Why: this is the catalog a client reads to learn which parameters a family exposes, their defaults, their AllowedValues and whether they are modifiable. A console-like client renders the wrong parameter inventory, and a tool that validates a parameter-group change against the engine defaults rejects valid parameters as unknown.
Fix: the DescribeEngineDefaultParameters handler / the parameter catalog data in the rds service crate must carry AWS's published engine-default parameter list per DBParameterGroupFamily, including the Source distinction between 'engine-default' and 'system'.
Traces: rds-catalog-describe-engine-default-parameters#task#1.

Cause 3 of 9: DescribeOrderableDBInstanceOptions rows omit modeled capability members.
AWS: Smithy: OrderableDBInstanceOption declares OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportedNetworkTypes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsAdditionalStorageVolumes, SupportsDedicatedLogVolume and AvailableProcessorFeatures alongside the engine/class/storage members. The recorded row for a given Engine+EngineVersion+DBInstanceClass+StorageType combination carries all of them (e.g. for mysql 8.4.9 db.m5d.12xlarge gp2: OutpostCapable 'false', SupportsGlobalDatabases 'false', SupportsClusters 'false', SupportsHttpEndpoint 'false', SupportedActivityStreamModes '', SupportedNetworkTypes ['IPV4','DUAL'], SupportsKerberosAuthentication 'true', SupportsStorageAutoscaling 'true', SupportsDedicatedLogVolume 'false'), plus SupportsOptimizedReads / SupportsOptimizedWrites / RequiresCustomProcessorFeatures (recorded behavior only -- these are in the recording but not in the on-disk model).
Emulator: emits a row for the same combination carrying only the engine/class/storage/monitoring members, so the option element at that index does not equal AWS's and is reported missing. 104 recorded steps are affected by this one cluster; status 200.
Why: this catalog is the capability-discovery surface used before a create: a client checks SupportedNetworkTypes before asking for a dual-stack instance, SupportsClusters before a Multi-AZ DB cluster, SupportsKerberosAuthentication before domain join, OutpostCapable before an Outposts create. With the members absent, every such check reads as 'unsupported' (or crashes on a null) and the create path is never attempted.
Fix: the DescribeOrderableDBInstanceOptions response builder / the orderable-options catalog in the rds service crate must populate the full modeled member set on every option row.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17.

Cause 4 of 9: the same omission on the Outposts-capable rows of the catalog.
AWS: as Cause 3 -- the recorded row for mysql 8.4.9 db.m7i.12xlarge gp2 carries OutpostCapable 'true' together with the rest of the capability members.
Emulator: the row for that class omits them, so the element is reported missing; 18 recorded steps are affected; status 200.
Why: specifically, a client cannot discover which DB instance classes are orderable on RDS on Outposts, because the one member that answers that question is never emitted -- and here AWS's value is 'true', so the absence is not even indistinguishable from a conservative default.
Fix: same component as Cause 3; OutpostCapable must be carried per DB instance class rather than dropped.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82.

Cause 5 of 9: the io1 rows additionally omit the modeled IOPS bounds.
AWS: Smithy: OrderableDBInstanceOption declares MinIopsPerDbInstance / MaxIopsPerDbInstance (IntegerOptional) and MinIopsPerGib / MaxIopsPerGib (DoubleOptional) -- the provisioned-IOPS bounds for the class. The recorded io1 row for mysql 8.4.9 db.m8a.12xlarge carries MinIopsPerDbInstance '1000', MaxIopsPerDbInstance '80000', MinIopsPerGib '0.5', MaxIopsPerGib '50.0', MinStorageSize '100', SupportsDedicatedLogVolume 'true' and the capability members of Cause 3.
Emulator: its io1 row reports SupportsIops 'true' but omits the four IOPS bound members (and the Cause 3 capability members), so the element is reported missing; 27 recorded steps are affected; status 200.
Why: a client sizing provisioned IOPS has no way to validate its request -- it cannot clamp Iops to the class's range or compute the IOPS-per-GiB ratio the storage type requires, so it submits a create that AWS would reject and gets no guidance about why.
Fix: same component as Cause 3; the io1/io2 rows must carry the IOPS bounds the model declares.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91.

Cause 6 of 9: DescribeServerlessV2PlatformVersions publishes the wrong rows, attributed to the wrong engines, with the wrong default and the wrong minimum capacity.
AWS: Smithy: ServerlessV2PlatformVersionInfo carries ServerlessV2PlatformVersion, ServerlessV2PlatformVersionDescription, Engine, ServerlessV2FeaturesSupport (MinCapacity/MaxCapacity), Status and IsDefault. The recording lists, per engine, each platform version with its capacity envelope -- including an 'aurora-postgresql' version '2' row ('Version 2 offering scaling up to 256 ACUs', MinCapacity '0.0', MaxCapacity '256.0'), an 'aurora-postgresql' version '1' row ('Version 1 offering scaling up to 128 ACUs', MaxCapacity '128.0') and an 'aurora-mysql' version '2' row.
Emulator: at the position of AWS's aurora-postgresql version 2 it serves an aurora-mysql version 2 row whose ServerlessV2FeaturesSupport.MinCapacity is '0.5' instead of '0.0'; at the position of AWS's aurora-postgresql version 1 it serves a version '4' row (384 ACUs) marked IsDefault 'true'; AWS's aurora-mysql version 2 row is absent altogether (got None). Nine row positions diverge; status 200.
Why: a client picks a serverless v2 platform version from this list and reads MinCapacity/MaxCapacity to validate its ServerlessV2ScalingConfiguration. Being told the floor is 0.5 ACU when AWS allows 0.0 blocks scale-to-zero configurations outright, and a version advertised for the wrong engine (or flagged default when it is not) makes a client choose a platform version its cluster cannot run on.
Fix: the DescribeServerlessV2PlatformVersions handler / its catalog data in the rds service crate must publish AWS's platform versions per engine, with the recorded capacity envelope, Status and IsDefault.
Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

Cause 7 of 9: DescribeEngineDefaultParameters omits published parameters from the first filtered page.
AWS: as Cause 2 -- the recording for this family's first page carries 'sql_mode' (Source 'system', DataType 'list', ParameterValue 'NO_ENGINE_SUBSTITUTION', with the full ALLOW_INVALID_DATES..TRADITIONAL AllowedValues enumeration) at one index and 'tmp_table_size' (AllowedValues '1024-18446744073709551615', DataType integer) at the next.
Emulator: the page carries 'time_zone' where the recording has sql_mode and 'transaction_isolation' where the recording has tmp_table_size -- sql_mode and tmp_table_size are not in the page at all (one index reported missing, the next reported extra); status 200.
Why: sql_mode and tmp_table_size are among the most commonly tuned MySQL parameters; a client that reads the engine defaults to show or validate them is told they do not exist for the family, and a parameter-group edit keyed on the default's AllowedValues cannot be validated.
Fix: same component as Cause 2 -- the engine-default parameter catalog must be AWS's published list, so that any page cut from it carries the same rows in the same order.
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#1.

Cause 8 of 9: the marker-continued page of the same read is also short.
AWS: as Cause 2/7 -- the second page, fetched with the Marker returned by the first, continues AWS's ordered parameter list and carries 'wait_timeout' (AllowedValues '1-31536000', DataType integer, 'The number of seconds the server waits for activity on a non-interactive TCP/IP or UNIX File connection before closing it.') along with sql_mode's position.
Emulator: serves 'time_zone' at sql_mode's index and nothing at all at wait_timeout's index (got None), so the continued page is both misaligned and shorter than AWS's; status 200.
Why: paging through the engine defaults never yields the complete inventory, so a client that walks every page to build its parameter catalog silently ends up with a partial one -- and the omission is invisible, because each page answers 200.
Fix: same component as Cause 2; once the catalog is AWS's list, the Marker-driven page cut must reproduce AWS's page boundaries over it.
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#2.

Cause 9 of 9: DescribeOptionGroupOptions publishes authored option settings -- wrong setting names, descriptions, ApplyType, IsModifiable and AllowedValues.
AWS: recorded behavior only for the row contents -- Smithy: OptionGroupOption carries Description, MinimumRequiredMinorEngineVersion, RebootType and OptionGroupOptionSettings, each setting having SettingName, SettingDescription, DefaultValue, ApplyType, AllowedValues and IsModifiable. The recording for the MariaDB/MySQL SERVER_AUDIT option lists the published settings in AWS's order: at one index SERVER_AUDIT_EXCL_USERS (ApplyType 'DYNAMIC', IsModifiable 'true', SettingDescription 'Exclude specified users'), at the next SERVER_AUDIT_FILE_ROTATE_SIZE (AllowedValues '1-1000000000', SettingDescription 'Size limit of a log file before rotating').
Emulator: serves SERVER_AUDIT at the SERVER_AUDIT_EXCL_USERS index with ApplyType 'STATIC', IsModifiable 'false' and the description 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'; SERVER_AUDIT_QUERY_LOG_LIMIT with AllowedValues '0-2147483647' at the SERVER_AUDIT_FILE_ROTATE_SIZE index; and diverges further on OptionGroupOption[0].MinimumRequiredMinorEngineVersion and RebootType and on OptionGroupOption[1].Description -- around 80 paths in one response; status 200.
Why: this is the catalog a client consults before ModifyOptionGroup: it reads SettingName to know what it may set, AllowedValues to validate the value, ApplyType/IsModifiable to know whether the change needs a reboot or is permitted at all. Wrong names make valid settings unsettable, and a setting reported STATIC/not-modifiable when AWS reports DYNAMIC/modifiable makes a client schedule a maintenance window it does not need.
Fix: the DescribeOptionGroupOptions handler / its option catalog data in the rds service crate must carry AWS's published option-group options and their settings per engine and major version.
Traces: rds-option-group-mutation-envelopes#task#4.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 1545 steps total, 1321 passed, score 85.5%, 42 divergence clusters. Nine of them are the clusters below -- all service=rds, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty (the DescribeDBEngineVersions clusters in the same run ARE owned, by 20261108T233943Z-rds-describedbengineversions-serves-a-synthetic-engine-version-catalog-for.md, and are deliberately excluded from this bundle).

1) DescribeDBMajorEngineVersions, fixture rds-catalog-describe-db-major-engine-versions#task#1 (38 diverging row positions):
   ...DBMajorEngineVersion[2]: missing (expected {'MajorEngineVersion': '8.4', 'Engine': 'aurora-mysql', 'SupportedEngineLifecycles': ''}, got {'Engine': 'aurora-postgresql', 'MajorEngineVersion': '11', 'SupportedEngineLifecycles': {...open-source-rds-standard-support 2019-06-04..2024-02-29, open-source-rds-extended-support 2024-03-01..2027-02-28...}})
   ...DBMajorEngineVersion[13]: missing (expected aurora-postgresql/11 with its two lifecycles, got {'Engine': 'custom-sqlserver-web', 'MajorEngineVersion': '15.00'})
   ...DBMajorEngineVersion[14]: missing (expected aurora-postgresql/12 with its lifecycles, got a custom-sqlserver row)

2) DescribeEngineDefaultParameters, fixture rds-catalog-describe-engine-default-parameters#task#1 (300+ diverging Parameter positions):
   Parameter[0]: missing (expected allow_alter_system, got autovacuum)
   Parameter[1]: missing (expected application_name, got cursor_tuple_fraction)
   Parameter[2]: missing (expected archive_library (Source 'system', value 'rds_archive'), got deadlock_timeout)

3) DescribeOrderableDBInstanceOptions, fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (affected_count 104):
   ...OrderableDBInstanceOption[0]: missing -- expected row (mysql / 8.4.9 / db.m5d.12xlarge / gp2) carries OutpostCapable, SupportsAdditionalStorageVolumes, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsOptimizedReads, SupportsOptimizedWrites, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes ['IPV4','DUAL'], RequiresCustomProcessorFeatures, SupportsDedicatedLogVolume; the emulator's row carries none of them.

4) DescribeOrderableDBInstanceOptions, same fixture#task#82 (affected_count 18):
   ...OrderableDBInstanceOption[0]: missing -- expected row (mysql / 8.4.9 / db.m7i.12xlarge / gp2) with OutpostCapable 'true' and the same capability members; got the reduced row.

5) DescribeOrderableDBInstanceOptions, same fixture#task#91 (affected_count 27):
   ...OrderableDBInstanceOption[2]: missing -- expected io1 row (mysql / 8.4.9 / db.m8a.12xlarge) with MinIopsPerDbInstance '1000', MaxIopsPerDbInstance '80000', MinIopsPerGib '0.5', MaxIopsPerGib '50.0', MinStorageSize '100', SupportsDedicatedLogVolume 'true'; got a row without the IOPS bounds.

6) DescribeServerlessV2PlatformVersions, fixture rds-catalog-describe-serverless-v2-platform-versions#task#1 (9 diverging row positions):
   member[2]: missing (expected aurora-postgresql version '2', MinCapacity '0.0'/MaxCapacity '256.0'; got aurora-mysql version '2', MinCapacity '0.5')
   member[3]: missing (expected aurora-postgresql version '1', 128 ACUs; got version '4', 384 ACUs, IsDefault 'true')
   member[6]: missing (expected aurora-mysql version '2', 256 ACUs; got None)

7) DescribeEngineDefaultParameters, fixture rds-engine-default-parameters-filtered-pages-by-marker#task#1:
   Parameter[17]: missing (expected sql_mode, Source 'system', DataType 'list', value 'NO_ENGINE_SUBSTITUTION'; got time_zone)
   Parameter[19]: extra (expected tmp_table_size; got transaction_isolation)

8) DescribeEngineDefaultParameters, same fixture#task#2 (marker-continued page):
   Parameter[17]: missing (expected sql_mode; got time_zone)
   Parameter[21]: missing (expected wait_timeout, AllowedValues '1-31536000'; got None)

9) DescribeOptionGroupOptions, fixture rds-option-group-mutation-envelopes#task#4 (~80 diverging paths):
   OptionGroupOption[0].OptionGroupOptionSetting[2].SettingName: value_mismatch (expected 'SERVER_AUDIT_EXCL_USERS', got 'SERVER_AUDIT'); .ApplyType (expected 'DYNAMIC', got 'STATIC'); .IsModifiable (expected 'true', got 'false'); .SettingDescription (expected 'Exclude specified users', got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime')
   OptionGroupOption[0].OptionGroupOptionSetting[3].SettingName: value_mismatch (expected 'SERVER_AUDIT_FILE_ROTATE_SIZE', got 'SERVER_AUDIT_QUERY_LOG_LIMIT'); .AllowedValues (expected '1-1000000000', got '0-2147483647'); .SettingDescription (expected 'Size limit of a log file before rotating', got 'Limit on the length of the query string in a record.')
   also OptionGroupOption[0].MinimumRequiredMinorEngineVersion, OptionGroupOption[0].RebootType, OptionGroupOption[1].Description and many further settings.

Model grounding (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json):
  - DBMajorEngineVersion { Engine, MajorEngineVersion, SupportedEngineLifecycles: SupportedEngineLifecycleList }.
  - OrderableDBInstanceOption declares OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportedNetworkTypes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsAdditionalStorageVolumes, SupportsDedicatedLogVolume, AvailableProcessorFeatures, MinIopsPerDbInstance/MaxIopsPerDbInstance (IntegerOptional), MinIopsPerGib/MaxIopsPerGib (DoubleOptional). SupportsOptimizedReads / SupportsOptimizedWrites / RequiresCustomProcessorFeatures appear in the recording but not in this on-disk model (recorded behavior only).
  - ServerlessV2PlatformVersionInfo { ServerlessV2PlatformVersion, ServerlessV2PlatformVersionDescription, Engine, ServerlessV2FeaturesSupport (MinCapacity/MaxCapacity), Status, IsDefault }.
  - The exact catalog contents (which rows exist, their order, parameter descriptions, option setting names and AllowedValues) are recorded behavior only: the model names the members but not the values, so the recordings are the requirement for the rows themselves.

## Steps to Reproduce
1. git_clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay just the six fixtures named below.
3. Cause 1: fixture rds-catalog-describe-db-major-engine-versions, step task#1 -- DescribeDBMajorEngineVersions with no filter; compare the returned DBMajorEngineVersion rows (engines, major versions, order, SupportedEngineLifecycles) against the recording; observe custom-sqlserver-* rows where the recording has aurora-* rows and missing lifecycle lists.
4. Cause 2: fixture rds-catalog-describe-engine-default-parameters, step task#1 -- DescribeEngineDefaultParameters for the postgres family; observe the list starts at 'autovacuum' instead of 'allow_alter_system' and omits most published parameters.
5. Causes 3-5: fixture rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge, steps task#17, task#82 and task#91 -- DescribeOrderableDBInstanceOptions for mysql 8.4.9; observe each option row lacks OutpostCapable, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportedNetworkTypes, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportsDedicatedLogVolume, and that the io1 rows also lack MinIopsPerDbInstance/MaxIopsPerDbInstance/MinIopsPerGib/MaxIopsPerGib.
6. Cause 6: fixture rds-catalog-describe-serverless-v2-platform-versions, step task#1 -- DescribeServerlessV2PlatformVersions; observe the aurora-mysql/aurora-postgresql attribution, the MinCapacity '0.5' where the recording has '0.0', the version 4 row marked IsDefault, and the missing aurora-mysql version 2 row.
7. Causes 7-8: fixture rds-engine-default-parameters-filtered-pages-by-marker, steps task#1 and task#2 -- DescribeEngineDefaultParameters with a filter, then follow the returned Marker; observe sql_mode, tmp_table_size and wait_timeout absent from the pages.
8. Cause 9: fixture rds-option-group-mutation-envelopes, step task#4 -- DescribeOptionGroupOptions; observe the SERVER_AUDIT option's settings carry the wrong SettingName/ApplyType/IsModifiable/AllowedValues/SettingDescription at the recorded indexes.

## Resolution

Not every cause of this bundle is served. What was fixed, and why the rest is not:

* Causes 7 and 8 (DescribeEngineDefaultParameters, the filtered pages) -- FIXED. The
  MySQL-compatible engines' published DB-parameter catalogue was missing the server SQL mode
  (`sql_mode`) altogether, so every page cut from the catalogue past that name was short by one
  row and misaligned from there on. The catalogue now carries it, with the mode list the engine
  publishes as its `AllowedValues`, the mode set the engine's own build settles on as its value,
  `dynamic` and modifiable. That fixture replays clean.
* Cause 6 (DescribeServerlessV2PlatformVersions) -- PARTLY FIXED: the report now groups its rows
  by engine in the published order, publishes every platform release the service still runs
  (rather than holding the first release back behind `IncludeAll`), and carries the platform's own
  capacity floor on every Aurora release instead of a per-release floor. The rows at the positions
  the report quotes now carry the engine, the release and the capacity window it names.
* Causes 3, 4 and 5 (DescribeOrderableDBInstanceOptions) -- DECLINED: every capability member and
  every provisioned-IOPS bound these causes name is already populated per engine, class and
  storage type. The recorded element additionally carries `SupportsOptimizedReads`,
  `SupportsOptimizedWrites` and `RequiresCustomProcessorFeatures`, which `OrderableDBInstanceOption`
  does not declare in this service's model, so the recorded element cannot be reproduced on the
  wire.
* Cause 9 (DescribeOptionGroupOptions) -- the `RebootType` half is DECLINED: `OptionGroupOption`
  declares no such member in this service's model, so the report cannot carry it. The setting
  ORDER and the published `MinimumRequiredMinorEngineVersion` are the published table's own
  content, which the model does not state; the one ordering the report quotes conflicts with the
  order the same table's group projection is recorded serving (`ModifyOptionGroup`), so the table
  is left as the projection that does replay clean.
* Causes 1 and 2 (DescribeDBMajorEngineVersions, DescribeEngineDefaultParameters rows) -- STILL
  OPEN, as in the earlier bundle: each is the membership, the order or the literal text of a
  published table that the model does not state -- a per-engine major-version list and a
  300-plus-row per-family default-parameter set whose descriptions, defaults and allowed values
  are published nowhere this emulator can read, and whose recorded values the replay withholds.
  Writing in the handful of rows this report quotes, and nothing else, would fit the report's
  example rather than the table.
