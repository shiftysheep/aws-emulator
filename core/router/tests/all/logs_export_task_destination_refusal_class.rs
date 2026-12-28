// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It graded which CLASS an export task's destination is refused under — the permission class for a
//! grant the destination bucket's own policy withholds, the incorrectly-stated-parameter class for
//! a destination that names no bucket at all — and both halves of that statement stay under test in
//! the two siblings it was written beside: `logs_export_task_destination_permission` drives the
//! permission class over a far wider table (who the policy grants to, which of the export's two
//! calls, which resource, what the grant is conditioned on, and a `Deny` beside it), and
//! `logs_export_task_destination_bucket` drives the parameter class over the bucket's existence and
//! the form of its name. So the rule each class states is asserted there rather than here.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
