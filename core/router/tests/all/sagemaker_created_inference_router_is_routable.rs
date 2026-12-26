// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the control
//! plane it drives.
//!
//! What it drove: a router `CreateInferenceRouter` registered being one the inference-router
//! DATA PLANE really holds — the invocation reaching the destination the create listed, a
//! routing target the router does not hold and a router nothing created both refused, one name
//! naming one Region's router, and a deleted router routing nothing while its destination keeps
//! serving.
//!
//! It needed SageMaker and the SageMaker Inference Router Runtime and nothing else, and that
//! runtime is the SageMaker crate's own dependency (the create registers the router through its
//! seam), so every row of it now runs at
//! `services/service-com-amazonaws-sagemaker-sagemaker/tests/all/created_inference_router_is_routable.rs`,
//! over the same two services on one shared engine and over the same rows.
//!
//! It is relocated rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving that needs only services the owning crate's own test binary mounts
//! is where that reach is bought most cheaply. Nothing here is imported by another suite.
