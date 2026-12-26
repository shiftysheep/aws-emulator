// SPDX-License-Identifier: CC0-1.0

//! Whether a state machine has execution DATA included in what it LOGS, which is the one
//! thing its `loggingConfiguration` decides about that data.
//!
//! "Determines whether execution data is included in your log": the documents an
//! execution was handed and produced travel to the log group with the records of that
//! execution exactly where this member asks for them, and the delivery drops them from a
//! vended event's detail where it does not
//! ([`super::observability`]). What the service WRITES about an
//! execution — the history it answers, and the cause it generates for a failed
//! run-a-job child, which is that child's own execution report — is not a log, so this
//! member decides nothing about it.
//!
//! A state machine that configures no logging at all includes no execution data, which
//! is the member's own default.

use super::LoggingConfiguration;

/// Whether `configuration` — a state machine's `loggingConfiguration`, and `None` for a
/// state machine that configures no logging — asks for execution data to be included in
/// what that state machine logs.
pub fn logged_execution_data(configuration: Option<&LoggingConfiguration>) -> bool {
    configuration.is_some_and(|configuration| configuration.include_execution_data)
}
