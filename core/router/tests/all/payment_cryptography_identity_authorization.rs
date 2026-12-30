// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It asked who may call the Payment Cryptography CONTROL PLANE: that a call is served only
//! where the identity-based policies in force on the principal its SigV4 credential names allow
//! `payment-cryptography:<OperationName>` on the resource the request addresses, that a create
//! carrying tags performs the tagging action besides its own and is decided with those tags in
//! the condition context, and that a refused call performs nothing.
//!
//! Those rules are now read over the same three services — this control plane with the IAM and
//! STS services its principals are made with, on one shared engine — in the owning service
//! crate, whose test target links that crate alone rather than every service this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget:
//! `services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/tests/all/resource_policy.rs`,
//! module `identity_authorization`.
