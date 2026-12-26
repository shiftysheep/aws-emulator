// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite the OWNING crate now carries.
//!
//! What it held — MediaLive's channel-role check and the atomicity of `CreateChannel`, over
//! every form of the role a request can name (whether IAM holds the role at all, the form of
//! the trust policy a held role carries, whether the value is an IAM role ARN at all, whether
//! the request names a role in the first place), the ordering that judges the role before any
//! precondition on the resources the request references, and the corrected create that
//! succeeds because the refused ones stored nothing — needs MediaLive and IAM and nothing
//! else, which is a pair the OWNING crate's own test binary mounts on one engine.
//!
//! It moved there, row for row, as
//! `services/service-com-amazonaws-medialive-medialive/tests/all/channel_role_trust.rs`,
//! beside `.../request_validation_refusals.rs`, whose role suite pins the same member's
//! malformed-ARN refusal, and `.../input_attachment_lifecycle.rs`, which pins what a
//! channel's DELETE releases.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A suite that needs one service crate and one other belongs in that
//! service's test binary, which no such limit bounds.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
