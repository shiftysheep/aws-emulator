// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target can mount, so it now lives in that crate —
//! `services/service-com-amazonaws-signer-wallabyservice/tests/all/profile_revocation_and_identity.rs`,
//! module `identity_authorization`, which reads it as it was written here: the same four
//! services on one engine, the same rows, the same refusal sentences, and the same call at
//! Signer's data-plane endpoint.
//!
//! It never assembled the whole router — it mounted IAM, STS and the two AWS Signer services
//! on a router of its own. IAM and STS are dependencies of the crate whose authorization gate
//! it drives (`src/state/authorization.rs` reads their stores), and Signer's data plane is a
//! test-only dependency of it, so every service it needs is in that crate's own test closure.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing.
