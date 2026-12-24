// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read that every status an execution of a STANDARD state machine moves into is published
//! onto the account's default EventBridge bus as `source` `aws.states` / `detail-type`
//! `Step Functions Execution Status Change`, naming the execution in `resources` and reporting
//! in `detail` what `DescribeExecution` serves — including the TERMINAL status, which the
//! service's own clock owes after the start call has answered — on a router that VERIFIES
//! request signatures.
//!
//! Who holds that rule now: the owning crate's own table,
//! `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/execution_status_change_events.rs`,
//! which spans the terminal statuses and the rule patterns a client watches them through, and
//! [`super::sfn_status_change_owed_until_the_bus_takes_it`] /
//! [`super::sfn_status_change_without_a_further_step_functions_call`] for the publication the
//! clock owes with no request in flight.
//!
//! The axis this file alone added was the authenticating router, which is one rule of the
//! EMULATOR rather than of Step Functions — a hop a handler or a clock makes through the
//! emulator's own callback is accepted on a router that authenticates every request — and this
//! directory re-drove it once per service. The suites that keep it are
//! [`super::rds_s3_export_grant_on_an_authenticating_router`] for a handler's own hop and
//! [`super::alarm_state_change_reaches_its_queue_on_the_assembled_router`] for a clock-made
//! publication, with [`super::boot_serve`] for the served front door itself.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget the x86-64 release is
//! measured against; the next change able to remove a path should delete it.
