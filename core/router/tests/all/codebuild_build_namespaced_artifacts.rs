// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! The rule it carried — that the namespace a build's output destination asks for is the
//! build's own half of its id, that the destination's `path`, `name`, `namespaceType` and
//! `packaging` compose the key the objects land at, and that `Build$artifacts.location`
//! addresses what was put there — now lives in the CodeBuild crate's own
//! `tests/all/build_artifact_namespace.rs`.
//!
//! It moved because it needs only the three services that crate's own suites already mount on
//! one engine (CodeBuild, Amazon S3 and IAM), and because this crate's one integration-test
//! target links every service crate: its compiled code has to stay inside the link budget, so a
//! suite that does not need the assembled router belongs in the crate that owns the rule. The
//! file is left without items for that same reason, as `zz_diag_codebuild_hang.rs` is.
