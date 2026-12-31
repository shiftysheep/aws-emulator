// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: an `AWS_PROXY` integration naming its Lambda target through a
//! `${stageVariables.<name>}` reference — one route, one integration record and one deployment
//! reaching a different function per stage; the invocation made only where the resolved
//! function's own resource policy admits the gateway, never made where it does not, the `500`
//! `{"message":"Internal Server Error"}` a reference the stage carries no variable for earns,
//! and the grant alone putting the same stage back to serving its own target.
//!
//! Who holds those rules now, with AWS Lambda mounted beside the data plane in the crate that
//! owns the gateway:
//! * the whole rule, asserted on what each resolved function RAN and returned, is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `http_api_stage_variable_lambda_target.rs` — the same per-stage resolution, the same
//!   `500` class, the same grant-alone flip;
//! * which policy shapes admit a gateway's invocation at all, and that a refused invocation
//!   never runs the function, are that crate's `http_api_lambda_invoke_permission.rs`, and the
//!   stack-declared form of that grant stays in the router as the sibling
//!   `cloudformation_http_api_lambda_invoke_permission`;
//! * what a stage variable's name and value may BE is that crate's `stage_variable_values.rs`,
//!   and the same resolution of an `HTTP_PROXY` upstream its `stage_variable_backend_selection.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of a rule
//! the owning crate pins over the same rows, with the service these rows needed mounted beside
//! it there, is the coverage that costs that binary the most and buys the least. `automod`
//! declares one module per `.rs` file beside it and the tooling that emptied this one cannot
//! remove a file; the next change that can delete a path should remove it.
