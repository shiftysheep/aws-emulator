// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! What it held — a Lambda function's own `FunctionArn` registered as the target of a VPC
//! Lattice `LAMBDA` target group, read back through `ListTargets` under both identifier
//! forms, and the refusal half that answers only the errors `RegisterTargets` models —
//! needs Lambda beside VPC Lattice on one shared engine, and the VPC Lattice crate already
//! carries the Lambda crate under `[dev-dependencies]`, so its own test target mounts
//! exactly those two:
//! `services/service-com-amazonaws-vpclattice-mercurycontrolplane/tests/all/lambda_target_registration.rs`
//! now carries both tables unchanged.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a suite whose services the owning crate's own test binary already
//! links belongs there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
