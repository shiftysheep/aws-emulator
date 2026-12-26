// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the OWNING
//! crate pins over a wider table.
//!
//! What it held — a pool's `CustomEmailSender` "routes all email notifications from a user pool
//! to a Lambda function" (`LambdaConfigType$CustomEmailSender`), so every registration owing an
//! emailed confirmation hands its code to that function, encrypted under the key the pool
//! configured — is driven over far more rows by the Amazon Cognito crate's own suites, each of
//! which stands the same estate up in process:
//! `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/custom_email_sender_sign_up_delivery.rs`
//! (the sign-up delivery itself), `custom_sender_sign_up_delivery_estates.rs` (the same delivery
//! on every feature plan), `custom_email_sender_trigger.rs` (every operation that issues a code)
//! and `custom_sender_kms_key_requirement.rs` (the key the codes are wrapped with). What is
//! DROPPED is this one driving of the sign-up row on the started binary's front door, with the
//! four-service estate built through that front door.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a driving of rows the owning crate already carries is what that budget
//! buys least with.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
