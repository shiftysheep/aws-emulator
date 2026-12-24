// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, and this crate's one integration-test target links every service crate of the
//! workspace, whose compiled code has to stay inside the link budget the merge gate measures.
//!
//! What it read — that `CreateBearerToken` is served only where the identity-based policies in
//! force on the SIGNING principal allow `signin:CreateBearerToken` on the service-principal ARN
//! of the audience the request names (every other caller refused the modelled
//! `AccessDeniedException`, with no token and no sign-in session minted), and that a token the
//! grant mints carries that principal's own ARN and unique id as its `sub` and `user_id`, the
//! pair `sts:GetCallerIdentity` answers for the same credential — needed AWS Sign-In, IAM and
//! the token service, and those three are the three
//! `services/service-com-amazonaws-signin-signin` already depends on and mounts on one engine
//! in its own test target (`tests/all/oauth2_token_lifecycle.rs::emulator_with_identity`).
//!
//! Both tables moved there verbatim in rows, as
//! `the_bearer_grant_is_decided_per_audience_over_every_document_form` and
//! `a_minted_token_introspects_as_the_principal_that_minted_it`: every document form (nothing
//! of this service, the action on the requested audience, on another audience only, on both, on
//! every resource, the whole namespace on one audience, an explicit deny beneath a wildcard
//! allow, and the account's own published credential) against each of the three audiences, and
//! the claims of what was minted read back through `IntrospectOAuth2TokenWithIAM`.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
