// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crate now pins.
//!
//! The suite that stood here declared a user pool through a CloudFormation stack, read the
//! `ProviderName` attribute the stack reports for it and the `iss` claim of the tokens that
//! pool mints, and asserted the two name one provider — with the pool's documented
//! `cognito-idp.<region>.<domain>/<UserPoolId>` form as the attribute and the base this
//! emulator serves the pool's OpenID Connect documents at as the claim.
//!
//! The rule is pinned by the crate that owns the pool, with more rows than this suite carried:
//! `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/token_issuer_is_the_pools_provider_name.rs`
//! (the provider name beside the minted claim, across Regions and issuer configurations),
//! `pool_issuer_address.rs`, `token_issuer_endpoint.rs` and
//! `discovery_document_states_its_own_address.rs`. What CloudFormation reports for a declared
//! resource's attributes is pinned by the CloudFormation crate's own suites
//! (`services/service-com-amazonaws-cloudformation-cloudformation/tests/all/`).
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose every leg is pinned in a crate that links the services that leg needs is where
//! that reach is bought without losing coverage. It asserts nothing, on purpose.
