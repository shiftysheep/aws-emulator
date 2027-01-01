// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty and carries no test; `automod` declares it as a
//! module of this target with nothing in it.
//!
//! What it held — that a Spot Fleet ACTS UNDER the role the request hands EC2, so a role this
//! account's IAM does not hold, or one whose trust policy does not let
//! `spotfleet.amazonaws.com` assume it, is refused `InvalidSpotFleetRequestConfig` (HTTP 400)
//! naming the member at fault, with nothing written and no fleet reported by the read that
//! follows — moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/spot_fleet_role_resolves_in_iam.rs`.
//!
//! Nothing it asserted is unasserted now, and nothing about it is weakened: the IAM store the
//! check reads is already one of that crate's dependencies and its own test target mounts IAM
//! beside EC2 on ONE engine exactly as `core/router/src/lib.rs` mounts them, so every role is
//! still created by a real `iam:CreateRole` and the check still reads the document IAM
//! persisted.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a suite whose services one crate's own test binary already mounts
//! belongs in that binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one; the next change able to delete a file should delete it.
