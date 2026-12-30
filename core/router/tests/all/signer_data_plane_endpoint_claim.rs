// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! harness already mounts, so it now lives in that crate —
//! `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs`,
//! module `endpoint_claim`, which reads it as it was written here: the same claim table over
//! the same signals, and the same dispatch table where a claimed request is served and an
//! unclaimed one is the router's own 404.
//!
//! It never assembled the whole router — it mounted the two AWS Signer services on a router of
//! its own, and both of them are that crate's own: the control plane is a dependency of it, and
//! its harness mounts the two on one engine exactly as `core/router/src/lib.rs` does. So the
//! question it asks, which of the two claims a `GET /revocations`, can be asked there.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace plus every suite beside this one, and its compiled code has to stay inside the
//! link budget. A suite whose services are a crate's own dependency closure is read there,
//! where it costs that binary nothing. What the two endpoints REPORT moved to that same
//! crate for the same reason; what the ASSEMBLED router claims for the one `/revocations`
//! route is `all/modeled_path_claim_is_one_shared_reader.rs`'s subject and stays here.
