// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of a scratch driving used while the registry references a placed
//! job's image may name were being checked against this emulator's gallery.
//!
//! What it held is driven by `public_gallery_image_releases.rs`, `public_image_reference_forms.rs`
//! and `image_reference_registry_host.rs` as rules over tables of references, so nothing it
//! exercised is unexercised now.
//!
//! Why it is a file rather than nothing: the tool set that wrote it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it. It asserts nothing, on purpose.
