// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It held the cover for an Amazon EC2 instance PRICED through the AWS Price List API's
//! on-demand lookup: the filter set an instance's own report identifies, the single SKU it
//! selects in each Region and under either attribute that names one, and the `platform` filter
//! that partitions a Region's sweep. That needs Amazon EC2 and the Price List API and nothing
//! else, so the suite now lives in the EC2 crate, which takes that service as a test-only
//! dependency the way it already takes Resource Groups, AWS Organizations and Systems Manager,
//! at
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/instance_priced_through_the_price_list.rs`
//! — mounting the same two services on one engine, with every row, assertion and message
//! unchanged.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite, and its compiled code has to stay inside the link budget the
//! release is built under.
