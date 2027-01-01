// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! What a CloudFormation stack that deploys an `AWS::Signer::SigningProfile` and the
//! `AWS::Lambda::CodeSigningConfig` trusting its versions publishes — every declared output
//! carrying the identifier the owning service minted — and what such a stack does with a publisher
//! that is no ARN now live in the CloudFormation crate's own suite,
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/code_signing_stack_outputs.rs`,
//! which mounts the same three services on one engine.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
