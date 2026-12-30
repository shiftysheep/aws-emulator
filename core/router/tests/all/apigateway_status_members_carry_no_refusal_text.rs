// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate that owns the
//! pages it drove.
//!
//! What it held — that a product REST endpoint page's `Status`/`StatusException` pair describes
//! the state THAT page is in and never the sentence a refused write was worded in, over every
//! refusal that write can earn, every reader that serves the page back and both statuses the
//! clock moves it through — needs API Gateway v2 and the API Gateway service that owns REST
//! APIs, and nothing else. That service is a dependency of the API Gateway v2 crate already, so
//! the suite moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/product_rest_endpoint_page_status_members.rs`,
//! where both control planes are mounted on one shared engine exactly as `core/router/src/lib.rs`
//! mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a suite whose services the OWNING
//! crate's own test target already mounts belongs in that crate's test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
