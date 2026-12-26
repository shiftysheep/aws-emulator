// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of rules the OWNING crates now pin.
//!
//! The suite that stood here minted a user pool's tokens through one endpoint, read the `iss`
//! claim an API Gateway `COGNITO_USER_POOLS` authorizer published to its integration, and
//! asserted that the issuer is the base this emulator SERVES that pool's OpenID Connect
//! documents at — dereferencing the discovery document and the key set under it — for a pool
//! created through this emulator's served address and for one created through the service's
//! published regional host.
//!
//! Both halves are pinned by the crates that own them, with more rows than this suite carried:
//!
//! * what the authorizer publishes to its integration, by
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_claims_iss_is_the_served_issuer.rs`
//!   (and `stage_jwt_authorizer_trusts_a_served_issuer_by_either_name.rs` beside it, for the
//!   second spelling of one pool's issuer);
//! * which issuer a pool publishes and that its documents are served under it, by
//!   `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/pool_issuer_is_reachable_when_served.rs`,
//!   `token_issuer_endpoint.rs`, `token_issuer_host_form.rs` and
//!   `discovery_document_states_its_own_address.rs`.
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose every leg is pinned in a crate that links the services that leg needs is where
//! that reach is bought without losing coverage. It asserts nothing, on purpose.
