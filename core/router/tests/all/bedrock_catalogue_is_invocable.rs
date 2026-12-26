// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it moved there in full, at
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/bedrock_catalogue_is_invocable.rs`.
//!
//! It mounted the Amazon Bedrock control plane beside the Bedrock Runtime data plane and
//! sent every model the catalogue publishes to the inference plane. The control-plane crate
//! DEPENDS on the runtime crate, so its own test target links both planes and mounts them on
//! one engine the same way — the suite reads exactly what it read before, out of a test
//! binary that links two crates instead of every service crate of this workspace.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
