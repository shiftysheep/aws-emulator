// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! parameter whose ciphertext it takes to KMS —
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/securestring_ciphertext_decrypts_in_kms.rs`,
//! which mounts Systems Manager, KMS, IAM and STS on one engine itself (that crate already
//! reaches all three of those services), so every row it read is read there unchanged.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a suite
//! whose services the owning crate can mount costs that budget nothing when it lives there.
