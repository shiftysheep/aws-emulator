// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crates now pin.
//!
//! The suite that stood here signed a user in, read the issuer off the token the pool minted,
//! and asserted which `Logins` provider names an identity pool admits that token under: the
//! issuer the pool announces, its documented `cognito-idp.<region>.<domain>/<UserPoolId>`
//! provider name, and neither the documented spelling of another Region nor that authority
//! under another pool's id.
//!
//! Both halves are pinned by the crates that own them, with more rows than this suite carried:
//!
//! * which provider names resolve to one pool's login, and in which order, by
//!   `services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/tests/all/login_issuer_precedence.rs`
//!   and `published_issuer_documents.rs` beside it (whose crate links the user pools service,
//!   so the token it redeems is one that service minted);
//! * which issuer a pool publishes, under which names it answers, and that its documents are
//!   served there, by
//!   `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/token_issuer_is_the_pools_provider_name.rs`,
//!   `token_issuer_endpoint.rs` and `pool_issuer_is_reachable_when_served.rs`.
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose every leg is pinned in a crate that links the services that leg needs is where
//! that reach is bought without losing coverage. It asserts nothing, on purpose.
