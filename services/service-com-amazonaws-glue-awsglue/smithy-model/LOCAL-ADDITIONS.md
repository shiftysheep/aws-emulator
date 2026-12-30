# Local additions to the Smithy model snapshot

`com-amazonaws-glue-awsglue.json` in this directory is a snapshot of the published AWS Glue
model and is kept EXACTLY as shipped: it is a third-party artefact consumed at build time by
`#[smithy_macros::smithy]`, so an edit there would be invisible to a reader of the crate's
source and lost on the next refresh.

A few members this service puts ON THE WIRE are absent from that snapshot. Where the member
belongs to a shape only an ANSWER carries, the crate writes it through the hand-declared
schema and serializer in `src/ops/types/recorded_catalog_members.rs` (the `AssetsCreated` /
`AssetsUpdated` / `AssetsDeleted` counters of `CrawlerMetrics`, and the `RunId` / `Status`
of the `CancelDataQualityRuleRecommendationRun` answer). That route is not open to a shape
whose Rust type the derive also has to DESERIALIZE, or whose member set several operations
share: for those the declaration comes from the small overlay model beside the snapshot
(`local-additions.json`), so it is generated the same way every modelled shape is — one
member list, one set of constraint traits, no hand-written schema or codec.

The overlay restates each shape against the snapshot's own members, targets and constraint
traits, and only ADDS to them. Only the shapes those members target are restated beside
them, and only as much of each as codegen reads: a structure nobody declares a member of
here is a stub, because the value is written by its own generated type.

## The awsJson1.1 type discriminator on a nested structure

`GlueTable$__type`, `DataQualityGlueTable$__type`, `Property$__type`,
`AuthConfiguration$__type`, `Capabilities$__type`, `RestConfiguration$__type`,
`ComputeEnvironmentConfiguration$__type`,
`ConnectorAuthenticationConfiguration$__type`, `PrincipalPermissions$__type`,
`ErrorDetail$__type`, `AuthenticationConfiguration$__type`

- **What AWS does**: the Data Catalog's awsJson1.1 serializer tags the nested structures it
  answers with a `__type` member whose value is that structure's own Smithy shape name,
  unqualified, so a client that dispatches on the tag can identify the entry. The snapshot
  declares the member on none of them.
- **Where it is stamped**: `crate::state::reported_data_source` for the two table shapes
  inside a `DataSource`, the connection-type catalog's own builders
  (`crate::state::connection_type_catalog`) for the shapes of the connection-type
  document, and `crate::state::ConnectionEntry::to_connection` for the
  `AuthenticationConfiguration` nested inside a `Connection`. The tag belongs to the
  projection, not to the stored record: a request may send
  a structure with or without a tag of its own, and every read answers with this service's
  own either way.

## The record an integration table-property WRITE answers with

`CreateIntegrationTablePropertiesResponse$ResourceArn`, `$TableName`, `$SourceTableConfig`,
`$TargetTableConfig`, and the same four members of
`UpdateIntegrationTablePropertiesResponse`

- **What AWS does**: each write of a replicated table's override properties answers with the
  record it wrote — the pair the record is held under and the configuration now on it — which
  is what `GetIntegrationTableProperties` serves for the same pair, and what the modelled
  response of the sibling resource-property write already carries
  (`CreateIntegrationResourcePropertyResponse` answers the `ResourceArn` and the side's
  processing properties). The snapshot declares both table-property responses with no member
  at all.
- **Where they are filled**: `crate::ops::create_integration_table_properties` and
  `crate::ops::update_integration_table_properties`, each from the
  `crate::state::IntegrationTablePropertiesEntry` it just wrote — never from the request — so
  a write and the read of the same record cannot disagree.

`tests/all/integration_table_properties.rs` pins what the create answers for each row of its
round-trip table, and `tests/all/integration_table_property_updates.rs` what the update
answers after applying an override.

## The condition that makes a connection-type property required

`Property$ConditionallyRequired` (and the `PropertyConditions` / `PropertyCondition` shapes it
targets)

- **What AWS does**: `DescribeConnectionType` answers a credential whose requiredness depends on
  the OAuth2 grant an access token is obtained by — the authorization-code leg's own fields —
  or on which client application the connection is authorized through, with the cases it is
  required IN rather than with a bare `Required` of every create: one entry per case, each
  naming the member that decides it (`OAuth2Properties$OAuth2GrantType`, and the key a create
  states the choice of client application under) and the value of that member the case is. The
  snapshot declares no such member.
- **Where it is filled**: the catalog's property builders
  (`crate::state::required_for_grants` for the OAuth2 properties the authorization-code grant
  calls for, and `crate::state::required_for_caller_managed_client_application` /
  `crate::state::required_for_service_managed_client_application` for the properties of one of
  the two client applications); every other property states its requiredness once and carries
  no condition.

## The property members the connection-type document carries beside the modelled ones

`Property$PropertyType`, `Property$DisplayName`, `Property$DataType`, `Property$Phase`,
`Property$Order`, `Property$DocumentationUrl`, `Property$Format`, `Property$Validations` (and the
`Validation` shape it targets), `Property$Reference`, `Property$Updatable`,
`AllowedValue$DisplayName`

- **What AWS does**: `DescribeConnectionType` answers each property descriptor with the
  PRIMARY property type beside the `PropertyTypes` list, with the human-readable label a
  console renders in place of the key a request sends the value under, with the type of the
  VALUE the property takes, with the phase of the connection's life the value is supplied
  at, with the position the property is presented at among the connector's own properties,
  with the page its value is documented on, with the template the value is written into where
  the connector sends it as part of a larger one (a credential sent as a bearer token), and
  with the validations the catalog declares for the value beside the constraints its type and
  its allowed values already state. Each
  value a property admits carries the same kind of label. The phase is recorded PER MEMBER:
  a value the connector's authorization exchange itself consumes — the environment of the
  product it authorizes against, the tenant the provider's endpoints are addressed by, the
  endpoints, the scopes and the choice of client application — is due in that exchange
  (`AUTHENTICATION`) whoever supplies it, and every other value when the connection is
  created (`CONNECTION_CREATION`).
- **Where they are filled**: the catalog's property builders, from what the descriptor
  already states — `PropertyType` is the first entry of the modelled `PropertyTypes`, so the
  two can never disagree; `DisplayName` is the label the connector's catalog publishes, or
  the one composed from the property's own name where it publishes none, and an allowed
  value's is what that value names (the environment, the API version) or the value itself;
  `DataType` follows from the values the property admits; `Phase` is the one the catalog
  records for that member and otherwise the one that follows who supplies the value
  (`crate::state::supplied_at_credential_phase`); `Order` is the position the connector's own
  catalog lists the property at (`crate::state::ordered`, filled for a connector's own create
  properties and for nothing a connector publishes no position for); `DocumentationUrl` is
  the page that catalog records for the property (`crate::state::documented`); `Format` is the
  template that catalog records the value is written into, reported for the properties it
  records one for and for no other, and carried across from a registration's own declaration
  (`ConnectorProperty$Format`) for a type an account registered; and
  `Validations` is the empty list for a property whose value has no form of its own, an
  address, an ARN and a tenant key being the ones that have; `Reference` is the create property
  the catalog records the descriptor's value is read from where the caller states none under its
  own key (`crate::state::PropertySpec::referencing`, reported for a driver's option for the
  database or the schema a job works in and for nothing the catalog records no reference for);
  and `Updatable` is whether a later update may still rewrite the value
  (`crate::state::PropertySpec::fixed_once_created`, reported for a value the service itself
  fills in for its own authorization exchange and for nothing the catalog records it of).

## The compute-environment members the connection-type document carries beside the modelled ones

`ComputeEnvironmentConfiguration$ConnectionPropertyExclusions`

- **What AWS does**: `DescribeConnectionType` answers a compute environment's configuration with
  the create properties that environment takes under no key of its own — the ones the driver it
  loads for the connector addresses under none — beside the keys it renames. The snapshot
  declares no such member, and declares no `__type` on this shape either (see the type
  discriminator above).
- **Where it is filled**: the catalog's own builder
  (`crate::state::ConnectionFamily::compute_environment_configurations`), from the connector's
  published configuration of that environment (`crate::state::EnvironmentProfile`); an
  environment that takes every create property states no exclusion at all rather than an empty
  list.

`tests/all/connection_type_compute_environment_catalog.rs` pins both members on the wire, over a
table of connectors and environments.

## The capability flags of a connection type

`Capabilities$SupportsCatalogFederation`, `Capabilities$SupportsCustomHttpProxy`,
`Capabilities$SupportsServiceManagedAuthorization`, `Capabilities$SupportsResourceRetrieval`

- **What AWS does**: both connection-type reads answer the supported authentication types,
  data operations and compute environments beside the first three flags, which a client reads
  to learn whether a connection of the type can be queried through a federated catalog,
  routed through a proxy of the caller's, or authorized by the service itself. The fourth
  states whether the connector retrieves the resources of its source — the entities reachable
  through it: BOTH reads publish it for every connection type they answer, a LISTING's brief
  for every type it lists and a READ for the type it answers, from the one value the catalog
  records for that type. The recorded catalog carries exactly these four and no other flag, so
  nothing else is declared here.
- **Where they are filled**: `crate::state::reported_capabilities` for the three every such
  document carries, from the values the catalog records for THAT type (its own row in
  `crate::state::CONNECTION_TYPE_CATALOG`, or the registration of a custom connector);
  `crate::state::listed_capabilities` for the fourth, from that same row, on a listing's brief
  and on a read of one type alike — `crate::state::registered_connector_capabilities` is the
  same filler named for a read of a REGISTERED type — see their own documentation.

## The publication of a connection type on a read of ONE type

`DescribeConnectionTypeResponse$DisplayName`, `$Vendor`, `$Categories`, `$LogoUrl`,
`$DocumentationUrl`, `$ConnectorAuthenticationConfiguration`

- **What AWS does**: the five members the modelled `ConnectionTypeBrief` binds for a LISTING
  of the connection types are answered for a read of ONE type as well, and a read of a type
  an account registered additionally answers the authentication the connector declared,
  which is the declaration the credential descriptors are composed from.
- **Where they are filled**: the catalog's display-name table
  (`crate::state::connection_type_display_name`) for the name, the type's own catalog row
  (`crate::state::ConnectionTypeEntry`) for the vendor id and the category tokens,
  `crate::state::connection_type_documentation_url` for the documentation page,
  `crate::state::connection_type_logo_url` for the logo, and the stored registration for the
  declaration. Both reads compose them from the one summary
  (`crate::state::ConnectionTypeSummary`), so neither can publish the type differently.

## Where the service's documentation describes a connection type

`ConnectionTypeBrief$DocumentationUrl`

- **What AWS does**: a listing of the connection types answers, for a type whose connector the
  service maintains and therefore documents itself, the section of its own
  connection-properties documentation that describes what a connection of the type is
  configured with, as the host-free PATH of that page; for a connector the source's own vendor
  publishes and documents it answers none. The snapshot binds no such member.
- **Where it is filled**: `crate::state::connection_type_documentation_url`, from the type's own
  name, for the types whose catalog row publishes the connector under this service's own vendor
  id.

## The catalog, database and resource identity the catalog answers with

`Table$CatalogIdentifier`, `Table$DatabaseId`, `Table$IsRowFilteringEnabled`,
`Database$CatalogIdentifier`, `Database$DatabaseId`, `Catalog$CatalogIdentifier`,
`Catalog$CatalogType`, `Blueprint$Version`, `JobRun$ExecutionArguments`, `Session$Timeout`

- **What AWS does**: every read of a Data Catalog table attributes it to the
  catalog that owns it and to the id the catalog assigned the database it is in, and reports
  whether a row-level filter is in force on it; a read of ONE database attributes it the same
  way, while a LISTING of databases answers each element with the members the snapshot declares
  and neither of the two — so the two members travel with the table listing and with the
  single-database read, and not with the database listing; a read of a catalog reports the
  identifier a
  client keys on beside the id, and the KIND of catalog it is; a blueprint registration
  reports the version of the definition it holds; every read of a job run reports the
  arguments its START supplied beside the job's own defaults; and a read of a session reports
  the timeout the create named beside the idle one. The snapshot binds none of these ten
  members.
- **Where they are declared**: `src/ops/types/recorded_catalog_shapes.rs`, which holds the ONE
  `Table`, `Database`, `Catalog`, `Blueprint`, `JobRun`, `Session`, `PrincipalPermissions` and
  `ErrorDetail` type of this crate. The module is DECLARED from `src/ops/types_local/mod.rs`
  (reached as `crate::service::types_local`), not from the `@generated` `types/mod.rs`, which
  a model update rewrites with only the modules the generator rendered; the generated
  `shared_types.rs` re-exports each type, so every module rendered against the snapshot
  resolves it through `types/mod.rs` as before.
- **Where they are filled**: `crate::state::catalog`'s projections — `TableEntry::to_table`
  and `DatabaseEntry::to_database` for the table and database identity (the `DatabaseId` is
  read off the database the table belongs to, so the two reads cannot disagree),
  `DatabaseEntry::to_listed_database` for the element of a database LISTING, which is the same
  projection without the two members that read does not carry — and
  `CatalogEntry::to_catalog` for the catalog's — plus `BlueprintEntry::to_blueprint`,
  `JobRunEntry::to_job_run` and `SessionEntry::to_session`.

`tests/all/catalog_identity.rs` and `tests/all/catalog_projections.rs` pin the table and
database identity on the wire — including the elements a database listing answers with, which
`tests/all/database_listing.rs` reads against the single-database read of the same record —
`tests/all/started_run_and_session_configuration.rs` the run's
arguments and the session's timeout, and `tests/all/data_catalog.rs` the catalog's own
members.

## The catalog-wide export setting and the encryption of the export configuration write

`PutDataCatalogExportConfigurationInput$ExportSetting`,
`PutDataCatalogExportConfigurationInput$EncryptionConfiguration`

- **What AWS does**: the write takes the export setting for the data catalog as a WHOLE beside
  the three per-export structures the snapshot binds, and its recorded refusals name that
  member: a put that states no setting is refused `InvalidInputException` with "ExportSetting is
  required.", and a put whose setting is outside the value set `ExportSetting` declares is
  refused with the constraint clause at the member path `exportSetting` naming that set. The
  snapshot binds only `Assets`, `Lineage` and `DataQuality`, each carrying its own
  `S3TablesExport`. It takes the ENCRYPTION of the exported data the same way — at the top of
  the request, beside the `EncryptionConfiguration` the snapshot nests inside
  `S3TablesConfiguration` — and a recorded second write that names an encryption the export's
  table bucket does not use is refused `ConflictException`, which is a comparison the service
  can make only if the directive the request carried reached it.
- **Where it is declared**: `src/ops/types/recorded_catalog_shapes.rs`, which holds the ONE
  `PutDataCatalogExportConfigurationInput` of this crate; the generated
  `src/ops/types/put_data_catalog_export_configuration_types.rs` re-exports it (and its
  schema) in place of the declaration the generator rendered there, so `use super::types::*`
  in the handler resolves it exactly as before. The input is DESERIALIZED, which is why the
  overlay declares both members rather than the hand-written schema module.
- **Where it is read**: `crate::state::DataCatalogExportConfigurationEntry::apply_put` applies
  the setting to every export of the catalog, an export whose own setting the request also
  states taking that one; `crate::ops::put_data_catalog_export_configuration` reads it as one of
  the four places a request may state the setting it requires. The value set is the overlay's,
  so the boundary refuses a value outside it exactly as it refuses one at a per-export member.
  The encryption is read through `crate::state::requested_export_encryption`, the ONE accessor
  that knows both member names it may arrive under, by the write that compares it with the
  export's table bucket and by the record that stores it.

`tests/all/data_catalog_export_setting_required.rs` pins the requirement, the refusal of a
value outside the set, and what a catalog-wide setting writes;
`tests/all/data_catalog_export_directive_members.rs` pins what each member name of the
directive writes, and the refusal of a write that disagrees with the export's table bucket
under either of them.

## The connector types a connection may be created with

`ConnectionType`'s `ADYEN`, `AIRSHIP`, `AMPLITUDE`, `ANTHROPIC` and `APOLLO` members, the
lakehouse and table-catalog members `DATABRICKS`, `DATABRICKSICEBERGRESTCATALOG`,
`ICEBERGRESTCATALOG`, `REDSHIFT`, `SNOWFLAKE`, `SNOWFLAKEICEBERGRESTCATALOG`,
`WORKDAYICEBERGRESTCATALOG` and `WORKDAYLDQ`, the federated-store members
`HORTONWORKSHIVE`, `MSK`, `NEPTUNE` and `REDIS`, the ninety-five REST-integration members
from `AMPLITUDE-EXPERIMENT` to `ZUORA`, and the `ConnectionInput` restated around them

- **What AWS does**: `ConnectionInput$ConnectionType` admits the connector types the service
  currently offers, which is the set its own connection-type catalog publishes — a create naming
  one of the connectors reached with a key or a token the vendor issues, one of the lakehouse
  and table-catalog connectors, one of the stores a federated catalog queries, or one of the
  applications read over the provider's own REST API, is served, and a read of that type answers
  its published configuration. The snapshot's enum was taken before those connectors were
  published, so it declares 91 values and none of these. The names of the eight lakehouse and
  table-catalog connectors are the ones the sibling `com.amazonaws.datazone` model's
  `GlueConnectionType` enum (the Glue connection type a connection of that service is backed by)
  and its `ConnectionType` enum carry. The names of the federated stores and of the REST
  integrations are the ones the recorded connection-type walk reads and AWS answers a connector
  catalog for. Two REST integrations carry a hyphen in the value they are named by
  (`AMPLITUDE-EXPERIMENT`, `LEMON-SQUEEZY`), which an enum member name may not, so each is
  declared under the member name that value spells with an underscore and carries the hyphenated
  value as its `enumValue`.
- **Where they are declared**: the overlay restates the enum with the snapshot's own values and
  adds these, and restates `ConnectionInput` against the snapshot's own members, targets
  and constraint traits so the member can target it. `shared_types.rs` names the overlay on
  `ConnectionInput`'s derive for that reason, and `CONNECTION_TYPE_VALUES` carries the same set.
- **Where they are served**: `crate::state::CONNECTION_TYPE_CATALOG` holds a row per connector and
  `crate::state::CONNECTOR_PROFILES` its own published configuration — the base address its API is
  reached at, the keys its credential map is keyed by and the environments its connector is
  configured in — which is what both connection-type reads answer and what
  `crate::state::unpublished_credential_keys` holds a create's inline credentials to. A REST
  integration's row is composed from its name alone
  (`crate::state::published_rest_connectors`), because the catalog publishes such a connector by
  the protocol it speaks. The crate's tests keep the catalog and the value set one set
  (`tests/all/connection_type_catalog.rs`),
  `tests/all/connection_type_vendor_keyed_connectors.rs` pins what a read of each of the
  key-and-token connectors answers,
  `tests/all/connection_type_lakehouse_connectors.rs` what a read of each lakehouse and
  table-catalog connector answers, and
  `tests/all/connection_type_rest_integration_catalog.rs` what a read of a REST integration and
  of a federated store answers, beside the refusal a name no connector is published under still
  gets.

## The zone a data quality evaluation configuration's schedule is interpreted in

`GetDataQualityEvaluationConfigResponse$ScheduleExpressionTimezone`,
`UpdateDataQualityEvaluationConfigResponse$ScheduleExpressionTimezone`

- **What AWS does**: both answers that report a configuration's `ScheduleExpression` — the read
  and the update's own response — report the zone that expression is interpreted in beside it,
  recorded in the `simparity-wire-aws-v1` wire fixtures
  (`glue-data-quality-evaluation-config-lifecycle`, steps `task#7`, `task#10` and `task#11`),
  where a configuration created without naming a zone reports `UTC`. The steps of
  `glue-data-quality-evaluation-config-partial-update-lifecycle` that answer a configuration
  with NO schedule carry no such member, so the zone accompanies the expression rather than
  every answer.
- **What the snapshot declares**: both response shapes with eighteen members ending at
  `AdditionalDataSources` and no `ScheduleExpressionTimezone`; neither reader of a
  configuration declares it.
- **Where they are declared**: `src/ops/types/get_data_quality_evaluation_config_types.rs` and
  `.../update_data_quality_evaluation_config_types.rs`, whose output structures carry their
  schema and serializer from `types/recorded_catalog_members.rs` — both shapes are answered and
  never read back off the wire, which is the route that module exists for.
- **What backs it**: `crate::state::DataQualityEvaluationConfigEntry::schedule_expression_timezone`,
  held beside the expression it belongs to and set whenever a create or an update states a
  schedule. No member of either request names a zone in this snapshot, so a stored schedule is
  interpreted in `crate::state::DEFAULT_EVALUATION_CONFIG_SCHEDULE_TIMEZONE` — the zone the
  expression's own documentation states it is written in — and a configuration with no schedule
  holds none.

`tests/all/data_quality_evaluation_config_role_precondition.rs` pins both halves: the zone on
the wire for each form a schedule takes, through the read and the update alike, and its absence
from a configuration that runs on no schedule.

## The automatic release channel a job sits on, and the synchronization of its artifacts

`Job$CurrentGlueVersion`, `JobRun$UpgradeAnalysisMetadata` (and the
`UpgradeAnalysisMetadata` shape it targets), `SourceControlDetails$LastSyncTimestamp`

- **What AWS does**: a job configured with `GlueVersion=auto` names no runtime of its own, so a
  read of it reports the release it is RUNNING beside the channel it sits on and beside the
  assessment of its upgrade (`Job$AutoUpgradeMetadata`, which the snapshot does declare); a read
  of a RUN of such a job reports the assessment that run was observed under — the analysis, the
  release the run ran on and the code it ran. A read of a job whose artifacts are managed in a
  remote repository reports WHEN the last synchronization between the two ran, beside the commit
  it was brought up to date with (`LastCommitId`, which the snapshot does declare) — and it
  reports that instant as a STRING of whole milliseconds since the epoch, which is why the
  overlay targets a string shape for it rather than the `TimestampValue` the snapshot's own
  instant members target (those stay the epoch-seconds JSON number this protocol serialises a
  timestamp as). The snapshot binds none of these three members.
- **Where they are declared**: `Job` and `SourceControlDetails` in
  `src/ops/types/shared_types.rs`, each naming the overlay on its derive;
  `UpgradeAnalysisMetadata` beside the `JobRun` that targets it in
  `src/ops/types/recorded_catalog_shapes.rs`, which the generated `shared_types.rs`
  re-exports with the other shapes of that module.
- **Where they are filled**: `crate::state::JobEntry::to_job` for the current release, read off
  `crate::state::JobEntry::current_glue_version` — the ONE reading of which release such a
  definition runs, which a RUN of it reports as the release it ran on, so the two can never
  disagree; `crate::state::JobRunEntry::to_job_run` for the run's assessment, from the analysis
  that was observing the job when the run began; and
  `crate::state::JobEntry::synchronize_source_control`, the one place a synchronization in
  either direction is recorded, for the instant.

`tests/all/job_run_consumption_and_upgrade_metadata.rs` pins all three on the wire, over a
table of the releases a definition is switched onto the channel from and over both directions a
synchronization runs in; `tests/all/source_control_sync_instant_form.rs` pins the FORM the
synchronization instant is issued in, over a table of the directions, the coordinates and the
repository folders a synchronization runs with.

## The record a read of a job's upgrade ANALYSIS answers with

`GetJobUpgradeAnalysisResponse$createdOn`, `$lastModifiedOn`, `$currentVersion`, `$resultPath`,
`$encryptionSettings`, `$logConfiguration`, `$runConfiguration`, `$validationConfigurations`
(and the four structures the last four target)

- **What AWS does**: a read of one assessment answers the WHOLE record — the instants the
  analysis was created and last modified at, the release the job is RUNNING while the upgrade
  the assessment proposes has not been carried out, where the assessment writes its results, and
  the configuration blocks it runs under: its encryption, logging and run settings, and the data
  quality check it validates the upgrade against (`DataQualityCheckType`). The snapshot declares
  the shape with the identity, status, version and summary members alone.
- **Where they are declared**: `src/ops/types/recorded_job_upgrade_analysis_shapes.rs`, which
  holds the ONE `GetJobUpgradeAnalysisOutput` of this crate beside the four configuration
  structures its members target; the generated
  `src/ops/types/get_job_upgrade_analysis_types.rs` re-exports them (and the output's schema) in
  place of the declaration the generator rendered there, so `use super::types::*` in the handler
  resolves them exactly as before. The module is DECLARED from `src/ops/types_local/mod.rs`, for
  the reason stated there.
- **Where they are filled**: `crate::state::JobUpgradeAnalysis::to_upgrade_analysis_report`, the
  one projection of an assessment, from the stored record alone — the instants it keeps
  (`began_at` and `last_changed_at`, which every write to the record and every transition the
  clock makes due advances), the release it reads off
  `crate::state::JobUpgradeAnalysis::current_version` (the reading the definition's own current
  release is made by, stated over the analysis so a retired one reports it too), the location the
  definition stated for the service to write under
  (`crate::state::stated_upgrade_analysis_result_path`, else the service's own for the account,
  the Region and the analysis), and the check
  `crate::state::DATA_QUALITY_CHECK_TYPE_NONE` names.

`tests/all/job_upgrade_analysis_report_members.rs` pins every one of them on the wire, over a
table of the statuses an assessment reaches, the releases a definition is switched onto the
channel from and the two ways a definition states where its artefacts go, and across the delete
of the definition the assessment observed.

## After a model refresh

The hand-authored module's `mod` line is out of the generator's reach, so the crate keeps
building through it. What the op-stub generator does rewrite is
`src/ops/types/shared_types.rs`, and it renders every shape the overlay extends against the
snapshot alone — so a refresh of the snapshot leaves that one file to redo, which the compiler
points at ("field … does not correspond to any Smithy member"). Two kinds of declaration land
there, and each has its own repair:

- a shape DECLARED in a hand-authored module (`Table`, `Database`, `Catalog`, `Blueprint`,
  `JobRun`, `UpgradeAnalysisMetadata`, `Session`, `PrincipalPermissions`, `ErrorDetail` from
  `recorded_catalog_shapes`,
  `DataQualityEvaluationRunAdditionalRunOptions` from `recorded_data_quality_shapes`,
  and `GetJobUpgradeAnalysisOutput` with its four configuration structures from
  `recorded_job_upgrade_analysis_shapes`):
  drop the rendered declaration and leave the re-export of the local one in its place, beside
  that type's `*_SCHEMA`;
- a shape declared in `shared_types.rs` itself (`GlueTable`, `DataQualityGlueTable`,
  `Capabilities`, `RestConfiguration`, `ConnectorAuthenticationConfiguration`,
  `AuthenticationConfiguration`, `ConnectionInput`, `Job`, `SourceControlDetails`): put the
  `model = "smithy-model/local-additions.json"`
  argument the refresh dropped back on its `#[smithy_macros::smithy(...)]`, exactly as the
  per-operation modules carry it.

Then bring `local-additions.json` back into agreement with the refreshed snapshot: restate
whatever members it added to those shapes, and adopt the TARGET it now gives a member the
overlay restates, declaring that target shape here with its own type and constraint traits (an
enum with its whole value set). The overlay restates the snapshot and only ADDS to it, so an
entry that contradicts it is left out of the next generated file rather than merged.
`tests/all/overlay_declared_shape_members.rs` pins, over a table of these shapes, that each
projection still answers the snapshot's members and the overlay's added ones together.

`tests/all/data_quality_run_reported_members.rs` pins the data-source tag (and the resolved
`CatalogId` beside it) on the wire, `tests/all/connection_type_registration.rs` the
connection-type document of a registered type,
`tests/all/connection_type_descriptor_document.rs` the descriptor envelope, the capability
flags and the publication of both kinds of type, and
`tests/all/connection_type_published_descriptors.rs` the published prose, labels, value forms
and shape tags of that document, and
`tests/all/connection_type_published_property_form.rs` the position, form, documentation page
and value labels a connector's own catalog publishes per property. If the snapshot is ever
refreshed with
these members, the overlay declaration should give way to the modelled shape and each derive
should go back to naming the snapshot alone.
