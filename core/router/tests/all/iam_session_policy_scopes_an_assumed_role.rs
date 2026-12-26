// SPDX-License-Identifier: CC0-1.0

//! MOVED — this suite now lives beside the service that MINTS the session it is about:
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/session_policy_scopes_an_assumed_role.rs`,
//! which mounts the identity service beside the token service on one engine, as the router mounts
//! them, and drives the same rows: every form a session scope can be passed in (a managed ARN
//! alone, an inline document alone, several managed ARNs, a managed ARN beside an inline one, none
//! at all), every effect its statements state (an `Allow` naming one action, an `Allow` naming a
//! namespace wildcard, an explicit `Deny`), over the same three operations of the deciding
//! service, and the four rules beside that table — a scope cannot grant past the identity's own
//! policies, a managed scope is re-read when its default version moves, a managed ARN whose
//! document this emulator does not hold scopes nothing, and `PackedPolicySize` grows with every
//! managed ARN packed in. So nothing it asserted is unasserted now.
//!
//! It is here as an empty module rather than as a second copy: this crate's one integration-test
//! target links every service crate of the workspace and every suite under
//! `core/router/tests/all/`, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services ONE crate already carries is code this binary pays for and
//! nothing in it needs, so it is where that reach is bought most cheaply.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
