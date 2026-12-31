// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness mounts, and the one thing it added beyond them is pinned by a sibling.
//!
//! It drove `StartAsyncInvoke` and `GetAsyncInvoke` against Amazon S3 — two services the
//! Bedrock Runtime crate's own harness already mounts on one engine — so the rules it read
//! are read there, over the same rows (the invoked model, which published `modelInput`
//! members the payload carries, and the shape of the configured output location):
//!
//! * that an accepted invocation converges to a terminal `AsyncInvokeStatus` and has its
//!   artifact under the configured location by the time it reports `Completed`, and that a
//!   terminal record and its artifact stay as they settled, are read by
//!   `service-com-amazonaws-bedrockruntime-amazonbedrockfrontendservice/tests/all/async_invoke_runs_without_a_poll.rs`
//!   — which reads them WITHOUT polling the invocation first, the stronger statement;
//! * the artifact itself, decoded by the MP4 reader against the geometry and length the
//!   submitted `modelInput` configured, by that crate's `async_invoke_output_artifact.rs`.
//!
//! What it added was the ASSEMBLED emulator: that no other service claims
//! `POST /async-invoke` or `GET /async-invoke/{invocationArn}` out from under Bedrock
//! Runtime. That claim is pinned on a router with the whole Bedrock family mounted by
//! `all/bedrock_signing_name_routing.rs`, whose table carries `/async-invoke` as a row, and
//! across both Bedrock signing names by `all/bedrock_modelled_route_claims.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
