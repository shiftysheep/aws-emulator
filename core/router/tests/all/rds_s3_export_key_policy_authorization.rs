// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a rule the OWNING crate pins over a wider
//! table, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! It drove which KMS keys an export is accepted under and which it is refused for: a key AWS
//! KMS holds nothing under, one it holds unusable, and one whose KEY POLICY withholds either of
//! the two operations `KmsKeyId` documents, each answered with the modelled
//! `KMSKeyNotAccessibleFault` naming the reference the request spelled — with a key whose
//! authorities admit the export as the control. Every rule it read is pinned, over a table at
//! least as wide, by the crate that OWNS the operation, and over the same four services on ONE
//! engine, because that crate mounts Amazon S3, IAM and AWS KMS beside Amazon RDS "exactly as the
//! assembled router mounts them":
//!
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/snapshot_export_to_s3.rs` —
//!   "every condition that leaves the key named by `KmsKeyId` unable to encrypt the export — a
//!   key KMS holds nothing under, a key it holds disabled, and a key whose own policy withholds
//!   either of the two KMS operations the export performs on it — is answered with the one
//!   `KMSKeyNotAccessibleFault` and the single sentence that fault carries here, naming the key
//!   reference the request passed and nothing else", beside the accepted export that completes
//!   with its objects under its prefix.
//! * `.../tests/all/export_key_reference_forms_precede_the_source.rs` — the spellings `KmsKeyId`
//!   admits, which one key is selected by and which one sentence names identically.
//! * `.../tests/all/export_key_condition_precedes_the_source.rs` and
//!   `.../tests/all/export_key_condition_outranks_the_other_refusals.rs` — the condition keys the
//!   export's own KMS calls carry, and where that decision stands among the other refusals.
//! * `.../tests/all/export_key_grant_and_object_encryption.rs` — what an ACCEPTED export leaves
//!   on the key and on its objects, which is where this file's companion diagnostic moved.
//!
//! Why it is empty: this one integration-test target links every service crate of the workspace,
//! and the x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. A second driving of a
//! rule the owning crate already pins, needing only services that crate's own tests mount, is the
//! first thing to go. The file is left without items because this fixer's tool set can write a
//! file but not remove one; the next change able to delete a file should delete it.
