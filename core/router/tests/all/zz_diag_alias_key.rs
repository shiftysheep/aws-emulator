// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It was added under a diagnostic name while a build on a project whose `encryptionKey` names
//! an alias-form KMS key was being traced across the assembled emulator and the started binary.
//! The rule it ended up carrying — that every spelling of one key seals the build's output under
//! the key the reference resolves to, and that a reference resolving to no key fails the build at
//! its upload — lives in the CodeBuild crate's own
//! `tests/all/artifact_sealed_under_an_aliased_key.rs`, which mounts the four services the rule
//! needs and reads the object back through Amazon S3's own reads.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget. It follows the same
//! pattern as `zz_diag_codebuild_hang.rs`, retired beside it.
