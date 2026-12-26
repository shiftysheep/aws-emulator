// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it moved there in full, at
//! `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/tests/all/bedrock_malformed_invoke_body_sentence_partitions_the_published_catalogue.rs`.
//!
//! It read the catalogue the Amazon Bedrock control plane publishes and sent an unreadable
//! `InvokeModel` body to models of each provider on the Bedrock Runtime plane. The
//! control-plane crate DEPENDS on the runtime crate, so its own test target mounts the two
//! planes on one engine the same way and drives every row the same — out of a test binary that
//! links two crates instead of every service crate of this workspace.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
