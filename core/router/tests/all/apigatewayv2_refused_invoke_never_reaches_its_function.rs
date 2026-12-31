// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: what an `execute-api` refusal of an HTTP api does to the FUNCTION behind the
//! route it refused — the `404` `{"message":"Not Found"}` of an api whose
//! `DisableExecuteApiEndpoint` is set and the `429` `{"message":"Too Many Requests"}` of a route
//! the serving stage's `RouteSettings` throttle, each decided before the matched route's
//! integration is reached so the function is not invoked for it, while the twin the refusal is
//! not scoped to is served in the same instant, and lifting the refusal puts the same address
//! back to being served.
//!
//! Who holds those rules now, with AWS Lambda mounted beside the data plane in the crate that
//! owns the gateway:
//! * that the backend behind a refused route is NOT reached is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `disabled_execute_api_endpoint_leaves_the_backend_unreached.rs`, beside
//!   `disabled_execute_api_endpoint_backend.rs` for the function that serves the same address
//!   once the member is cleared;
//! * the addressings, protocols and stage shapes of a disabled default endpoint, and the deploy
//!   gating around it, are that crate's `disabled_execute_api_endpoint.rs` and
//!   `disabled_execute_api_endpoint_deploy_gating.rs`, and the api's own documented host and its
//!   published address over a real socket stay in the router as the sibling
//!   [`super::apigatewayv2_execute_api_host_disabled_endpoint`];
//! * the per-route throttle — its arithmetic, the twin route of the same stage on the stage's
//!   default settings, and the `429` counted without the backend being reached — is that crate's
//!   `http_api_throttle_burst.rs`, `http_api_metered_route_run.rs` and
//!   `http_api_published_endpoint_throttled_stage.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of rules the
//! owning crate pins over wider tables, with the service these rows needed mounted beside it
//! there, is the coverage that costs that binary the most and buys the least. `automod` declares
//! one module per `.rs` file beside it and the tooling that emptied this one cannot remove a
//! file; the next change that can delete a path should remove it.
