// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It mounted the two services that share the `resiliencehub` SigV4 signing name —
//! `com.amazonaws.resiliencehub#AwsResilienceHub`, whose operations are bound under their
//! own literal first path segments, and `com.amazonaws.resiliencehubv2#NGRHServiceCore`,
//! whose operations are all bound under `/v2/…` — on one engine, and read that each one's
//! path space reaches the service that owns it and answers with that service's OWN response
//! (a success or its own modelled error), never the router's `AmbiguousService` or
//! `UnknownService`, and that a resource created through the router reads back through it.
//!
//! The V2 crate dev-depends on its V1 peer, so that pair is exactly what its own
//! integration-test target mounts, and the suite needed none of the other service crates
//! this crate's one integration-test target links, whose compiled code has to stay inside
//! the link budget.
//!
//! The same rule, over the same two services on one shared engine, now runs at
//! `services/service-com-amazonaws-resiliencehubv2-ngrhservicecore/tests/all/shared_signing_name_routing.rs`.
