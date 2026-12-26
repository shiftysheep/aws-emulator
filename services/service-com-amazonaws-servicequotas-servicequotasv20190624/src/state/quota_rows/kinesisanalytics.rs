// SPDX-License-Identifier: CC0-1.0

//! Amazon Managed Service for Apache Flink's published default-quota catalog, for the
//! `kinesisanalytics` service code.

use super::*;

/// Amazon Managed Service for Apache Flink's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `kinesisanalytics` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn kinesisanalytics_quotas() -> Vec<QuotaRow> {
    vec![
        // The applications of the account, which the recorded listing publishes as
        // adjustable, counted per account per Region.
        quota("Application count", 100.0)
            .code("L-3729A2EF")
            .describe("The maximum number of applications per account per Region."),
        // The two SQL-application planes and the Apache Flink one, each at the limit the
        // recorded listing states for its own code: the parallelism of the input streams an
        // SQL application reads — a HARD limit of the SQL runtime, so no increase can be
        // requested for it — and the processing units an application of each runtime may use,
        // whose sentences name the runtime the limit belongs to.
        quota(
            "Input Parallelism in input streams for SQL applications",
            64.0,
        )
        .code("L-59171AE6")
        .fixed()
        .describe("The maximum number of in-application input streams for SQL applications."),
        quota("SQL Kinesis Processing Units (KPUs)", 8.0)
            .code("L-90BEDB9D")
            .describe(
                "The maximum number of Kinesis Processing Units (KPUs) that your SQL \
                 application can use.",
            ),
        quota("Apache Flink Kinesis Processing Units (KPUs)", 64.0)
            .code("L-3A88E041")
            .describe(
                "The maximum number of Kinesis Processing Units (KPUs) that your Apache Flink \
                 application can use.",
            ),
    ]
}
