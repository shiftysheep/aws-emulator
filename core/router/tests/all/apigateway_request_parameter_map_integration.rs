// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — the PARAMETER MAP of a method request as an `AWS`-type integration's
//! request template reads it (`$input.params()` with no argument, read directly and through a
//! `#set` binding of it, over the path, query-string and header sources, a name no parameter
//! of the call has, and a value carrying every character significant in the form body it
//! renders), end to end from the stage invoke URL to the message the queue behind it holds —
//! needs API Gateway, Amazon SQS and IAM and nothing else: it mounted those three on a router
//! of its own rather than the assembled one. IAM is a dependency of
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice` and Amazon SQS a
//! dev-dependency of it, so the suite moved unchanged, assertion for assertion, into that
//! crate's own test target as
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/request_parameter_map_integration.rs`,
//! where the same three services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures — a binary that does not link blocks every release: a suite that
//! needs only services the OWNING crate's own test target already mounts belongs in that
//! crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
