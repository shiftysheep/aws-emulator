// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target reaches, so it now lives in that crate — this crate's one integration-test target
//! links every service crate, and its compiled code has to stay inside the link budget the
//! x86-64 release is measured against.
//!
//! What it held, and where it is read now: that every statement of `ExecuteTransaction` is
//! authorized as the PartiQL action of its OWN verb on the table it names, performed inside
//! that enclosing operation — over the same rows (each verb, each spelling of the grant's
//! `Action`, the clause naming the enclosing operation and the one naming another, and a
//! transaction whose grant covers every statement or all but one) — is read in
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/partiql_transaction_statement_actions.rs`.
//!
//! The three services the rule spans are all reachable there: STS is a dependency of that
//! service and IAM a dev-dependency of it, so its own test target mounts the same IAM, STS
//! and DynamoDB on one engine and drives the same requests over the same
//! `MultiServiceRouter` — which is the arrangement
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/data_plane_authorization.rs`
//! already states for the identity half of the same decision. The condition key itself is
//! read beside this file by [`super::dynamodb_enclosing_operation_condition_key`].
