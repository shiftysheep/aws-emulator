// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts.
//!
//! It read the VERB an API Gateway `AWS` integration makes its backend request with — the verb
//! the integration DECLARES travels to the addressed api unchanged, whatever verb the client
//! called the method with — together with what the stream api's endpoint dispatches on it: that
//! endpoint binds its whole API to one method, so a request arriving on any other verb names no
//! route there, is answered with the bare element naming the fault under a 4xx, and runs no
//! operation, which the stage then relays through the integration response selecting that class.
//!
//! Its three services — API Gateway, the stream api and IAM — are all mounted by the API Gateway
//! crate's own test target (the stream api as a dev-dependency, IAM as a dependency), so it
//! needed none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rules, rows and reads now sit beside the sibling suites that already own that wire,
//! at `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/\
//! kinesis_backend_verb.rs`.
