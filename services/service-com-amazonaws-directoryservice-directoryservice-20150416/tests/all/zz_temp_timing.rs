// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite, left behind by the tool set that wrote it: it can write a file but not
//! remove one, exactly as `polled_readiness_client_path` records of itself.
//!
//! It held a throwaway probe of how long a create takes to settle while this crate's
//! directory-absence rule was being traced; the rule it helped find is pinned by
//! `documented_directory_client_walk`, so nothing of it is needed. `automod` declares it as an
//! empty module, which runs no test; the next change to touch this directory should delete it.
