// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the PRINCIPAL an IAM Identity Center assignment names against the identity store
//! that owns the user and group records, and every call it made was answered by one of those
//! two services — the pair that service's own crate now mounts on one engine, exactly as
//! `core/router/src/lib.rs` mounts them. The suite now lives there, as the test module
//! `services/service-com-amazonaws-ssoadmin-swbexternalservice/src/state/identity_store_principals/principal_resolution.rs`,
//! with every row and assertion unchanged; nothing of it was dropped.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the x86-64
//! release can link.
