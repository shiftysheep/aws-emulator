// SPDX-License-Identifier: CC0-1.0

//! SUPERSEDED — every rule this suite read is pinned by the suites named below, each over a
//! table at least as wide, so its rows live there and this module holds none.
//!
//! What it held: an HTTP api route whose integration is the first-class `Kinesis-PutRecord`
//! subtype — a role that holds the action answered `200` with the `ShardId` and
//! `SequenceNumber` Kinesis assigned and ONE record on the named stream carrying the mapped
//! data and partition key, and a role that does not hold it, or a stream the account does not
//! hold, answered that service's own `AccessDeniedException` / `ResourceNotFoundException`
//! with nothing stored.
//!
//! Who holds those rules now, with Amazon Kinesis Data Streams mounted beside the data plane in
//! the crate that owns the gateway:
//! * the subtype performed end to end, with the record READ BACK through Kinesis's own
//!   `GetShardIterator`/`GetRecords` at the position the route reported rather than planted, is
//!   `services/service-com-amazonaws-apigatewayv2-apigatewayv2/tests/all/`
//!   `published_endpoint_kinesis_subtype.rs`;
//! * every mapping expression and parameter source, and the refusal each policy outcome earns
//!   over the other first-class subtypes, are that crate's
//!   `http_api_service_action_integration.rs` and
//!   `http_api_published_endpoint_service_action.rs`;
//! * the parameters the CONTROL plane holds such an integration to are that crate's
//!   `integration_validation.rs`, which its own header already named for those rows, and the
//!   PLACEMENT of the record across shards stays in the router as the sibling
//!   [`super::apigatewayv2_kinesis_put_record_subtype_placement`].
//!
//! Why this module is empty rather than absent: the `core/router/tests/all` binary links every
//! service crate and every router suite, and it stands at the size ceiling the x86-64 release
//! links under — a binary that does not link blocks every release. A second driving of a rule
//! the owning crate pins with the service these rows needed mounted beside it there is the
//! coverage that costs that binary the most and buys the least. `automod` declares one module
//! per `.rs` file beside it and the tooling that emptied this one cannot remove a file; the next
//! change that can delete a path should remove it.
