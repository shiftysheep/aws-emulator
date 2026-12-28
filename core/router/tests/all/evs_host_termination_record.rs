// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! service it drove.
//!
//! Every row it read — the record each path that terminates an instance leaves, and that
//! asking a second time leaves that record alone — is read, unchanged, in
//! `services/service-com-amazonaws-evs-amazonelasticvmwareservice/tests/all/host_termination_record.rs`.
//! It needed only services that crate already depends on (Amazon EVS, Amazon EC2 and
//! Support), so its test target mounts the same three on one shared engine and drives them
//! over the same wires.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget.
