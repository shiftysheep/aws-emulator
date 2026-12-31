// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the association refusal CLASS whose rows the two
//! siblings it borrowed its harness from already carry, kept because `automod` declares one
//! module per file in this directory and the fixer tool set can write a file but not remove
//! one.
//!
//! What it held: `AssociateWebACL` answering the propagation-aware
//! `WAFUnavailableEntityException` for a protected resource whose owning service reported that
//! it holds no such resource, and `GetWebACLForResource` / `DisassociateWebACL` answering
//! `WAFNonexistentItemException` for the binding, over a load balancer and a user pool.
//!
//! Nothing it asserted is unasserted now, by the suites it named itself:
//!
//! * [`crate::wafv2_association_with_a_resource_no_owner_holds`] pins the same two classes and
//!   their fixed sentences over MORE kinds of protected resource (both of this suite's, plus an
//!   AppSync GraphQL API), over every operation of the association surface, and over which
//!   identifier of an ARN names nothing — each with the positive control of the resource its
//!   owner really holds;
//! * [`crate::wafv2_association_refusal_class_across_resource_kinds`] adds four more kinds and
//!   the web ACL's own absence, so the two together span every form this emulator has an
//!   owner's read to ask with;
//! * [`crate::wafv2_apigateway_absent_stage_refusal_class`] carries the way a resource came not
//!   to be there — never created, and created and then deleted — beside the one absence a
//!   service STATES rather than merely fails to retrieve.
//!
//! Why it is retired rather than kept: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving of rows a sibling already carries over a wider table is the
//! coverage that costs that budget and buys the least.
