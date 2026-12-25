// SPDX-License-Identifier: CC0-1.0

//! Which ARNs address a record this service holds a tag set for.
//!
//! `ListTags`, `CreateTags` and `DeleteTags` resolve their `ResourceArn` against the
//! records this service holds ([`super::ComAmazonawsMqMqState::tags_of`]), which answers
//! "is this resource here" — an ARN naming something of a kind this service tags nothing
//! of and an ARN naming a resource of a taggable kind that is simply not held both fail
//! that lookup. The two are told apart by [`addresses_taggable_resource`], which is what
//! [`unresolved_resource_arn`] classifies a failed lookup with.
//!
//! RULE: a tag operation whose `ResourceArn` addresses a taggable resource of this
//! service's namespace that the service does not hold is refused as a MISSING RESOURCE —
//! `NotFoundException`, HTTP 404, [`RESOURCE_NOT_FOUND_MESSAGE`] — on every tag operation,
//! read and write alike, while a value that addresses no taggable resource of this service
//! at all is the request's own fault and stays a BAD REQUEST naming that value
//! ([`resource_arn_does_not_exist_message`]) at HTTP 400.
//!
//! The ARN itself is read by the one shared parse (`service_common::arn`), held to this
//! service's own namespace, so both resource forms AWS writes (`<type>:<id>` and
//! `<type>/<id>`) read alike here and nothing re-splits an ARN by hand.

use super::ARN_VENDOR;
use super::ARN_RESOURCE_TYPE_BROKER;

/// The resource type a configuration's ARN names, as this service mints one
/// (`configuration:<id>`) — the companion of [`ARN_RESOURCE_TYPE_BROKER`].
pub const ARN_RESOURCE_TYPE_CONFIGURATION: &str = "configuration";

/// The resource types this service holds a tag set for: a broker and a configuration, the
/// two records [`super::ComAmazonawsMqMqState::tags_of`] resolves a `ResourceArn` to.
pub const TAGGABLE_RESOURCE_TYPES: &[&str] =
    &[ARN_RESOURCE_TYPE_BROKER, ARN_RESOURCE_TYPE_CONFIGURATION];

/// The sentence Amazon MQ refuses a tag operation whose `ResourceArn` addresses no
/// taggable resource of this service at all with ([`UnresolvedResourceArn::Malformed`]):
/// a bad request naming the value it could not resolve — the one the request sent,
/// verbatim. An ARN that DOES address such a resource and is merely not held is the
/// missing resource it is, and reads as [`RESOURCE_NOT_FOUND_MESSAGE`] instead.
#[must_use]
pub fn resource_arn_does_not_exist_message(resource_arn: &str) -> String {
    format!("The resource name (ARN) [{resource_arn}] does not exist")
}

/// How Amazon MQ states that the resource a tag operation's `ResourceArn` addresses is
/// not there.
///
/// The sentence is ENTIRELY fixed: it interpolates nothing from the request — no ARN, no
/// id, no account — so every tag operation of this service answers this one text for a
/// resource it does not hold.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// Why a tag operation's `ResourceArn` resolved to no resource of this service — the
/// classification every tag operation refuses such an ARN by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedResourceArn {
    /// The ARN addresses a taggable resource of this service's own namespace
    /// ([`addresses_taggable_resource`]) that the service does not hold: the resource the
    /// request names is MISSING, which is the not-found class.
    NotFound,
    /// The value addresses no taggable resource of this service at all — it is no ARN, no
    /// ARN of this namespace, or it names a kind this service holds no tag set for: the
    /// request itself is at fault, which is the bad-request class.
    Malformed,
}

/// Which class a `ResourceArn` that [`super::ComAmazonawsMqMqState::tags_of`] resolved to
/// nothing falls into. Shared by every tag operation, so the read and the two mutations
/// classify one ARN identically.
#[must_use]
pub fn unresolved_resource_arn(resource_arn: &str) -> UnresolvedResourceArn {
    if addresses_taggable_resource(resource_arn) {
        UnresolvedResourceArn::NotFound
    } else {
        UnresolvedResourceArn::Malformed
    }
}

/// Whether `resource_arn` is ADDRESSED to one of [`TAGGABLE_RESOURCE_TYPES`] of this
/// service's own namespace, carrying an id, whether or not such a resource is held.
#[must_use]
pub fn addresses_taggable_resource(resource_arn: &str) -> bool {
    if !::service_common::arn::is_resource_arn_of(resource_arn, ARN_VENDOR) {
        return false;
    }
    TAGGABLE_RESOURCE_TYPES.iter().any(|kind| {
        ::service_common::arn::resource_id_of_type(resource_arn, kind)
            .is_some_and(|id| !id.is_empty())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an ARN addresses a taggable record of this service when it is a well-formed
    /// resource ARN of this service's own namespace whose resource field names a broker or
    /// a configuration and carries an id — in either separator form AWS writes — and no
    /// other value does.
    #[test]
    fn only_an_mq_broker_or_configuration_arn_with_an_id_addresses_a_taggable_record() {
        // Rows span what the rule generalises over: both taggable kinds, both resource
        // separators, the resource forms this service mints, a kind it tags nothing of, an
        // id-less and an empty-id resource field, another vendor, another partition, and a
        // value that is no ARN at all.
        let rows: &[(&str, &str, bool)] = &[
            (
                "a configuration, colon form",
                "arn:aws:mq:eu-west-2:123456789012:configuration:c-1111",
                true,
            ),
            (
                "a configuration, slash form",
                "arn:aws:mq:eu-west-2:123456789012:configuration/c-1111",
                true,
            ),
            (
                "a broker, colon form",
                "arn:aws:mq:us-east-1:123456789012:broker:b-2222",
                true,
            ),
            (
                "a broker, slash form",
                "arn:aws:mq:us-east-1:123456789012:broker/b-2222",
                true,
            ),
            (
                "the broker resource form this service mints",
                "arn:aws:mq:us-east-1:123456789012:broker:primary:b-3333",
                true,
            ),
            (
                "another partition",
                "arn:aws-us-gov:mq:us-gov-west-1:123456789012:broker:b-4444",
                true,
            ),
            (
                "a kind this service holds no tag set for",
                "arn:aws:mq:us-east-1:123456789012:user:b-2222:admin",
                false,
            ),
            (
                "a resource field naming a kind with no id",
                "arn:aws:mq:us-east-1:123456789012:configuration",
                false,
            ),
            (
                "a resource field whose id is empty",
                "arn:aws:mq:us-east-1:123456789012:configuration:",
                false,
            ),
            (
                "another vendor's broker",
                "arn:aws:somethingelse:us-east-1:123456789012:broker:b-2222",
                false,
            ),
            ("a value that is no ARN", "c-1111", false),
            (
                "an ARN missing its resource field",
                "arn:aws:mq:us-east-1:123456789012",
                false,
            ),
        ];
        for (case, value, want) in rows {
            let got = addresses_taggable_resource(value);
            assert_eq!(
                got, *want,
                "case {case:?}: expected addresses_taggable_resource({value:?}) to be {want}, \
                 got {got}"
            );
        }
    }

    /// RULE: a `ResourceArn` that resolves to no resource is classified as a MISSING
    /// resource when it addresses a taggable resource of this service's namespace, and as
    /// a bad request only when it addresses no such resource at all.
    #[test]
    fn an_arn_addressing_a_taggable_record_is_unresolved_as_a_missing_resource() {
        // The same rows the addressing rule spans, read as the refusal class each takes:
        // both taggable kinds and both separator forms, another partition, another
        // Region-and-account spelling, a kind this service tags nothing of, an id-less
        // and an empty-id resource field, another vendor, and a value that is no ARN.
        let rows: &[(&str, &str, UnresolvedResourceArn)] = &[
            (
                "a configuration, colon form",
                "arn:aws:mq:eu-west-2:123456789012:configuration:c-1111",
                UnresolvedResourceArn::NotFound,
            ),
            (
                "a configuration, slash form",
                "arn:aws:mq:eu-west-2:123456789012:configuration/c-1111",
                UnresolvedResourceArn::NotFound,
            ),
            (
                "a broker, colon form",
                "arn:aws:mq:us-east-1:123456789012:broker:b-2222",
                UnresolvedResourceArn::NotFound,
            ),
            (
                "the broker resource form this service mints",
                "arn:aws:mq:us-east-1:000000000000:broker:primary:b-3333",
                UnresolvedResourceArn::NotFound,
            ),
            (
                "another partition",
                "arn:aws-us-gov:mq:us-gov-west-1:123456789012:broker:b-4444",
                UnresolvedResourceArn::NotFound,
            ),
            (
                "a kind this service holds no tag set for",
                "arn:aws:mq:us-east-1:123456789012:user:b-2222:admin",
                UnresolvedResourceArn::Malformed,
            ),
            (
                "a resource field naming a kind with no id",
                "arn:aws:mq:us-east-1:123456789012:configuration",
                UnresolvedResourceArn::Malformed,
            ),
            (
                "a resource field whose id is empty",
                "arn:aws:mq:us-east-1:123456789012:configuration:",
                UnresolvedResourceArn::Malformed,
            ),
            (
                "another vendor's broker",
                "arn:aws:somethingelse:us-east-1:123456789012:broker:b-2222",
                UnresolvedResourceArn::Malformed,
            ),
            ("a value that is no ARN", "c-1111", UnresolvedResourceArn::Malformed),
            ("an empty value", "", UnresolvedResourceArn::Malformed),
        ];
        for (case, value, want) in rows {
            let got = unresolved_resource_arn(value);
            assert_eq!(
                got, *want,
                "case {case:?}: expected unresolved_resource_arn({value:?}) to be {want:?}, \
                 got {got:?}"
            );
        }
    }

    /// RULE: the sentence a tag mutation is refused with carries the `ResourceArn` the
    /// request sent and nothing else from it, whatever form that value takes.
    #[test]
    fn the_refusal_sentence_names_the_requested_arn_verbatim() {
        // Rows span the forms a value that resolves to nothing takes: both taggable
        // kinds, another account, a kind this service tags nothing of, and a value that
        // is no ARN at all.
        for value in [
            "arn:aws:mq:eu-west-2:123456789012:configuration:c-1111",
            "arn:aws:mq:us-east-1:000000000000:broker:name:b-2222",
            "arn:aws:mq:us-east-1:123456789012:user:b-2222:admin",
            "c-1111",
            "",
        ] {
            let got = resource_arn_does_not_exist_message(value);
            assert_eq!(
                got,
                format!("The resource name (ARN) [{value}] does not exist"),
                "case {value:?}: the sentence must name the ARN the request sent, got {got:?}"
            );
        }
    }
}
