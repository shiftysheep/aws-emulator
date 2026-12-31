// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every half of the rule it read is read elsewhere, each
//! over a WIDER table than this suite's.
//!
//! It read what a Bedrock Agent ingestion writes into its knowledge base's OpenSearch
//! Serverless collection, at the address the collection publishes. Both halves stay:
//!
//! * the CONTENT half — which fields a chunk is written into, how many values it carries, what
//!   the collection's `data` access policies decide about the knowledge base's role, and what a
//!   data source's `dataDeletionPolicy` does to those documents — is the table in the owning
//!   crate's own suite,
//!   `services/service-com-amazonaws-bedrockagent-amazonbedrockagentbuildtimelambda/tests/all/ingestion_writes_the_bound_collection_index.rs`,
//!   which mounts the same three services on one engine (Amazon S3, this ingestion's own plane
//!   and the collection) and varies the source-document count, the bound index's declared value
//!   count and both `DataDeletionPolicy` values, with a sibling data source in every row;
//! * the ADDRESS half — that a stock OpenSearch client reaches the collection at the host it
//!   publishes as `collectionEndpoint` — is pinned beside this file by
//!   `all/aoss_published_collection_endpoint_dialled_by_a_stock_client.rs`, which dials that
//!   published address over a socket rather than through the reserved path namespace, and by
//!   `all/aoss_published_endpoint_outlives_collection_mutations.rs`.
//!
//! The collection's REST surface itself is
//! `services/service-com-amazonaws-opensearchserverless-opensearchserverless/tests/all/collection_data_plane.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
