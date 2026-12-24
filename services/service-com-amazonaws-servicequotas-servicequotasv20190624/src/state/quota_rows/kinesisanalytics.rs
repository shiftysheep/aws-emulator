// SPDX-License-Identifier: CC0-1.0

//! Amazon Managed Service for Apache Flink's published default-quota catalog, for the
//! `kinesisanalytics` service code.

use super::*;

/// Amazon Managed Service for Apache Flink's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `kinesisanalytics` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with and its
/// limit.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn kinesisanalytics_quotas() -> Vec<QuotaRow> {
    vec![
        // The applications of the account, which the recorded listing publishes as
        // adjustable.
        quota("Application count", 100.0).code("L-3729A2EF"),
        // The two SQL-application planes and the Apache Flink one, each at the limit the
        // recorded listing states for its own code: the parallelism of the input streams an
        // SQL application reads, and the processing units an application of each runtime may
        // use.
        quota(
            "Input Parallelism in input streams for SQL applications",
            64.0,
        )
        .code("L-59171AE6"),
        quota("SQL Kinesis Processing Units (KPUs)", 8.0).code("L-90BEDB9D"),
        quota("Apache Flink Kinesis Processing Units (KPUs)", 64.0).code("L-3A88E041"),
    ]
}
