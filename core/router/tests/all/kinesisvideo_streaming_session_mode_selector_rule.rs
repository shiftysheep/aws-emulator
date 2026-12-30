// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! control plane its streams are created through.
//!
//! Every row it drove — what each `PlaybackMode` requires of a streaming-session request's
//! fragment selector, and the documented defaults a request that states none gets — runs in
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_streaming_session_mode_selector_rule.rs`,
//! whose test target links the two crates the rule needs (the control plane and the
//! archived-media read plane) and nothing else. Nothing it read needed the assembled
//! router, so reading it there cost this target — the one binary that links every service
//! crate of this workspace at once — code it has to stay inside the link budget without.
//!
//! The file is left without items because a file under `tests/all/` is a module of this
//! target either way.
