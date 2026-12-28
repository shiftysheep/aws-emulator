// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target can mount, so it now lives in that crate —
//! `services/service-com-amazonaws-signer-wallabyservice/tests/all/platform_id_character_class.rs`,
//! module `published_constraint_precedes_every_rule`, which reads it as it was written here:
//! the same four services on one engine, the same rows over the published character class and
//! the rules it preempts, and the same comparison of what the two endpoints of the one route
//! answer.
//!
//! It never assembled the whole router — it mounted IAM, STS and the two AWS Signer services
//! on a router of its own. IAM and STS are dependencies of the crate that states the published
//! class for its own copy of the route, and Signer's data plane is a test-only dependency of
//! it, so every service it needs is in that crate's own test closure.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing.
