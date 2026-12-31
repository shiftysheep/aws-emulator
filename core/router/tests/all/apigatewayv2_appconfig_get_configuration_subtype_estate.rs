// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: an HTTP api route fronting AppConfig through the first-class `AWS_PROXY`
//! `AppConfig-GetConfiguration` subtype — the `400 BadRequestException` a write leaves behind
//! when its `RequestParameters` define fewer than the action's required arguments, and the
//! action itself performed as a session of the role the integration's `CredentialsArn` names,
//! answered in the form the interface states (the configuration's bytes as the body, its
//! `ContentType` as `Content-Type` and its version as `Configuration-Version`).
//!
//! Who holds those rules now, in the crates that own them:
//! * the whole first-class catalogue against the create and the patch — every subtype's
//!   required list, in its own published order, and which parameter is left out — is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `integration_validation.rs`;
//! * the subtype ACTION, performed against the service that owns the configuration with
//!   AppConfig mounted beside the data plane, is that crate's `http_api_appconfig_subtype.rs`,
//!   which its own header already named for exactly these rows, beside
//!   `http_api_service_action_integration.rs` for the other subtypes and
//!   `http_api_published_endpoint_service_action.rs` for the same call made at the address the
//!   api published;
//! * which version of a configuration is in force is AppConfig's own
//!   `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/`, and the form of the
//!   published invoke URL is that crate's `http_api_published_invoke_address.rs`.
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of rules the
//! owning crates pin over the same or wider rows is the coverage that costs that binary the most
//! and buys the least. `automod` declares one module per `.rs` file beside it and the tooling
//! that emptied this one cannot remove a file; the next change that can delete a path should
//! remove it.
