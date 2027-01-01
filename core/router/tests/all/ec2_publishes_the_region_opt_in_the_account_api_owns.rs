// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It held the cover for the Region opt-in Amazon EC2 publishes and gates on being the one the
//! Account API owns, with the DynamoDB endpoint — gated on the same fact — agreeing at each
//! step. Those three services are all the cover needs, and the EC2 crate already takes the
//! Account API as a dependency of its own opt-in read, so the suite now lives there at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/published_region_opt_in_follows_the_account_api.rs`,
//! mounting the same three services on one engine with every row, assertion and message
//! unchanged.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite, and its compiled code has to stay inside the link budget the
//! release is built under.
