// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite. The rules over the document engine's published records live beside it, in
//! `tests/all/document_engine_published_releases.rs`, which drives both views of the one `rds`
//! front door over the wire and holds each record and each upgrade target to the elements that
//! door publishes.
//!
//! It is a file rather than nothing because the fixer tool set that wrote it can write a file
//! but not remove one; `automod` declares it as an empty module, which runs no test, and the
//! next change able to delete a file should delete it (the same note the retired suite at
//! `core/router/tests/all/rds_shared_query_front_door_routing.rs` carries).
