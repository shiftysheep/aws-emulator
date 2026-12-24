// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It drove TWO reviewers, each with its own role and session, each answering its own
//! pipeline's manual approval with one of the two `ApprovalStatus` values, over CodePipeline,
//! Amazon S3, IAM, STS and CloudTrail on one engine: that a management event records the
//! credential the call it reports was signed with, so each decision is attributed to its own
//! session and to the role that issued it; that a lookup by a caller attribute (`Username`,
//! `AccessKeyId`) reports only that caller's calls; and that the member the serving API
//! itself reports for who last changed the action names the same principal as the record's
//! `userIdentity.arn`. Each of those services is a dependency or a dev-dependency of
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709`, so the suite needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rule, over the same services mounted on one shared engine and through the same
//! harness as its sibling, now runs at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/audited_approval_attribution.rs`.
