// SPDX-License-Identifier: CC0-1.0

//! The integrity checksum a document this service DELIVERS into a caller's Amazon S3 bucket is
//! stored under.
//!
//! Amazon S3 records the checksum algorithm the WRITE that stored an object declared, and every
//! later read of that object reports exactly that algorithm — `GetObject`'s and `HeadObject`'s
//! checksum header, and the `ChecksumAlgorithm` a listing of the bucket reports for the entry.
//! A write that declares NO algorithm is stored under the object store's own default instead, so
//! what a service declares on its write is what a client is later told the object is protected
//! by.
//!
//! A service writes into a caller's bucket through an AWS SDK, and an SDK computes a CRC32
//! checksum for every upload it makes unless the caller asks for another algorithm (the default
//! request checksum calculation of every current SDK), so a document this service delivers
//! carries that checksum under the `FULL_OBJECT` type a one-shot write stores, and a client that
//! downloads the document can verify the bytes it got. Declared here rather than left to the
//! transport: the in-process hop every emulated service shares computes a checksum only where
//! one is asked for (`service_common::s3_client`), so this is the SERVICE stating what its write
//! carries — the same statement the other services of this tree that deliver a generated
//! document make on their own writes.
//!
//! ONE constant for it, so every document a call of this service delivers — the generated flow
//! logs integration template, an exported transit gateway route table, an enclave certificate
//! bundle — is stored under the algorithm its writer computed rather than under a value chosen
//! per call site.
//!
//! It covers the documents a CALL delivers, and not the AMI object a store-image task copies in
//! the background: that copy is the object store's own, written with no algorithm declared, and
//! S3 protects such an object with its own default.

/// The algorithm every such delivery declares, over the whole of the object it writes.
///
/// See the module documentation for why it is this one and why it is stated at all.
pub const DELIVERED_OBJECT_CHECKSUM_ALGORITHM: ::aws_sdk_s3::types::ChecksumAlgorithm =
    ::aws_sdk_s3::types::ChecksumAlgorithm::Crc32;
