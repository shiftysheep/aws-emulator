// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target reaches, so it now lives in that crate — this crate's one integration-test target
//! links every service crate, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against.
//!
//! What it held, and where it is read now: that a call authorized as the action one of its
//! ENTRIES asks for publishes `dynamodb:EnclosingOperation`, while a call performing an
//! action of its own carries no value for the key — over the same rows (each enclosing
//! operation, each operator a clause over the key can be written with, and the unconditioned
//! control) — is read in
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/enclosing_operation_condition_key.rs`.
//!
//! The three services the rule spans are all reachable there: STS is a dependency of that
//! service and IAM a dev-dependency of it, so its own test target mounts the same IAM, STS
//! and DynamoDB on one engine and drives the same requests over the same
//! `MultiServiceRouter` — which is the arrangement
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/data_plane_authorization.rs`
//! already states for the identity half of the same decision.
