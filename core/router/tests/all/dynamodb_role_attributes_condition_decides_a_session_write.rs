// SPDX-License-Identifier: CC0-1.0

//! A MOVED suite, intentionally empty.
//!
//! What it held — an attribute-scoped grant in a ROLE's own inline policy deciding each write a
//! session of that role makes, with the request's `dynamodb:Attributes` values being the
//! top-level attribute names the request states, over both write actions, both members a change
//! travels in and every clause kind — is pinned in the crate that owns the decision, at
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/role_attributes_condition_decides_a_session_write.rs`,
//! which mounts the same three services on one engine and drives them over the same router, row
//! for row and assertion for assertion. Only its reading of an awsQuery answer differs: that
//! crate's harness carries the element reader (`crate::emulator::xml_element`) this crate keeps
//! in `query_wire`. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services are ALL reachable from the owning crate's own test
//! target (STS is a dependency of that service, IAM a dev-dependency of it) spends none of that
//! budget there. The siblings that moved the same way for the same reason are
//! `dynamodb_session_policy_authorization.rs`, `dynamodb_session_policy_leading_keys_guard.rs`,
//! `dynamodb_session_policy_projection_scope.rs` and
//! `dynamodb_identity_scope_precedes_key_validation.rs`.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
