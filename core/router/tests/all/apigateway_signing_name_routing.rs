// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a claim table that every API Gateway estate suite of this
//! directory already states, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it read: Amazon API Gateway and Amazon API Gateway V2 declare the same `apigateway`
//! SigV4 signing name and the same endpoint prefix, and the router resolves a request's
//! routing key from the credential scope first, so a service that claimed on the signing name
//! alone would claim its peer's traffic too and the router would answer `500 AmbiguousService`
//! — a code no AWS model declares — for both. The split is the framework's own conjunct
//! (`emulator_server::can_handle_based_on_route_key_and_path`) applied by each crate's
//! `can_handle` over its own generated `ROUTE_PATH_SEGMENTS`: the V2 operations under `/v2/…`,
//! the control plane's under `/restapis`, `/apikeys`, `/account`, `/domainnames`,
//! `/usageplans`, `/vpclinks`, `/clientcertificates`, `/sdktypes` and `/tags`.
//!
//! Who states that rule now: every live suite of this directory that drives an api through the
//! assembled router — among them [`crate::apigateway_control_plane_front_door`],
//! [`crate::apigateway_iam_authenticated_invoke`],
//! [`crate::apigatewayv2_cfn_declared_api_serves_at_both_published_forms`] and the rest of the
//! API Gateway and API Gateway v2 families beside them. None of their answers is reachable
//! unless exactly one service claimed each of their requests, over both services' own path
//! spaces and both routing tiers, so each of them states this rule over a wider estate than
//! the rows this file held. [`crate::modeled_path_claim_is_one_shared_reader`] pins the shared
//! reading of the claim conjunct itself.
//!
//! What is knowingly given up: the two REFUSAL rows no estate suite reaches — a path neither
//! model binds, answered by the router's own `UnknownService`, and the `X-Amz-Target` tier read
//! on its own.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every router suite, and the x86-64 release refuses
//! to link a binary whose code reaches further than the limit the merge gate measures — a
//! binary that does not link blocks every release. A second statement of a rule the live
//! estate suites already make is where that reach is bought most cheaply. It asserts nothing,
//! on purpose; the next change that can delete a path should delete it.
