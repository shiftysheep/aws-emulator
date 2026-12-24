// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! What it held — two rules about facts that belong to the ACCOUNT's identity rather than to
//! the API that wrote them: a sending-authorization policy attached through any one of the
//! account's email APIs is reported by every API that reports policies, deleting the identity
//! drops them from every view and re-recording it starts with none; and Easy DKIM is started
//! only by a call that ASKS for it, so an identity added by a call that does not reads back
//! through every API with DKIM not started, no tokens and signing off, while the call that does
//! ask has them all report the minted token set with signing on — now lives, with every row and
//! assertion unchanged, as
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/identity_policies_and_easy_dkim_shared_across_surfaces.rs`.
//! That crate's test target mounts the same four members of the `ses` signing-name family on
//! one shared engine, exactly as this suite did (they are all dependencies of it), and states
//! the element, block and member readers the suite calls through once for the family. It is the
//! move its siblings [`super::ses_configuration_sets_shared_across_v1_and_v2`],
//! [`super::ses_identities_shared_across_v1_and_v2`],
//! [`super::ses_templates_shared_across_v1_and_v2`] and
//! [`super::ses_custom_verification_templates_shared_across_v1_and_v2`] already made.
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
