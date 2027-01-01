// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is read, on a router that VERIFIES
//! request signatures and over the same Regions, by the sibling named below, and the per-Region
//! read-backs it made are read in the crate that owns them.
//!
//! The rule — a client addresses the REGIONAL endpoint of the Region its credential scope names,
//! and CloudFormation's resource providers are clients like any other, so a stack deployed
//! through a Region's endpoint installs its resources THERE whatever Region that is — is read by:
//!
//! * `cloudformation_bucket_beside_another_services_types.rs` beside this file, on a router with
//!   request authentication ON (which is what makes the Region judgement observable at all),
//!   over the same Regions including the one whose buckets report an EMPTY `LocationConstraint`,
//!   and for a bucket whose name the template spells and one it leaves to CloudFormation — with
//!   the bucket declared beside another service's types, which is strictly more than a stack of
//!   S3 resources alone can show;
//! * `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/bucket_created_in_the_stacks_own_region.rs`,
//!   which deploys the bucket in four Regions and reads back, at THAT Region's endpoint, that
//!   Amazon S3 holds it, the Region its location document reports, and the sub-resource
//!   configuration the provider applied after the create — the follow-up call a wrongly addressed
//!   endpoint refuses;
//! * `…/tests/all/plain_bucket_variant_in_a_stack.rs` in that crate, which deploys the plain
//!   bucket in four Regions and reads it back through `HeadBucket` at each Region's endpoint;
//! * and the sub-resource configurations this suite read per Region are pinned in that same
//!   crate by `…/tests/all/bucket_default_encryption.rs` (the `PutBucketEncryption` a declared
//!   `BucketEncryption` becomes) and `…/tests/all/declared_bucket_policy_is_applied.rs` (the
//!   policy an `AWS::S3::BucketPolicy` installs on the bucket it names).
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at its link ceiling, so a suite
//! whose rule the sibling beside it reads over the same Regions is not kept here as well. Nothing
//! imported anything from it.
