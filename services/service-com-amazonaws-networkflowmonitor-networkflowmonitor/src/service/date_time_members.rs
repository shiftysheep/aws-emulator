// SPDX-License-Identifier: CC0-1.0

//! Which timestamp members of this model travel as a `date-time` STRING — and, by
//! omission, which travel in `restJson1`'s own form.
//!
//! THE RULE: a timestamp member's wire form is the one its model declares. A member
//! carrying `@timestampFormat("date-time")` is an RFC 3339 date-time string; a member
//! that declares no format at all takes the protocol's default, which for `restJson1`
//! is a JSON NUMBER of seconds since the epoch. This model declares BOTH: the window a
//! query is started over is `date-time`, while every instant the control plane REPORTS
//! targets `Iso8601Timestamp`, a bare `timestamp` with no format trait, so those report
//! the number.
//!
//! So the shared correction this service takes at its protocol seam
//! ([`service_common::date_time_json`], which supplies the format the vendored codegen
//! drops) is given exactly the members below rather than every format-less timestamp:
//! naming all of them would put the reported instants in the date-time form their model
//! does not declare.
//!
//! The list is a transcription of the model, so it is re-derived from the shipped model
//! file in `tests/all/iso8601_timestamp_wire_form.rs` rather than trusted as written.

/// Every member of this model that declares `@timestampFormat("date-time")`, by the
/// absolute id its member schema carries (`"<namespace>#<Shape>$<member>"`).
///
/// The `startTime`/`endTime` pair each `StartQuery*` operation reads its window from
/// (`smithy_query(query="shape",shape="StartQueryPerformanceMonitorInput")` and the
/// three top-contributors inputs), plus the member whose list elements carry the
/// format: `WorkloadInsightsTopContributorsTimestampsList`'s element declares it, and
/// the codec reads and writes a list's elements against the ENCLOSING member's schema,
/// so the member that targets that list is what is named here.
pub const DATE_TIME_MEMBERS: &[&str] = &[
    "com.amazonaws.networkflowmonitor#StartQueryMonitorTopContributorsInput$startTime",
    "com.amazonaws.networkflowmonitor#StartQueryMonitorTopContributorsInput$endTime",
    "com.amazonaws.networkflowmonitor#StartQueryPerformanceMonitorInput$startTime",
    "com.amazonaws.networkflowmonitor#StartQueryPerformanceMonitorInput$endTime",
    "com.amazonaws.networkflowmonitor#StartQueryWorkloadInsightsTopContributorsDataInput$startTime",
    "com.amazonaws.networkflowmonitor#StartQueryWorkloadInsightsTopContributorsDataInput$endTime",
    "com.amazonaws.networkflowmonitor#StartQueryWorkloadInsightsTopContributorsInput$startTime",
    "com.amazonaws.networkflowmonitor#StartQueryWorkloadInsightsTopContributorsInput$endTime",
    "com.amazonaws.networkflowmonitor#WorkloadInsightsTopContributorsDataPoint$timestamps",
];
