// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, kept only because `automod` declares one module per `.rs` file under
//! `tests/all/` and this fixer's tool set can write a path but not remove one.
//!
//! What it held: a throw-away timing of the Amazon RDS snapshot-export estate driven against the
//! STARTED binary, written to measure how much of a polling client's budget that chain costs rather
//! than to assert anything about it. The rows it drove are already asserted by
//! [`crate::cloudformation_rds_stack_settles_without_being_read`] on the same started binary, and
//! this crate's one integration-test target links every service crate, so a second driving of them
//! is reach bought twice.
//!
//! It asserts nothing, on purpose; the next change that can delete a path should remove it.
