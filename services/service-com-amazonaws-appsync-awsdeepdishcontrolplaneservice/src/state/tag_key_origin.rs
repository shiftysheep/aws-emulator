// SPDX-License-Identifier: CC0-1.0

//! WHO is naming the tag keys a request carries, which is what the reserved namespace is a rule
//! about.
//!
//! `TagKey`'s own expression rules the prefix [`super::RESERVED_TAG_KEY_PREFIX`] names out
//! (`^(?!aws:)[ a-zA-Z+-=._:/]+$`), and this service states why in words: a customer "cannot set
//! tag keys starting with aws:". Yet tags under that prefix EXIST on this service's resources —
//! AWS's own services write them through no public call at all, which is how an API a
//! CloudFormation stack provisioned carries the three records that service keeps about every
//! resource it manages. So the reservation is a rule about who states the key, not about the key
//! alone, and what a tag write needs to know beside the tags is which of the two made it.
//!
//! In this emulator one service reaches another ONLY through the in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]), so that callback IS the inside
//! path, and the signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request
//! EXTENSION the framework's callback transport stamps on every in-process call. An extension
//! never travels over the wire: nothing a client sends — on any socket, under any credential —
//! sets it, so a client's reserved key is refused whatever its request carries.
//!
//! The allowance is on the PATH rather than on which key is named: this service cannot tell which
//! service is calling, so a service that takes tags from its OWN caller and forwards them drops
//! the reserved ones itself.

/// Which path a tag write arrived on, which is what decides whether a key under the reserved
/// prefix may be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made, arriving from a socket: a key under the reserved prefix is
    /// AWS's own, so such a request may neither set nor remove one.
    Caller,
    /// A request another emulated service made in-process while provisioning or managing a
    /// resource of its own — the path the tags AWS sets from inside itself arrive on, which no
    /// client's request can be.
    Service,
}

/// Where the tag keys this request names came from: see this module's own documentation for why
/// the extension is the signal and why a client cannot forge it.
#[must_use]
pub fn tag_key_origin(ctx: &::smithy_server_runtime::OperationContext<'_>) -> TagKeyOrigin {
    match ctx
        .parts()
        .extensions
        .get::<::smithy_server_runtime::CallbackRecursionDepth>()
    {
        Some(_) => TagKeyOrigin::Service,
        None => TagKeyOrigin::Caller,
    }
}

/// Whether a request from `origin` may write the key `key`, as far as the RESERVED PREFIX is
/// concerned: a caller may not name one, and the in-process provisioning path may.
///
/// The ONE reading of that split for every tag-writing path of this service — the `tags` map a
/// create carries, `TagResource` and the keys `UntagResource` removes — so no two of them come
/// to read it differently. The namespace is AWS's whichever way a caller reaches for a key in
/// it, so a request asking for one to be REMOVED is refused exactly as one asking for it to be
/// set is. Every OTHER ground a key can be refused on — its length, the alphabet a tag may hold
/// — holds on both paths, and is judged where it was before
/// ([`super::tag_key_refusal`]).
#[must_use]
pub fn reserved_key_admitted(key: &str, origin: TagKeyOrigin) -> bool {
    origin == TagKeyOrigin::Service || !super::is_reserved_tag_key(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key under the reserved prefix is refused to a CALLER whatever case it spells the
    /// prefix in, and travels on the in-process provisioning path; a key that merely CONTAINS
    /// the prefix is nobody's reserved key and travels on both.
    ///
    /// The rows span the case of the prefix, the prefix alone, the three keys CloudFormation
    /// records about a resource it provisioned, a key carrying the prefix elsewhere and a key
    /// with none of it.
    #[test]
    fn the_reserved_prefix_is_refused_to_a_caller_and_travels_on_the_service_path() {
        // (case, the key, whether it sits under the reserved prefix)
        let rows: &[(&str, &str, bool)] = &[
            ("a lower-case prefix", "aws:cloudformation:stack-name", true),
            ("an upper-case prefix", "AWS:CloudFormation:StackId", true),
            ("a mixed-case prefix", "Aws:cloudformation:logical-id", true),
            ("the prefix alone", "aws:", true),
            ("the prefix elsewhere in the key", "team:aws:owned", false),
            ("a key of the caller's own", "team", false),
        ];
        for (case, key, reserved) in rows {
            assert_eq!(
                super::super::is_reserved_tag_key(key),
                *reserved,
                "case {case:?}: expected the key to be reserved: {reserved}, got {key:?}"
            );
            assert_eq!(
                reserved_key_admitted(key, TagKeyOrigin::Caller),
                !*reserved,
                "case {case:?}: expected a caller's key {key:?} to be admitted: {}",
                !*reserved
            );
            assert!(
                reserved_key_admitted(key, TagKeyOrigin::Service),
                "case {case:?}: expected the in-process path to admit {key:?}"
            );
        }
    }
}
