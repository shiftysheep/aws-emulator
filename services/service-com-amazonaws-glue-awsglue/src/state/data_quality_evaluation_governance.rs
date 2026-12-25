// SPDX-License-Identifier: CC0-1.0

//! Whether the Data Catalog resource a data quality EVALUATION CONFIGURATION applies to may
//! be read at all — by the caller registering it, and by the ROLE its evaluations are
//! performed as.
//!
//! A configuration is a STANDING INSTRUCTION: it names a catalog, a database or a table, and
//! every run of it reads that resource's definition "as the IAM role that evaluations
//! assume" (`CreateDataQualityEvaluationConfigRequest$Role`). A Data Catalog resource is
//! governed by Lake Formation, so there are two distinct principals to decide about:
//!
//! * the CALLER, which performs the registration itself, and
//! * the configuration's `Role`, which performs every read the configuration exists to make.
//!
//! The second is the one a grant to the caller says nothing about: a role Lake Formation
//! does not let describe the resource in scope reads nothing of it, however much the caller
//! holds, so a configuration pointed at such a resource would be scheduled against a table
//! its evaluations cannot read. Both decisions are grounded in what Lake Formation ANSWERED
//! ([`super::lake_formation`]), and an emulator with no Lake Formation to ask decides
//! nothing and refuses nothing.
//!
//! WHICH resource is decided on is what `Level` says ([`evaluation_scope`]): a `TABLE`-level
//! configuration applies to the one table `TableNamePattern` names, a `DATABASE`-level one to
//! the tables of `DatabaseName`, and a `CATALOG`-level one names no database or table of its
//! own — so there is no one resource to decide it on, and each table it later evaluates is
//! still read under the permissions held on that table.
//!
//! Stated once here because both writes that point a configuration at Data Catalog resources
//! — the create, and the update that repoints one — ask exactly this question.

use super::*;

use crate::ops::types::{
    DataQualityEvaluationConfigDataSource, DataQualityEvaluationConfigGlueTables,
};

/// The two `DataQualityEvaluationConfigLevel` values that name a Data Catalog resource of
/// their own, spelled as the modelled enum spells them
/// (`smithy_query shape=DataQualityEvaluationConfigLevel`).
pub const TABLE_LEVEL: &str = "TABLE";
pub const DATABASE_LEVEL: &str = "DATABASE";

/// The ONE Data Catalog resource a configuration is decided on: the table a `TABLE`-level
/// configuration applies to, or the database a `DATABASE`-level one does.
///
/// Both names travel as the REQUEST spelled them, because they are what a refusal states;
/// the matching against what a principal holds folds them the way the catalog stores them
/// ([`super::fold_name`], inside [`super::lake_formation::CatalogPermissions`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvaluationScope<'a> {
    /// A configuration over the one table `table` of the database `database`.
    Table {
        /// The database holding the table.
        database: &'a str,
        /// The table the configuration applies to.
        table: &'a str,
    },
    /// A configuration over every table of the database `database`.
    Database {
        /// The database the configuration applies to.
        database: &'a str,
    },
}

/// The Data Catalog resource a configuration at `level` over `tables` is decided on, or
/// `None` when it names none: a `CATALOG`-level configuration, or one whose `GlueTables`
/// leaves out the name its level is decided on (both members are optional on the modelled
/// `DataQualityEvaluationConfigGlueTables`).
#[must_use]
pub fn evaluation_scope<'a>(
    level: &str,
    tables: &'a DataQualityEvaluationConfigGlueTables,
) -> Option<EvaluationScope<'a>> {
    let database = tables.database_name.as_deref()?;
    match level {
        TABLE_LEVEL => Some(EvaluationScope::Table {
            database,
            table: tables.table_name_pattern.as_deref()?,
        }),
        DATABASE_LEVEL => Some(EvaluationScope::Database { database }),
        _ => None,
    }
}

impl EvaluationScope<'_> {
    /// Whether what `held` carries covers reading this resource's metadata: a permission on
    /// the table itself for a table, and one on the database or on a resource inside it for
    /// a database ([`super::lake_formation::CatalogPermissions`] states which grants each
    /// question counts).
    #[must_use]
    pub fn describable_by(&self, held: &lake_formation::CatalogPermissions) -> bool {
        match self {
            Self::Table { database, table } => held.may_describe_table(database, table),
            Self::Database { database } => held.may_describe_database(database),
        }
    }

    /// What a CALLER that Lake Formation does not let describe this resource is refused
    /// with: the sentence every governed metadata read is refused with, naming the resource
    /// the `Describe` was required on.
    #[must_use]
    pub fn caller_refusal(&self) -> String {
        match self {
            Self::Table { table, .. } => messages::insufficient_lake_formation_describe_table(table),
            Self::Database { database } => messages::insufficient_lake_formation_describe(database),
        }
    }

    /// What a configuration whose `Role` does not hold `DESCRIBE` on this resource is
    /// refused with: the sentence naming the role, the resource and the permission it was
    /// missing ([`messages::evaluation_config_role_lacks_describe_on_table`]).
    #[must_use]
    pub fn role_refusal(&self, role_arn: &str) -> String {
        match self {
            Self::Table { database, table } => {
                messages::evaluation_config_role_lacks_describe_on_table(role_arn, database, table)
            }
            Self::Database { database } => {
                messages::evaluation_config_role_lacks_describe_on_database(role_arn, database)
            }
        }
    }
}

/// Why the evaluations of a configuration at `level` over `data_source`, performed as
/// `role`, could not read the Data Catalog resource in scope — `None` when nothing stands in
/// their way, when the configuration names no one resource, or when Lake Formation said
/// nothing at all.
///
/// The answer is the whole refusal SENTENCE, so the operation that asked answers it under
/// its own modelled `AccessDeniedException` and nothing is written. `role` is read the way
/// every caller-supplied execution role in this crate is ([`glue_role_reference`]): a role
/// name and a role ARN name the same role, and the ARN is the form a Lake Formation grant
/// names it by, so the ARN is both what is asked about and what the refusal states.
///
/// Awaited with NO guard on this service's store held, for
/// [`super::lake_formation::role_catalog_permissions`]'s reason.
pub async fn evaluation_role_describe_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    level: &str,
    data_source: &DataQualityEvaluationConfigDataSource,
    role: &str,
) -> Option<String> {
    let tables = data_source.glue_tables.as_ref()?;
    let scope = evaluation_scope(level, tables)?;
    let role_arn = glue_role_reference(role).arn;
    let held =
        lake_formation::role_catalog_permissions(ctx, region, &tables.catalog_id, &role_arn).await?;
    (!scope.describable_by(&held)).then(|| scope.role_refusal(&role_arn))
}
