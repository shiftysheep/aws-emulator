// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target mounts, and its whole rule is read there.
//!
//! It drove a manual-approval decision and the refused replay of its spent token over
//! CodePipeline, Amazon S3, IAM, STS and CloudTrail on one engine, and read both records back
//! through `cloudtrail:LookupEvents`: that a served control-plane call is recorded under its
//! own `eventName` with the serving service's `eventSource`, the `Management` category,
//! `readOnly` from the operation's own semantics and the parameters the request carried; that
//! a call made with a role session's credentials is attributed to the SESSION's own ARN with
//! the issuing ROLE as its `sessionContext.sessionIssuer.arn`; and that a refused call
//! records the fault shape's name as `errorCode` with the message the caller saw and no
//! `responseElements`. Each of those services is a dependency or a dev-dependency of
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709`, so the suite needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! The same rule, over the same services mounted on one shared engine, now runs at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/audited_approval_decisions.rs`,
//! which also holds the harness its sibling (the per-caller half, now
//! `tests/all/audited_approval_attribution.rs`) reads event history through.
