// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that put TWO rules together, each of which a named
//! sibling pins on its own.
//!
//! What it held: the JWT-authorizer surface of an HTTP api driven at the invoke address the api
//! PUBLISHES, with the route's backend an AWS Lambda function that really runs — the published
//! value read back from every reporter, the invoke url built from it with and without the stage
//! segment, tokens minted at each endpoint form (an IPv4 loopback literal, a loopback name, each
//! service's own regional host), from the api's own app client, from a second client of the pool
//! and from a second pool, presented as RFC 6750 bearer credentials, bare and absent, with `exp`
//! changed, against a route requiring no scope, a scope the token claims and one it does not.
//!
//! Where the two rules it combined are pinned, each over its own table:
//!
//! * the JWT gate's own clauses — which token an authorizer admits, the `401`
//!   `{"message":"Unauthorized"}` for one it cannot accept and the `403` `{"message":"Forbidden"}`
//!   for one that claims none of the route's `AuthorizationScopes`, at every addressing —
//!   [`crate::apigatewayv2_jwt_gate_at_the_reached_endpoint`], whose own header names it as the
//!   owner of those clauses;
//! * the published address serving a Lambda route that RUNS, read back from the reporters and
//!   invoked with and without the stage segment —
//!   [`crate::apigatewayv2_published_endpoint_runs_its_lambda_route`];
//! * the claims and scopes an admitted token hands the integration — the owning crate's own
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/\
//!   http_api_jwt_claims_reach_the_integration.rs`;
//! * the audience clause over a published endpoint —
//!   [`crate::apigatewayv2_jwt_identity_token_audience`].
//!
//! What is NOT retained, stated plainly: the two rules TOGETHER — that the gate's decision and
//! the function behind it are both reached at the address the api itself published — and the log
//! reads that showed a refused request reaching no function at that address.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures —
//! a binary that does not link blocks every release, and the gate refuses every fix while it is
//! over. This suite asked five crates for a drive each of whose halves a named sibling already
//! pins, so it is among the coverage that costs that binary the most and buys the least. What is
//! left is this file, and only because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test, and the intra-doc
//! links above still resolve to it.
