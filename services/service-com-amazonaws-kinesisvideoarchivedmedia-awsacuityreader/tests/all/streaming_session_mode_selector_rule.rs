// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty: the suite this file briefly held landed elsewhere.
//!
//! The playback-mode selector rule and the session-parameter defaults both
//! streaming-session operations answer by moved out of the router's one
//! every-service test target — which has to stay inside the x86-64 link budget —
//! while this fix was in flight, and mainline landed that move into the crate that
//! owns the control plane those streams are created through:
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_streaming_session_mode_selector_rule.rs`.
//! Every row it drives runs there, over the same two crates, so nothing it asserts
//! is unasserted — and a second copy of it here would be the same suite twice.
//!
//! The file is left without items because the fixer tool set that wrote it can write
//! a file but not remove one. `automod` declares it as an empty module, which runs no
//! test; the next change to touch this directory should delete it.
