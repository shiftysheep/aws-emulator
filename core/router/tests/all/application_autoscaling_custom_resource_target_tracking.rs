// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove a target-tracking scaling policy over a `custom-resource` scalable target — the
//! endpoint the caller's own application serves, read with `GET` and moved with `PATCH` of
//! `{"desiredCapacity": <N>}` on `/scalableTargetDimensions/{id}` — and assembled the WHOLE
//! router to do it, so it needed every service crate this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget the x86-64 release is measured
//! against; a binary that does not link blocks every release.
//!
//! The services it actually mounted are the five the OWNING crate's own test harness already
//! mounts on one engine (Application Auto Scaling, Amazon API Gateway — which serves the
//! endpoint — DynamoDB, CloudWatch and IAM), and every rule it read is read there, over the same
//! API Gateway REST stage and over MORE rows than this file held: the endpoint, its `GET`/`PATCH`
//! contract and the registration precondition at
//! `services/service-com-amazonaws-applicationautoscaling-anyscalefrontendservice/tests/all/custom_resource_endpoint_targets.rs`,
//! and the EXECUTION of a target-tracking policy on such a target — `DisableScaleIn`, which of
//! the policy's alarms the published series breaches, the target value, the capacity landing
//! inside the registered window or past its ceiling, and the one `Successful` activity the
//! movement records — at `.../tests/all/custom_resource_target_tracking.rs`.
//!
//! What this file alone added was that same flow on a router that VERIFIES signatures. That the
//! assembled router verifies every signature, including the one an emulated service puts on the
//! in-process calls it makes on another, is read by the suites of this directory that drive it
//! with authentication on (`ecr_push_starts_its_pipeline_under_verified_signatures.rs`,
//! `rds_s3_export_grant_on_an_authenticating_router.rs` and the rest of the
//! `sigv4_request_signing` callers), and who may reach this service's own operations is read in
//! the owning crate by `.../tests/all/request_authorization.rs`.
