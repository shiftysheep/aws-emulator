// SPDX-License-Identifier: CC0-1.0

//! The PLAN one field of a request is resolved by, copied out of the API's own records before
//! anything of the field runs: the resolver attached to the field, the steps a `PIPELINE`
//! resolver invokes, and the data source each of those steps calls.
//!
//! Everything here is READ off the stored records as they stand at the instant the field is
//! resolved, so a resolver or a data source an update repointed resolves the next field with
//! the configuration it carries now and not the one it carried when the request arrived.

use super::*;
use crate::service::graphql_api::merged_api;

/// The data source one step resolves against: its type, the name it is held under, and what a
/// step that CALLS it needs of its configuration — for a data source that IS a function, what
/// addresses that function; for one that is an event BUS, the bus its events go to; and, for
/// either, whose role the call is made under.
#[derive(Debug, Clone)]
pub(super) struct StepDataSource {
    pub(super) kind: String,
    pub(super) name: String,
    /// `DataSource$metricsConfig`: whether this data source OPTED IN to the enhanced
    /// data-source-level series, which decides whether it is reported under an API whose
    /// behavior is `PER_DATA_SOURCE_METRICS`
    /// ([`crate::service::graphql_api::enhanced_metrics`]).
    pub(super) metrics_config: Option<String>,
    /// "The Amazon Resource Name (ARN) for the Lambda function"
    /// (`LambdaDataSourceConfig$lambdaFunctionArn`), for a data source configured with one.
    pub(super) function_arn: Option<String>,
    /// `eventBridgeConfig.eventBusArn` of an `AMAZON_EVENTBRIDGE` data source, and `None` for
    /// every other type — which configures no bus.
    pub(super) event_bus_arn: Option<String>,
    /// "The Identity and Access Management (IAM) service role Amazon Resource Name (ARN) for
    /// the data source. The system assumes this role when accessing the data source"
    /// (`DataSource$serviceRoleArn`) — so it is the principal whose permissions admit the
    /// call a step makes.
    pub(super) service_role_arn: Option<String>,
    /// `dynamodbConfig.tableName` and `awsRegion` of an `AMAZON_DYNAMODB` data source: the
    /// table a step resolving against it calls, and the Region it is in. `None` for every
    /// other type, which configures no table.
    pub(super) table_name: Option<String>,
    pub(super) table_region: Option<String>,
    /// `dynamodbConfig.useCallerCredentials` — whether such a call is made under the CALLER's
    /// own credentials rather than under the data source's role.
    pub(super) use_caller_credentials: bool,
    /// `dynamodbConfig.versioned` and the retention window of the `deltaSyncConfig` beside it:
    /// whether the data source keeps the item versions AppSync's conflict detection compares,
    /// and how long the row a versioned delete leaves behind is retained
    /// ([`crate::service::graphql_api::dynamodb::versioned`]). `false` and `0` for every other
    /// type, which keeps no
    /// versions.
    pub(super) versioned: bool,
    pub(super) base_table_ttl: i64,
    /// `dynamodbConfig.deltaSyncConfig.deltaSyncTableName` and `deltaSyncTableTTL` beside it:
    /// the table every accepted write of a versioned data source logs its change to, and how
    /// long one such record is kept ([`crate::service::graphql_api::dynamodb::delta_sync`]).
    /// `None` and `0` for every
    /// other type, which logs nothing.
    pub(super) delta_sync_table: Option<String>,
    pub(super) delta_sync_table_ttl: i64,
    /// `httpConfig.endpoint` of an `HTTP` data source: the endpoint a step resolving against it
    /// sends its request to, and `None` for every other type — which configures none.
    pub(super) endpoint: Option<String>,
    /// The `endpoint` and `awsRegion` of an OpenSearch data source — `openSearchServiceConfig`
    /// of an `AMAZON_OPENSEARCH_SERVICE` one and `elasticsearchConfig` of the same offering
    /// under its old name: the domain a step resolving against it sends its request to, and the
    /// Region that request is signed for ([`crate::service::graphql_api::open_search`]). `None`
    /// for every other type,
    /// which configures no domain.
    pub(super) search_endpoint: Option<String>,
    pub(super) search_region: Option<String>,
    /// `httpConfig.authorizationConfig.authorizationType` and the `awsIamConfig` it carries:
    /// whether such a request is signed, and for which service and Region
    /// ([`crate::service::graphql_api::http_endpoint`]).
    pub(super) authorization_type: Option<String>,
    pub(super) signing_region: Option<String>,
    pub(super) signing_service_name: Option<String>,
    /// The `relationalDatabaseConfig` of a `RELATIONAL_DATABASE` data source: the source type
    /// it is reached through and, for the one the model declares, the endpoint settings of the
    /// cluster holding the database a step runs its statements against
    /// ([`crate::service::graphql_api::relational_database`]). `None` for every other type,
    /// which configures no
    /// database.
    pub(super) relational_source_type: Option<String>,
    pub(super) cluster_arn: Option<String>,
    pub(super) secret_arn: Option<String>,
    pub(super) database_name: Option<String>,
    pub(super) database_region: Option<String>,
}

/// The plan `resolver` is resolved by, over the definitions it is resolved FROM — the API's
/// own, or the ones a merge carried onto a Merged API, in which case `source` names the
/// source API the field came from.
///
/// One construction for both, so a merged field is resolved by exactly what resolves a field
/// of a standard API.
pub(super) fn planned(
    definitions: Definitions<'_>,
    resolver: &ResolverRecord,
    source: Option<merged_api::MergedSource>,
) -> ResolverPlan {
    ResolverPlan {
        arn: Some(resolver.arn.clone()),
        code: resolver.code.clone(),
        templates: Templates::of(
            resolver.request_mapping_template.as_deref(),
            resolver.response_mapping_template.as_deref(),
        ),
        data_source: step_data_source(definitions, resolver.data_source_name.as_deref()),
        data_source_name: resolver.data_source_name.clone(),
        functions: pipeline_steps(definitions, resolver),
        sync_config: resolver.sync_config.clone(),
        caching_config: resolver.caching_config.clone(),
        metrics_config: resolver.metrics_config.clone(),
        is_pipeline: resolver.kind == crate::state::PIPELINE_KIND,
        max_batch_size: resolver.max_batch_size,
        source,
    }
}

/// The data source `name` among `definitions`, or `None` when they hold none under that name.
///
/// Copied out of the record as it stands NOW, so a data source an update REPOINTED is called
/// with the configuration it carries at the moment the step runs.
pub(super) fn step_data_source(
    definitions: Definitions<'_>,
    name: Option<&str>,
) -> Option<StepDataSource> {
    let name = name?;
    definitions
        .data_sources
        .get(name)
        .map(|record: &DataSourceRecord| StepDataSource {
            kind: record.r#type.clone(),
            name: record.name.clone(),
            metrics_config: record.metrics_config.clone(),
            event_bus_arn: record
                .event_bridge_config
                .as_ref()
                .map(|config| config.event_bus_arn.clone()),
            function_arn: record
                .lambda_config
                .as_ref()
                .map(|config| config.lambda_function_arn.clone()),
            service_role_arn: record.service_role_arn.clone(),
            table_name: record
                .dynamodb_config
                .as_ref()
                .map(|config| config.table_name.clone()),
            table_region: record
                .dynamodb_config
                .as_ref()
                .map(|config| config.aws_region.clone()),
            use_caller_credentials: record
                .dynamodb_config
                .as_ref()
                .is_some_and(|config| config.use_caller_credentials),
            versioned: record
                .dynamodb_config
                .as_ref()
                .is_some_and(|config| config.versioned),
            base_table_ttl: record
                .dynamodb_config
                .as_ref()
                .and_then(|config| config.delta_sync_config.as_ref())
                .map_or(0, |delta| delta.base_table_ttl),
            delta_sync_table: record
                .dynamodb_config
                .as_ref()
                .and_then(|config| config.delta_sync_config.as_ref())
                .and_then(|delta| delta.delta_sync_table_name.clone()),
            delta_sync_table_ttl: record
                .dynamodb_config
                .as_ref()
                .and_then(|config| config.delta_sync_config.as_ref())
                .map_or(0, |delta| delta.delta_sync_table_ttl),
            endpoint: record
                .http_config
                .as_ref()
                .and_then(|config| config.endpoint.clone()),
            search_endpoint: record
                .open_search_service_config
                .as_ref()
                .map(|config| config.endpoint.clone())
                .or_else(|| {
                    record
                        .elasticsearch_config
                        .as_ref()
                        .map(|config| config.endpoint.clone())
                }),
            search_region: record
                .open_search_service_config
                .as_ref()
                .map(|config| config.aws_region.clone())
                .or_else(|| {
                    record
                        .elasticsearch_config
                        .as_ref()
                        .map(|config| config.aws_region.clone())
                }),
            authorization_type: record
                .http_config
                .as_ref()
                .and_then(|config| config.authorization_config.as_ref())
                .map(|authorization| authorization.authorization_type.clone()),
            signing_region: record
                .http_config
                .as_ref()
                .and_then(|config| config.authorization_config.as_ref())
                .and_then(|authorization| authorization.aws_iam_config.as_ref())
                .and_then(|iam| iam.signing_region.clone()),
            signing_service_name: record
                .http_config
                .as_ref()
                .and_then(|config| config.authorization_config.as_ref())
                .and_then(|authorization| authorization.aws_iam_config.as_ref())
                .and_then(|iam| iam.signing_service_name.clone()),
            relational_source_type: record
                .relational_database_config
                .as_ref()
                .and_then(|config| config.relational_database_source_type.clone()),
            cluster_arn: rds_endpoint(record)
                .and_then(|endpoint| endpoint.db_cluster_identifier.clone()),
            secret_arn: rds_endpoint(record)
                .and_then(|endpoint| endpoint.aws_secret_store_arn.clone()),
            database_name: rds_endpoint(record)
                .and_then(|endpoint| endpoint.database_name.clone()),
            database_region: rds_endpoint(record)
                .and_then(|endpoint| endpoint.aws_region.clone()),
        })
}

/// The `relationalDatabaseConfig.rdsHttpEndpointConfig` of `record`, which is how a
/// `RELATIONAL_DATABASE` data source of the one source type the model declares is reached
/// ("Amazon RDS HTTP endpoint settings"), and `None` for a record carrying none.
pub(super) fn rds_endpoint(record: &DataSourceRecord) -> Option<&crate::ops::types::RdsHttpEndpointConfig> {
    record
        .relational_database_config
        .as_ref()?
        .rds_http_endpoint_config
        .as_ref()
}

/// The steps a `PIPELINE` resolver invokes, in the order its `pipelineConfig` names them.
///
/// A function the API no longer holds contributes a step with no definition, which is
/// reported as a step that could not run rather than skipped: the pipeline names it.
///
/// At most one step past [`MAX_PIPELINE_STEPS`] is built, so a stored pipeline naming more of
/// them than any AppSync pipeline holds costs nothing to read and is reported as the bound it
/// met ([`Execution::run`]) rather than run with the steps that fit.
pub(super) fn pipeline_steps(definitions: Definitions<'_>, resolver: &ResolverRecord) -> Vec<PipelineStep> {
    resolver
        .pipeline_config
        .as_ref()
        .and_then(|pipeline| pipeline.functions.clone())
        .unwrap_or_default()
        .iter()
        .take(MAX_PIPELINE_STEPS.saturating_add(1))
        .map(|function_id| match definitions.functions.get(function_id) {
            Some(function) => PipelineStep {
                name: function.name.clone(),
                code: function.code.clone(),
                templates: Templates::of(
                    function.request_mapping_template.as_deref(),
                    function.response_mapping_template.as_deref(),
                ),
                data_source: step_data_source(definitions, Some(&function.data_source_name)),
                sync_config: function.sync_config.clone(),
                max_batch_size: function.max_batch_size,
            },
            None => PipelineStep {
                name: function_id.clone(),
                code: None,
                templates: None,
                data_source: None,
                sync_config: None,
                max_batch_size: 0,
            },
        })
        .collect()
}
