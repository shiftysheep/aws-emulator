// SPDX-License-Identifier: CC0-1.0

//! Why the TAG surface's resource refusal is NOT one of this API's untyped refusals.
//!
//! Two refusals of this API name their error shape nowhere — the one a bot read states for a
//! bot it cannot report ([`crate::service::untyped_bot_refusal`]) and the one a security-group
//! read states for a group it cannot report
//! ([`crate::service::untyped_security_group_refusal`]) — so a reader of those two modules
//! naturally asks whether the `/tags/{arn}` surface's refusal of an ARN it cannot resolve is a
//! third. It is not: that refusal NAMES a shape on the recorded wire, so it is rendered the way
//! every other modelled failure of this service is, through the framework's own `restJson1`
//! error serializer — the shape in the `x-amzn-errortype` header and in the body's `__type`, at
//! the status the model declares for `ResourceNotFoundError` (`@httpError(404)`), which is the
//! only reason a tag read, a tag write or an untag answers that status.
//!
//! What that surface does state of its own is the SENTENCE
//! ([`crate::state::TAG_RESOURCE_GONE_MESSAGE`]), which names the resource it was asked about
//! rather than the network behind the ARN, and which the three operations on the surface share
//! ([`crate::ops::list_tags_for_resource`], [`crate::ops::tag_resource`],
//! [`crate::ops::untag_resource`]).
