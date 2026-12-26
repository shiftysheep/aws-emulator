// SPDX-License-Identifier: CC0-1.0

//! The `QueryExecution` shape as the WIRE carries it.
//!
//! A read of an execution whose results Athena keeps in its own storage reports the PRIORITY
//! the query was scheduled at (`Priority`) beside the modelled members — but the on-disk model
//! declares no such member on `QueryExecution`, so the shape cannot be declared through
//! `#[smithy_macros::smithy(shape = ...)]` at all (see `types::recorded_member_wire` for why,
//! and for what the macros below emit in the derive's place).
//!
//! The shape lives HERE, in a file no model refresh writes, rather than beside the other shapes
//! several operations reach (`types::shared_types`, which is rendered from the model and
//! rewritten whenever the model is refreshed): a declaration that has to carry a member the
//! model does not have cannot survive in a generated file. `types/mod.rs` re-exports this
//! module like every other, so `QueryExecution` resolves unchanged wherever it is named.
//!
//! This shape is never an operation INPUT — no operation takes one, and what a submission
//! carries is its own input shape — so no value of it is measured by the framework's validating
//! walk. Each member whose target shape declares a bound still names its own trait map below,
//! exactly as the derive would emit it, so the shape keeps carrying the model's constraints if
//! an operation ever takes one. What the recorded member CARRIES is not decided here: it follows
//! from where the execution's results are held
//! ([`crate::state::QueryExecutionRecord::to_query_execution`]).
#![allow(unused_imports)]

use super::*;

/// `QueryExecutionId`'s constraint traits, as the codegen captures them: the `@length` and the
/// `@pattern` its target shape declares
/// (`smithy_query(query="shape", shape="com.amazonaws.athena#QueryExecution")`).
#[allow(non_upper_case_globals)]
static M_QUERY_EXECUTION_ID_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| {
        let mut m = ::aws_smithy_schema::TraitMap::new();
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::LengthTrait::new(Some(1), Some(128)),
        ));
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::PatternTrait::new(r"^\S+$"),
        ));
        m
    });

/// `QueryString`'s constraint traits, for `Query`: the `@length` it declares.
#[allow(non_upper_case_globals)]
static M_QUERY_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| {
        let mut m = ::aws_smithy_schema::TraitMap::new();
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::LengthTrait::new(Some(1), Some(262_144)),
        ));
        m
    });

/// `WorkGroupName`'s constraint traits, for `WorkGroup`: the `@pattern` it declares.
#[allow(non_upper_case_globals)]
static M_WORK_GROUP_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| {
        let mut m = ::aws_smithy_schema::TraitMap::new();
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::PatternTrait::new(
                r"^[a-zA-Z0-9._-]{1,128}$",
            ),
        ));
        m
    });

/// `ExecutionParameters`'s constraint traits: the `@length` bounding how many values the list
/// may carry.
#[allow(non_upper_case_globals)]
static M_EXECUTION_PARAMETERS_TRAITS: ::std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    ::std::sync::LazyLock::new(|| {
        let mut m = ::aws_smithy_schema::TraitMap::new();
        m.insert(::std::boxed::Box::new(
            ::aws_smithy_schema_server::constraints::LengthTrait::new(Some(1), None),
        ));
        m
    });

/// One instance of a query execution as the wire carries it: the modelled members, plus
/// `Priority`.
///
/// Member set, order and requiredness from
/// `smithy_query(query="shape", shape="com.amazonaws.athena#QueryExecution")`, plus `Priority`,
/// which is RECORDED BEHAVIOUR rather than modelled. `Priority` is declared `out`: the service
/// derives it from the execution itself and only ever REPORTS it, so nothing a request carries
/// can set it.
#[derive(Debug, Clone, Default)]
pub struct QueryExecution {
    pub query_execution_id: Option<String>,
    pub query: Option<String>,
    pub statement_type: Option<String>,
    pub managed_query_results_configuration: Option<ManagedQueryResultsConfiguration>,
    pub result_configuration: Option<ResultConfiguration>,
    pub result_reuse_configuration: Option<ResultReuseConfiguration>,
    pub query_execution_context: Option<QueryExecutionContext>,
    pub status: Option<QueryExecutionStatus>,
    pub statistics: Option<QueryExecutionStatistics>,
    pub work_group: Option<String>,
    pub engine_version: Option<EngineVersion>,
    pub execution_parameters: Option<Vec<String>>,
    pub substatement_type: Option<String>,
    pub query_results_s3_access_grants_configuration:
        Option<QueryResultsS3AccessGrantsConfiguration>,
    pub engine_configuration: Option<EngineConfiguration>,
    pub compatibility_result: Option<CompatibilityResult>,
    pub compatibility_context: Option<CompatibilityContext>,
    pub priority: Option<String>,
}

ath_schema_and_codec!(
    QueryExecution,
    QUERY_EXECUTION_SCHEMA,
    "com.amazonaws.athena#QueryExecution",
    "com.amazonaws.athena",
    "QueryExecution",
    (
        M_QUERY_EXECUTION_ID,
        query_execution_id,
        "QueryExecutionId",
        0,
        opt,
        traits(M_QUERY_EXECUTION_ID_TRAITS),
        string
    ),
    (
        M_QUERY,
        query,
        "Query",
        1,
        opt,
        traits(M_QUERY_TRAITS),
        string
    ),
    (
        M_STATEMENT_TYPE,
        statement_type,
        "StatementType",
        2,
        opt,
        string
    ),
    (
        M_MANAGED_QUERY_RESULTS_CONFIGURATION,
        managed_query_results_configuration,
        "ManagedQueryResultsConfiguration",
        3,
        opt,
        struct_of(ManagedQueryResultsConfiguration)
    ),
    (
        M_RESULT_CONFIGURATION,
        result_configuration,
        "ResultConfiguration",
        4,
        opt,
        struct_of(ResultConfiguration)
    ),
    (
        M_RESULT_REUSE_CONFIGURATION,
        result_reuse_configuration,
        "ResultReuseConfiguration",
        5,
        opt,
        struct_of(ResultReuseConfiguration)
    ),
    (
        M_QUERY_EXECUTION_CONTEXT,
        query_execution_context,
        "QueryExecutionContext",
        6,
        opt,
        struct_of(QueryExecutionContext)
    ),
    (
        M_STATUS,
        status,
        "Status",
        7,
        opt,
        struct_of(QueryExecutionStatus)
    ),
    (
        M_STATISTICS,
        statistics,
        "Statistics",
        8,
        opt,
        struct_of(QueryExecutionStatistics)
    ),
    (
        M_WORK_GROUP,
        work_group,
        "WorkGroup",
        9,
        opt,
        traits(M_WORK_GROUP_TRAITS),
        string
    ),
    (
        M_ENGINE_VERSION,
        engine_version,
        "EngineVersion",
        10,
        opt,
        struct_of(EngineVersion)
    ),
    (
        M_EXECUTION_PARAMETERS,
        execution_parameters,
        "ExecutionParameters",
        11,
        opt,
        traits(M_EXECUTION_PARAMETERS_TRAITS),
        list_of_string
    ),
    (
        M_SUBSTATEMENT_TYPE,
        substatement_type,
        "SubstatementType",
        12,
        opt,
        string
    ),
    (
        M_QUERY_RESULTS_S3_ACCESS_GRANTS_CONFIGURATION,
        query_results_s3_access_grants_configuration,
        "QueryResultsS3AccessGrantsConfiguration",
        13,
        opt,
        struct_of(QueryResultsS3AccessGrantsConfiguration)
    ),
    (
        M_ENGINE_CONFIGURATION,
        engine_configuration,
        "EngineConfiguration",
        14,
        opt,
        struct_of(EngineConfiguration)
    ),
    (
        M_COMPATIBILITY_RESULT,
        compatibility_result,
        "CompatibilityResult",
        15,
        opt,
        struct_of(CompatibilityResult)
    ),
    (
        M_COMPATIBILITY_CONTEXT,
        compatibility_context,
        "CompatibilityContext",
        16,
        opt,
        struct_of(CompatibilityContext)
    ),
    (M_PRIORITY, priority, "Priority", 17, out, recorded(string)),
);
