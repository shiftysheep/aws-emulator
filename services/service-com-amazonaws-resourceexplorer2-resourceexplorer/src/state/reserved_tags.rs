// SPDX-License-Identifier: CC0-1.0

//! The rule every caller-supplied TAG KEY of this service is judged by, and the error
//! channel the tagging plane carries its refusal of one in.
//!
//! A tag key in the `aws:` namespace is reserved for Amazon Web Services itself, so no
//! customer request may set one. The rule is here, in one place, because more than one
//! operation writes caller-supplied tags — `TagResource` on a view or an index,
//! `CreateIndex` and `CreateView` on the resource they create — and a key one of them
//! refused must not be a key another stored: the tags of a view and of an index are read
//! back by the same `ListTagsForResource` and matched by the same `tag:` filter, so they
//! cannot disagree about which keys can exist.
//!
//! The refusal is answered BEFORE any write, so a request carrying one reserved key leaves
//! none of its pairs behind: a partially applied tag write is a state no retry can reason
//! about.
//!
//! ## The class `TagResource` refuses in
//!
//! `TagResource`, `UntagResource` and `ListTagsForResource` share one route
//! (`/tags/{resourceArn}`, by method) and are answered by the resource-tagging plane in
//! front of this service, which names its refusals with its OWN error vocabulary rather
//! than with the shapes this model declares — `BadRequestException`, which no shape of
//! this model is. That class, its status and the shape its body is written through come
//! from the shared [`::service_common::tagging_refusal`], so two services fronted by that
//! plane cannot drift in the code a client branches on; only the SENTENCE is this
//! service's, and it is fixed text ([`RESERVED_TAG_KEY_MESSAGE`]).
//!
//! An operation that CREATES a resource is not that plane: it judges the tag map as one of
//! its own input members and answers its modelled `ValidationException`, carrying the same
//! sentence, so the same rule reads the same way whichever operation refused it.
//!
//! ## Who the rule is about
//!
//! The namespace belongs to Amazon Web Services: a CALLER may not name a key in it. But the
//! keys in it EXIST — AWS's own services write them, through no public API at all, which is how
//! an index or a view a CloudFormation stack provisioned carries the three records that service
//! keeps about every resource it provisions. So the reservation is a rule about WHO states the
//! key, not about the key alone ([`TagKeyOrigin`], [`tag_key_origin`]).
//!
//! In this emulator one service reaches another ONLY through the in-process callback
//! ([`::smithy_server_runtime::OperationContext::callback`]), so that callback is the inside
//! path, and the signal is the [`::smithy_server_runtime::CallbackRecursionDepth`] request
//! EXTENSION the framework's callback transport stamps on every in-process call. An extension
//! never travels over the wire: nothing a client can send — on any socket, signed with any
//! credential — sets it, so a client's reserved key is refused exactly as before.

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_common::tagging_refusal::{TaggingRefusal, TAG_BAD_REQUEST};
use ::smithy_server_runtime::OperationError;

use crate::scaffolded::Scaffolded;

/// The tag-key namespace Amazon Web Services reserves for itself.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// How a refusal of a reserved tag key reads: ENTIRELY fixed text, carrying nothing of the
/// request — not the key that was rejected, not the resource it was addressed to.
pub const RESERVED_TAG_KEY_MESSAGE: &str =
    "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)";

/// Whether `key` is in the reserved namespace.
///
/// Compared case-insensitively, like every other Resource Explorer comparison, and on the
/// key's leading BYTES rather than by slicing it, so a key whose first characters are
/// outside ASCII is judged rather than panicking on a character boundary.
#[must_use]
pub fn is_reserved_tag_key(key: &str) -> bool {
    key.get(..RESERVED_TAG_KEY_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(RESERVED_TAG_KEY_PREFIX))
}

/// Which path a tag write arrived on, which is what decides whether a key in the reserved
/// namespace may be stored ([`holds_reserved_tag_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagKeyOrigin {
    /// A request a CLIENT made, arriving from a socket. A key in the reserved namespace is
    /// AWS's own, so such a request may not write one.
    Caller,
    /// A request another emulated service made in-process, while provisioning or managing a
    /// resource of its own — the path the tags AWS sets from inside itself arrive on, which no
    /// client's request can be. A key in the reserved namespace travels on it.
    Service,
}

/// Where the tag keys this request names came from: see this module's own documentation for
/// why the extension is the signal and why a client cannot forge it.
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

/// Whether any key of `tags` is one this request may not name — the question every operation
/// that writes a tag map asks before it writes any of it.
///
/// `origin` is WHO named the keys ([`tag_key_origin`]): the reservation is AWS's rule for a
/// CALLER's request, while the tags in that namespace are AWS's own to set from inside itself,
/// so a request another emulated service made in-process names no key this service refuses.
#[must_use]
pub fn holds_reserved_tag_key<'a, I>(keys: I, origin: TagKeyOrigin) -> bool
where
    I: IntoIterator<Item = &'a String>,
{
    origin == TagKeyOrigin::Caller && keys.into_iter().any(|key| is_reserved_tag_key(key))
}

/// The tagging plane's refusal of a reserved tag key: the plane's own error code and
/// status, with this service's fixed sentence.
#[must_use]
fn reserved_tag_key_refusal() -> TaggingRefusal {
    TaggingRefusal::worded(&TAG_BAD_REQUEST, RESERVED_TAG_KEY_MESSAGE)
}

/// The error channel of a tagging-plane operation: the scaffold wrapper every other
/// operation of this crate carries, or a refusal the plane words itself.
///
/// Generic over the operation's modelled error enum, so the second channel is spelled once
/// for every operation the plane fronts. The wrapper is kept so a handler still reaches the
/// modelled errors and the refusals `Scaffolded` offers.
#[derive(Debug)]
pub enum TaggingError<E> {
    /// A modelled error, or a refusal the scaffold channel words.
    Scaffolded(Scaffolded<E>),
    /// A refusal the resource-tagging plane words itself: its code, its status and the
    /// shape its body is written through are the plane's.
    Refused(TaggingRefusal),
}

impl<E> TaggingError<E> {
    /// The plane's refusal of a request that would set a tag key in the reserved
    /// namespace.
    #[must_use]
    pub fn reserved_tag_key() -> Self {
        Self::Refused(reserved_tag_key_refusal())
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for TaggingError<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Scaffolded(error) => write!(f, "{error}"),
            Self::Refused(refusal) => write!(f, "{refusal}"),
        }
    }
}

/// `source()` forwards to the wrapped error rather than taking the default `None`, so a
/// modelled error's own `source()` is preserved through the channel.
impl<E: ::std::error::Error + 'static> ::std::error::Error for TaggingError<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Scaffolded(error) => error.source(),
            Self::Refused(refusal) => refusal.source(),
        }
    }
}

/// Every method delegates to the channel the active variant belongs to, so a modelled
/// error renders exactly as it does for every other operation and only the plane's own
/// variant answers the plane's code.
impl<E: OperationError> OperationError for TaggingError<E> {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::Scaffolded(error) => error.as_serializable(),
            Self::Refused(refusal) => refusal,
        }
    }

    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::Scaffolded(error) => error.variant_schema(),
            Self::Refused(refusal) => refusal.schema(),
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Scaffolded(error) => error.shape_name(),
            Self::Refused(refusal) => refusal.error_code(),
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Scaffolded(error) => error.http_status(),
            Self::Refused(refusal) => refusal.http_status(),
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Scaffolded(error) => error.query_error_code(),
            // No `awsQueryError` trait to honour: the plane's class is in no model, and
            // this service speaks restJson1 in any case.
            Self::Refused(_) => None,
        }
    }
}

/// Lets a refusal the scaffold channel words lift into this channel, so a handler keeps
/// writing `?` and `.into()`.
impl<E> From<Scaffolded<E>> for TaggingError<E> {
    fn from(scaffolded: Scaffolded<E>) -> Self {
        Self::Scaffolded(scaffolded)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        holds_reserved_tag_key, is_reserved_tag_key, TagKeyOrigin, RESERVED_TAG_KEY_PREFIX,
    };

    /// RULE: a tag key is reserved exactly when it BEGINS with the reserved namespace,
    /// compared without regard to case — not when it merely contains or ends with it.
    ///
    /// The rows span what the rule generalises over: the casing of the prefix, what
    /// follows it (a name, nothing at all, another prefix), where in the key it occurs,
    /// and keys outside ASCII or shorter than the prefix itself.
    #[test]
    fn a_reserved_tag_key_is_one_that_begins_with_the_reserved_namespace() {
        let rows: &[(&str, bool)] = &[
            ("aws:team", true),
            ("AWS:team", true),
            ("Aws:Team", true),
            ("aWs:", true),
            ("aws:aws:team", true),
            ("aws", false),
            ("aws-team", false),
            ("awsteam", false),
            ("team:aws:", false),
            ("stage", false),
            ("", false),
            ("aw", false),
            ("ключ", false),
            ("\u{1f511}aws:", false),
            (" aws:team", false),
        ];
        for (key, reserved) in rows {
            assert_eq!(
                is_reserved_tag_key(key),
                *reserved,
                "case {key:?}: expected reserved={reserved}, got {}",
                is_reserved_tag_key(key)
            );
        }
        assert!(
            is_reserved_tag_key(RESERVED_TAG_KEY_PREFIX),
            "the reserved namespace itself is a reserved key"
        );
    }

    /// RULE: a key in the reserved namespace is refused to the CALLER that named it and
    /// admitted on the in-process path a provisioning service's own call arrives on, whichever
    /// key set it travels in.
    ///
    /// The rows span what the rule generalises over: a set with no reserved key, one whose only
    /// key is reserved, one that mixes the two, a reserved key under either casing, and the
    /// empty set.
    #[test]
    fn a_reserved_tag_key_is_refused_to_a_caller_and_admitted_to_a_service() {
        let rows: &[(&str, &[&str], bool)] = &[
            ("no reserved key", &["stage", "team"], false),
            ("one reserved key", &["aws:cloudformation:stack-name"], true),
            ("a reserved key beside an ordinary one", &["stage", "AWS:cloudformation:stack-id"], true),
            ("a reserved key in another case", &["Aws:cloudformation:logical-id"], true),
            ("no key at all", &[], false),
        ];
        for (case, keys, refused_from_a_caller) in rows {
            let keys: Vec<String> = keys.iter().map(|key| (*key).to_string()).collect();
            let from_a_caller = holds_reserved_tag_key(keys.iter(), TagKeyOrigin::Caller);
            assert_eq!(
                from_a_caller, *refused_from_a_caller,
                "case {case:?}: expected refused={refused_from_a_caller} from a caller, got \
                 {from_a_caller}"
            );
            let from_a_service = holds_reserved_tag_key(keys.iter(), TagKeyOrigin::Service);
            assert!(
                !from_a_service,
                "case {case:?}: expected the in-process path to admit every key, got refused"
            );
        }
    }
}
