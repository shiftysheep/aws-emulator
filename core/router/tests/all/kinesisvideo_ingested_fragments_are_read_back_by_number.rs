// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! control plane that announces the planes it drove.
//!
//! Every row it drove — a `/putMedia` session's acknowledgements, and every acknowledged
//! fragment read back by its minted number through `ListFragments`, `GetMedia` and
//! `GetMediaForFragmentList` — runs in
//! `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/kinesisvideo_ingested_fragments_are_read_back_by_number.rs`,
//! whose test target links the three crates the rule needs (the control plane, the ingest
//! plane and the archived-media read plane) and nothing else. Nothing it read needed the
//! assembled router, so reading it there cost this target — the one binary that links
//! every service crate of this workspace at once — code it has to stay inside the link
//! budget without.
//!
//! The file is left without items because a file under `tests/all/` is a module of this
//! target either way.
