// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide and over a stronger probe, so its rows live there and this module
//! holds none.
//!
//! What it held: a request made at the address an HTTP api PUBLISHES, resolved to the api's
//! route and ACCOUNTED FOR by the stage that served it — one `Count` observation per request
//! in `AWS/ApiGateway`, one observation of the error counter of the answer's class, under
//! `{ApiId}` and `{ApiId, Stage}` and under the route's own dimensions where the serving stage
//! asks for detailed metrics — read back through CloudWatch's own `ListMetrics` and
//! `GetMetricStatistics`.
//!
//! Who holds those rules now, with the same three services on one engine — API Gateway v2
//! publishing the address and serving the request, AWS Lambda answering for the function the
//! route names, CloudWatch holding the series:
//! * the join itself, and over a REAL connection dialled at the published value rather than an
//!   in-process dispatch, is the owning crate's
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `http_api_published_endpoint_traffic_metrics.rs`, whose rows span the status class, the
//!   number of requests, the stage the client appends and whether the stage asks for the
//!   route's own series;
//! * which observations ONE answered request contributes to which series, and which requests
//!   are counted in none of them, are that crate's `.../http_api_request_metrics.rs` and
//!   `.../http_api_stage_metrics.rs`;
//! * the FORM of the published address, over every endpoint a control-plane client is
//!   configured with, is that crate's `.../http_api_published_invoke_address.rs` and
//!   `.../api_endpoint_announced_address.rs`, and the sibling
//!   [`super::apigatewayv2_published_endpoint_runs_its_lambda_route`] keeps the one reading of
//!   that value (`announced_parts`) this file shared;
//! * the `429` of a route the serving stage throttles, counted as a client error without the
//!   backend being reached, is that crate's `.../http_api_published_endpoint_throttled_stage.rs`
//!   and `.../http_api_throttle_burst.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A duplicate of a rule the
//! OWNING crate pins over a wider table, with every service these rows needed mounted beside it
//! there, is the coverage that costs that binary the most and buys the least. `automod`
//! declares one module per `.rs` file beside it and the tooling that emptied this one cannot
//! remove a file; the next change that can delete a path should remove it.
