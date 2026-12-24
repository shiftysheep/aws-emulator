// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a published address
//! its in-process sibling already pins, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: the invoke address a stack publishes for the HTTP api it deployed, dialled as
//! given over a real socket on the started binary, across how the api is declared, the stage the
//! value is completed with, and whether its default endpoint is turned off.
//!
//! Who holds that rule now: [`crate::cloudformation_published_http_api_endpoint`], which holds
//! the published value to its form and to what the router dispatches for it over the same rows.
//! That a published address of this emulator ACCEPTS CONNECTIONS on the started binary is pinned
//! beside it by the started-binary suites that dial one —
//! [`crate::apigatewayv2_published_endpoint_visitor_ip_capture`] and
//! [`crate::apigatewayv2_sqs_subtypes_at_the_published_endpoint`] among them — which run on the
//! one start this target pays for.
//!
//! Why it is empty: this crate's one integration-test target links every service crate, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rows a
//! sibling already pins is where that reach is bought most cheaply. It asserts nothing, on
//! purpose.
