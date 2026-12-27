// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links.
//!
//! What it held — a requested public certificate for a name nobody could prove control of,
//! settling into the terminal `FAILED` status with `ADDITIONAL_VERIFICATION_REQUIRED` on the
//! WALL CLOCK alone, while a name the account holds a public Route 53 hosted zone for keeps
//! waiting for its proof — needs Certificate Manager beside Route 53 on one shared engine,
//! and the Certificate Manager crate already depends on the Route 53 store, so its own test
//! target mounts exactly those two:
//! `services/service-com-amazonaws-acm-certificatemanager/tests/all/unvalidatable_certificate_settles_on_the_clock.rs`
//! now carries every row of this table — the three published catalogs of names no account can
//! cover, each name form, each `ValidationMethod`, each position of the offending name, and
//! the delegated counterpart — unchanged.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a suite whose services the owning crate's own test binary already
//! links belongs there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
