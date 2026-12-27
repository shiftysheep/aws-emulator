// SPDX-License-Identifier: CC0-1.0

//! A husk: the rules this file's name points at are owned by the suites named below, which
//! assert them over the addresses, the refusal classes and the domain kinds they generalise
//! over, so nothing is asserted twice here.
//!
//! * The ADDRESS a pool's discovery document publishes its hosted OAuth2 endpoints at, and
//!   what the answers at that address carry — the media type of every JSON answer of the
//!   token endpoint and the bearer challenge of every refusal of the user-info endpoint — is
//!   [`crate::hosted_oauth2_answer_at_the_published_address`]; the same two rules at the
//!   addresses that NAME the pool are [`crate::hosted_oauth2_answer_wire_form`].
//! * Which address of a pool's hosted authorization server resolves which pool is
//!   [`crate::oauth2_hosted_endpoints`], and the document's own addressing is
//!   [`crate::discovery_document_states_its_own_address`].
