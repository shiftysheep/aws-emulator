// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a media concatenation pipeline is minted only for a sink whose
//! bucket the object store serves a policy for and a source that names a media capture
//! pipeline the account holds, with the sink resolved first and nothing persisted by a refused
//! create. It needed only two of the service crates this crate's one integration-test target
//! links, whose compiled code has to stay inside the link budget.
//!
//! That rule now runs, unchanged row for row and over the same two services on one engine, in
//! the Chime SDK Media Pipelines crate's own test target, which links those two crates alone,
//! at
//! `services/service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice/tests/all/concatenation_sink_bucket_policy.rs`,
//! which states the harness there.
