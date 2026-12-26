// SPDX-License-Identifier: CC0-1.0

//! The faults in a TAG request's own SHAPE, and the sentences the tagging front end
//! states them in.
//!
//! A tag request's shape is decided by the request alone — the map it carries, not the
//! resource it names — so such a fault is answered before the `resourceArn` is resolved
//! (`crate::service::tag_contract`), in the one 400 the two tag operations declare
//! (`BadRequestException`).

/// The sentence a tag request earns when the map of tags it would add carries no entry
/// at all.
///
/// FIXED TEXT in its entirety: `TagResource$tags` is `@required` and `TagMap` is
/// `@length {min: 1, max: 50}`, so a map with no entry asks for nothing to be assigned
/// — a fault in the request's own shape, which the tagging front end states by naming
/// the member and the rule rather than as the framework's constrained-leaf report. It
/// echoes nothing the request carried, there being nothing of the map to echo.
pub const EMPTY_TAG_MAP_MESSAGE: &str = "Invalid request input, expected non-empty tags map";

/// The tag-key namespace Amazon Web Services keeps for its OWN tags: a key in it is a
/// system tag, which a caller may neither set nor remove.
///
/// `TagKey` carries no `@pattern`, so this namespace is not a modelled constraint —
/// it is the tagging rule AWS states for every taggable resource, and it is the
/// namespace this emulator itself writes in ([`super::CLUSTER_NAME_TAG`] is one such
/// key), which is exactly why a caller cannot.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// Whether `key` is in the reserved [`RESERVED_TAG_KEY_PREFIX`] namespace.
///
/// The prefix is matched case-insensitively, deliberately a SUPERSET of the rule as
/// written: tag keys are case-sensitive, and the reserved prefix is documented in
/// lower case only, so a key cannot leave the reserved namespace by changing the case
/// of the prefix alone.
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// The sentence a request that would write or remove a system tag earns.
///
/// FIXED TEXT in its entirety: the refusal is about WHO the caller is — an end user,
/// not the service that owns the namespace — rather than about the key's shape, so it
/// names neither the offending key, nor the member it arrived in, nor the resource
/// the request addressed. Every key in the namespace is refused for the same reason,
/// so one request earns this one sentence whatever order its keys arrive in.
pub const SYSTEM_TAG_MUTATION_MESSAGE: &str =
    "Caller is an end user and not allowed to mutate system tags";
