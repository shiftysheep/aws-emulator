// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crates that own
//! the two APIs it drove.
//!
//! It read three rules of the `connect-campaigns` front door — the missing-parameter
//! sentence a request that leaves out a parameter its own content makes required is
//! refused with, the constraint clause that names the member and the requirement alone
//! where the submitted value is too long to quote, and the error type each refusal names
//! for the LAYER that answered it (the modelled shape from the weighing layer, the
//! reading layer's own code with an empty document, the tag tier's own wire code) — and
//! asserted each on ConnectCampaigns v1 and ConnectCampaignsV2 together. The third
//! service it mounted, Amazon Connect, was there only so an onboarding start resolved
//! against that account's instance registry; that registration is a write through the
//! Connect crate's own seam, which each owning crate's test harness makes as well, so the
//! suite needed no second service on the router for it.
//!
//! What made it look cross-service was asserting the SAME rule on both APIs at once. Each
//! rule is a per-crate rule, and each crate pins it over a table of its own, wider than
//! the rows here:
//!
//! * the missing-parameter sentence, as a template around the parameter name:
//!   `services/service-com-amazonaws-connectcampaigns-amazonconnectcampaignservice/tests/all/onboarding_missing_parameter_refusal.rs`
//!   and
//!   `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/validation_refusal_wording.rs`,
//!   which spell the sentence out rather than reading it back out of the implementation —
//!   so the two cannot drift apart on it without one of them failing;
//! * the clause that quotes no value where the value cannot be stated as it was sent:
//!   `.../connectcampaigns/tests/all/input_constraint_refusals.rs`, over every constrained
//!   scalar of that API, and `.../connectcampaignsv2/tests/all/attribute_map_keys.rs`,
//!   `.../union_member_arn_constraints.rs`, `.../tag_key_refusal.rs` and
//!   `.../task_channel_subtype.rs` for V2;
//! * the error type of the refusing layer, with the reading layer's empty document and the
//!   tag tier's own wire code: `.../connectcampaigns/tests/all/response_media_type.rs` and
//!   `.../connectcampaignsv2/tests/all/response_media_type.rs`, beside the per-operation
//!   rows in that crate's configuration suites.
//!
//! What only this crate can read — the two API versions mounted on ONE router behind one
//! signing name, each route family reaching exactly its own version — stays in
//! `connectcampaigns_signing_name_routing.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
