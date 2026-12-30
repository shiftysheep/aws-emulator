// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove the ABSENT-DEVICE command-execution flow — a start on the device-facing plane
//! against a device the thing registry holds no record of, then the control plane's readers
//! and its delete — and both halves of it are driven elsewhere, so linking a second router
//! assembly for it bought no coverage:
//!
//! * the CROSS-PLANE hand-off it existed for (an execution the data plane mints is
//!   immediately one of the account's executions on the control plane, read and listed
//!   there) is `iot_command_executions_are_listed_across_planes`, over its own table;
//! * what every reader and the delete answer for a device the REGISTRY does not hold — the
//!   record a start left being addressed by its `targetArn` alone, the modelled not-found
//!   for an id that device holds nothing under, and the authorization refusal a `targetArn`
//!   naming no device of the account earns — is the owning crate's own
//!   `tests/all/command_execution_target_in_account.rs` and
//!   `tests/all/command_execution_read.rs`, which seed that same shared store directly.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
