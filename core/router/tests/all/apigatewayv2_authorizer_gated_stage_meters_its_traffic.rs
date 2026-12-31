// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: a deployed HTTP api stage fronted by a `REQUEST` (Lambda) authorizer, with the
//! traffic it ANSWERED — the requests the authorizer admitted and the `401`/`403` it refused
//! itself — published together in `AWS/ApiGateway` under `{ApiId}` and `{ApiId, Stage}`, one
//! `Count`, one `4xx` and one `5xx` observation per answered request beside one `Latency`
//! sample, with `IntegrationLatency` and the authorizer's and backend's `AWS/Lambda`
//! `Invocations` holding only the requests that reached a function.
//!
//! Who holds those rules now, each with the services the rows reached mounted beside the data
//! plane in the crate that owns it:
//! * which observations ONE answered request contributes to which series, and which requests
//!   are counted in none of them, is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `http_api_request_metrics.rs`, with `http_api_stage_metrics.rs` for the stage-level sets
//!   and `http_api_integration_latency_samples.rs` for the series a refused request
//!   contributes none to;
//! * the same counters raised by traffic driven at the address the api PUBLISHED, dialled over
//!   a real connection with Lambda and CloudWatch on one engine, are that crate's
//!   `http_api_published_endpoint_traffic_metrics.rs`;
//! * the whole identity-source precondition of a `REQUEST` authorizer — what reaches the
//!   authorizer's function, what is refused without calling it, and the caching its
//!   `AuthorizerResultTtlInSeconds` decides — is that crate's `http_api_request_authorizer.rs`
//!   and `http_api_request_authorizer_cache_keying.rs`, and the function's own invocation
//!   record is `http_api_lambda_invoke_permission.rs`;
//! * the same classification for a REST api's stage is the API Gateway crate's
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/`
//!   `stage_authorizer_refusal_counts_as_a_client_error.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of rules the
//! owning crate pins over wider tables, and over a stronger probe, is the coverage that costs
//! that binary the most and buys the least. `automod` declares one module per `.rs` file beside
//! it and the tooling that emptied this one cannot remove a file; the next change that can
//! delete a path should remove it.
