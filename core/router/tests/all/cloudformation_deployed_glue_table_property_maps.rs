// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove what a CloudFormation-deployed `AWS::Glue::Table` carries in the Data Catalog that a
//! table written through AWS Glue's own API does not — the three key-value property maps of the
//! definition, reported where the write supplied them and absent where it did not, over a
//! declaration stating no property, one naming only a serde and one stating properties at every
//! level. Both writers of that catalog, AWS CloudFormation and AWS Glue, are mounted on one
//! engine by the Glue crate's own suites, so the whole table is driven there instead, with the
//! same rows and the same reads, as
//! `services/service-com-amazonaws-glue-awsglue/tests/all/cfn_deployed_table_property_maps.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
