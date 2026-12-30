// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! control plane its stream is created through.
//!
//! Every row it drove — the order a clip's samples are shown in on each clock a
//! `ClipFragmentSelector` may read, the span each sample lasts, and the span the written
//! timescale cannot state being refused — runs in
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_clip_timeline_is_ordered_by_the_selected_clock.rs`,
//! whose test target links the two crates the rule needs (the control plane and the
//! archived-media read plane) and nothing else. Nothing it read needed the assembled
//! router, so reading it there cost this target — the one binary that links every service
//! crate of this workspace at once — code it has to stay inside the link budget without.
//!
//! The file is left without items because a file under `tests/all/` is a module of this
//! target either way.
