// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: both halves of the rule it read are read elsewhere, each
//! over a WIDER table than this suite drove.
//!
//! The rule — the physical resource id a stack reports for a resource (the value `Ref` resolves
//! to) IS the identifier the owning service's own API accepts for it, so a client holding only
//! that value can hand it to any operation of that service keyed by it — is a JOIN of two
//! statements, and each is pinned where it belongs:
//!
//! * WHICH handle each bucket variant publishes: `cloudformation_provisions_s3tables_table_buckets.rs`
//!   beside this file pins the table bucket's (`arn:aws:s3tables:…:bucket/<name>`) and the plain
//!   bucket's bare name, `cloudformation_provisions_s3vectors_resources.rs` the vector bucket's
//!   ARN, and the CloudFormation crate's own
//!   `tests/all/s3tables_table_bucket_physical_id.rs` reads the tracked id back through
//!   `DescribeStackResources` and resolves it with `GetTableBucket` over a table spanning the
//!   declared and the generated name, the properties stated beside it, and a re-deploy that
//!   renames the bucket. `tests/all/plain_bucket_variant_in_a_stack.rs` in that crate deploys all
//!   three variants in ONE template and resolves each published handle in the service that owns
//!   it.
//! * THAT the owning service keys its operations by that identifier: Amazon S3 Tables' own crate
//!   drives `CreateNamespace`, `GetNamespace`, `ListNamespaces`, `CreateTable`, `ListTables`,
//!   `ListTableBuckets` and its policy, tagging, encryption and maintenance operations by the
//!   table bucket ARN throughout its test target (`namespace_and_table_lifecycle.rs`,
//!   `list_namespaces.rs`, `table_bucket_policy.rs`, `table_bucket_encryption_delete_reach.rs`
//!   among them), which is a wider set of operations than the six rows here.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory and stands at its link ceiling, so a suite
//! whose halves are both read elsewhere is not kept here as well. The helpers it imported from
//! `cloudformation_provisions_s3tables_table_buckets.rs` all keep other callers.
