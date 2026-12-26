// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target mounts.
//!
//! It drove the READ PATH of an API Gateway `AWS` integration to Amazon Kinesis Data Streams,
//! the body an operation with no output members answers, the headers a simulated invocation
//! logs and the capacity mode a create takes — over API Gateway, the stream api and IAM, all
//! three of which the API Gateway crate's own test target mounts, so it needed none of the
//! other service crates this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget.
//!
//! The same rules are now read over the same three services, beside the sibling suite that
//! already owns that wire, at `services/service-com-amazonaws-apigateway-\
//! backplanecontrolservice/tests/all/kinesis_read_path_and_void_answers.rs`.
