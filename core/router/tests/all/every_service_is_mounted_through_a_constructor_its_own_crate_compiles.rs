// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read COMMITTED FILES — every service crate's `src/service.rs` and the assembled
//! router's own `src/lib.rs`, for the rule that a service is mounted through a constructor
//! whose engine is already named — and started no router and called no service, so it needed
//! none of the service crates this crate's one integration-test target links, whose compiled
//! code has to stay inside the link budget.
//!
//! It now lives, with every case and assertion unchanged, beside the other readings of this
//! workspace's committed files, in a crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/service_mount_constructors.rs`.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file
//! but not remove one; `automod` declares it as an empty module, which runs no test.
