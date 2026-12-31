// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: traffic made AT THE ADDRESS an api announces, on the emulator as it is
//! assembled — a deployed HTTP api's announced address resolving to the route it matches or to
//! the refusal the api's own records decide, an RFC 6455 opening handshake at a deployed
//! WEBSOCKET api's announced socket answered `101` with the accept value the offered key
//! derives, and the `AWS/ApiGateway` series the answering stage then publishes (`Count`, `4xx`,
//! `5xx` for an HTTP stage; `MessageCount`, `ConnectCount`, `ClientError` for a WEBSOCKET one),
//! read back through CloudWatch's own `GetMetricStatistics`.
//!
//! Who holds those rules now, each with the services the rows reached mounted beside the data
//! plane in the crate that owns it:
//! * the HTTP half — the published address DIALLED over a real connection rather than
//!   dispatched in process, and every series the answering stage raised read back through
//!   CloudWatch's own readers, with Lambda answering for the route's function — is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `http_api_published_endpoint_traffic_metrics.rs`, beside
//!   `http_api_request_metrics.rs` and `http_api_stage_metrics.rs` for what one answered
//!   request contributes to which series;
//! * the FORM of the announced address, over every endpoint a control-plane client is
//!   configured with, is that crate's `api_endpoint_announced_address.rs`,
//!   `api_endpoint_documented_form.rs` and `http_api_published_invoke_address.rs`;
//! * the WEBSOCKET half — the handshake at the announced socket and the per-route split of a
//!   websocket stage's series — is that crate's `websocket_stage_upgrade_counts.rs`,
//!   `websocket_stage_metrics.rs` and `websocket_transport_data_plane.rs`, which its own header
//!   already named for exactly those rows;
//! * the refusals a JWT authorizer decides for a request presenting no token and a value that is
//!   not one are that crate's `http_api_jwt_data_plane.rs` and
//!   `http_api_jwt_signature_verification.rs`, and a stage with no deployment released to it is
//!   its `http_api_undeployed_stage.rs` and `http_api_servable_stage.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of rules the
//! owning crate pins over wider tables, and over a stronger probe, is the coverage that costs
//! that binary the most and buys the least. `automod` declares one module per `.rs` file beside
//! it and the tooling that emptied this one cannot remove a file; the next change that can
//! delete a path should remove it.
