// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it now lives in the crate that owns the service it
//! drove, the way the other empty suite files beside it do (`opensearch_log_publishing_turned_on_by_an_update`,
//! `opensearch_published_endpoint_indexes_what_its_grant_admits`): `automod` declares this
//! file as a module of this target with nothing in it.
//!
//! What it read — a VPC-access Amazon OpenSearch Service domain holding one elastic network
//! interface per data node in the subnets its placement named, and a configuration change
//! that re-provisions the cluster replacing every one of them while a change that
//! re-provisions nothing leaves each node reached where it was — is read in full by
//! `services/service-com-amazonaws-opensearch-amazonopensearchservice/tests/all/
//! domain_vpc_network_interfaces.rs`, which mounts Amazon EC2 beside that service on ONE
//! shared engine and reads every interface back through EC2's own
//! `DescribeNetworkInterfaces`, exactly as this file did, over the same table of placements
//! and the same table of changes.
//!
//! It belongs there rather than here because this binary links every service crate and every
//! suite of this directory and is already at the size the merge gate may link.
