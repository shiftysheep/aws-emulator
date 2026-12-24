// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! What it held — one set of email templates behind the account's two email APIs, paged by
//! one cursor: a template recorded through either surface is read and listed by both, a
//! second create of its name on the other surface is the naming conflict it is, content
//! replaced through one surface is reported by the other in that API's own spelling of it, a
//! delete served on either surface removes it from both, and a continuation token either
//! listing issued continues that one list on either surface — now lives, with every row and
//! assertion unchanged, as
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/templates_shared_across_surfaces.rs`.
//! That crate's test target mounts the same four members of the `ses` signing-name family on
//! one shared engine, exactly as this suite did (they are all dependencies of it), and states
//! the wire readers the suite calls through once for the family, so the move grew no second
//! copy of them. It is the move its siblings
//! [`super::ses_configuration_sets_shared_across_v1_and_v2`] and
//! [`super::ses_identities_shared_across_v1_and_v2`] already made.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite needing only the services the owning crate's own test target already
//! mounts belongs in that target, which is where the project's guidance puts it; nothing it
//! asserted is unasserted.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file but
//! not remove one; `automod` declares it as an empty module, which runs no test, and the next
//! change able to remove a path should delete it.
