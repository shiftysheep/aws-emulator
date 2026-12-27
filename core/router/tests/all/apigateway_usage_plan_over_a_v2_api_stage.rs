// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! What it held — which APIs an `apiStages` entry of an API Gateway usage plan may name, with
//! every v2 API and stage minted by API Gateway v2's own operations on the same engine that
//! serves the v1 control plane, the accepted associations read back through `GetUsagePlan`,
//! and the two not-found classes a refused entry carries — needs the two API Gateway surfaces
//! on one shared engine, and the API Gateway V2 crate already carries the v1 control plane's
//! crate as a dependency, so its own test target mounts exactly those two:
//! `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/usage_plan_over_a_v2_api_stage.rs`
//! now carries all three tables unchanged.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a suite whose services the owning crate's own test binary already
//! links belongs there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
