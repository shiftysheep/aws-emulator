// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of what it read are carried by a
//! superset elsewhere, and this crate's one integration-test target links every service
//! crate, so its compiled code has to stay inside the link budget.
//!
//! What it held, and where each half is carried:
//!
//! * the ROUTING half — that with both members of the shared `iam` signing name mounted,
//!   each one's path space reaches it and each answers in its own protocol envelope rather
//!   than the router's `AmbiguousService`/`UnknownService` refusal — by
//!   [`super::iam_and_signer_signing_name_routing`], the superset: it assembles the WHOLE
//!   router and drives both signing names, both wire protocols (the XML awsQuery service
//!   beside the restJson1 ones), both routing signals (a SigV4 credential scope and a
//!   host-style endpoint), several operations per service, and requests naming an endpoint
//!   prefix outside its path space, which must reach nobody;
//! * the ROLE ROUND-TRIP half — that a role created through the router is readable through
//!   it afterwards — by the owning crate, which needs that one service and nothing else:
//!   `services/service-com-amazonaws-iam-awsidentitymanagementv20100508/tests/all/role_lifecycle.rs`
//!   drives create-then-read over a table of role names, paths and trust documents rather
//!   than the three names this suite listed.
