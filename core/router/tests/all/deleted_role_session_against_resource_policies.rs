// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove the deleted-role rule — a session of a role the account no longer holds refused at
//! credential resolution by every service it is presented to, and a stored `Principal` naming
//! that role, or a session of it, reading back as the role's unique id — by dispatching to a
//! router it assembled on a runtime of its own. Both halves of that reading are kept, each where
//! it costs this crate's one integration-test target nothing:
//!
//! * the whole walk, end to end, is `deleted_role_session_on_a_started_emulator`, which answers
//!   the stronger question — the same probes over the emulator a customer STARTS, on its own TLS
//!   front door, with each call signed as an SDK signs it;
//! * the tables over what the rule generalises over — the request form the credential is
//!   presented in, the path the account holds the role under, the spelling the statement names
//!   the principal by, the kind of credential and what became of the identity behind it, and the
//!   values the rule does not touch — are read in
//!   `services/service-com-amazonaws-sqs-amazonsqs/tests/all/withdrawn_credentials_and_deleted_principals.rs`,
//!   where IAM, AWS STS and Amazon SQS already stand on one engine and the test target links
//!   those three crates alone.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second, in-process
//! copy of a walk the started-emulator suite already makes is what that budget cannot carry.
