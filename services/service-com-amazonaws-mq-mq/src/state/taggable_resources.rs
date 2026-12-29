// SPDX-License-Identifier: CC0-1.0

//! Which ARNs address a record this service holds a tag set for.
//!
//! `ListTags`, `CreateTags` and `DeleteTags` resolve their `ResourceArn` against the
//! records this service holds ([`super::ComAmazonawsMqMqState::tags_of`]), which answers
//! "is this resource here" — an ARN naming something of a kind this service tags nothing
//! of, an ARN naming a resource of a taggable kind that was never held, and the ARN of a
//! resource this service itself deleted all fail that lookup. The three are told apart by
//! [`ComAmazonawsMqMqState::unresolved_resource_arn`], which is what every tag operation
//! classifies a failed lookup with.
//!
//! RULE: a tag operation's `ResourceArn` that names a taggable resource this service
//! MINTED and has since deleted is answered on the ARN itself — the two mutations refuse
//! it as the bad ARN it now is ([`resource_arn_does_not_exist_message`], HTTP 400) and the
//! read reports the empty tag set the deletion left — while an ARN addressing a taggable
//! resource of this service's namespace the service never held is refused as a MISSING
//! RESOURCE (`NotFoundException`, HTTP 404, [`RESOURCE_NOT_FOUND_MESSAGE`]) on every tag
//! operation, read and write alike, and a value that addresses no taggable resource of
//! this service at all is the request's own fault and stays a BAD REQUEST naming that
//! value at HTTP 400.
//!
//! The ARN itself is read by the one shared parse (`service_common::arn`), held to this
//! service's own namespace, so both resource forms AWS writes (`<type>:<id>` and
//! `<type>/<id>`) read alike here and nothing re-splits an ARN by hand.

use std::collections::BTreeMap;

use super::ARN_RESOURCE_TYPE_BROKER;
use super::ARN_VENDOR;
use super::ComAmazonawsMqMqState;

/// The resource type a configuration's ARN names, as this service mints one
/// (`configuration:<id>`) — the companion of [`ARN_RESOURCE_TYPE_BROKER`].
pub const ARN_RESOURCE_TYPE_CONFIGURATION: &str = "configuration";

/// The resource types this service holds a tag set for: a broker and a configuration, the
/// two records [`super::ComAmazonawsMqMqState::tags_of`] resolves a `ResourceArn` to.
pub const TAGGABLE_RESOURCE_TYPES: &[&str] =
    &[ARN_RESOURCE_TYPE_BROKER, ARN_RESOURCE_TYPE_CONFIGURATION];

/// The sentence Amazon MQ refuses a tag MUTATION whose `ResourceArn` does not name a
/// resource it holds with, when the value is the ARN's own fault: it addresses no taggable
/// resource of this service at all ([`UnresolvedResourceArn::Malformed`]), or it is an ARN
/// this service minted for a resource it has since deleted
/// ([`UnresolvedResourceArn::Deleted`]). A bad request naming the value it could not
/// resolve — the one the request sent, verbatim. An ARN that addresses such a resource
/// this service NEVER held is the missing resource it is, and reads as
/// [`RESOURCE_NOT_FOUND_MESSAGE`] instead.
#[must_use]
pub fn resource_arn_does_not_exist_message(resource_arn: &str) -> String {
    format!("The resource name (ARN) [{resource_arn}] does not exist")
}

/// How Amazon MQ states that the resource a tag operation's `ResourceArn` addresses was
/// never there ([`UnresolvedResourceArn::NotFound`]).
///
/// The sentence is ENTIRELY fixed: it interpolates nothing from the request — no ARN, no
/// id, no account — so every tag operation of this service answers this one text for a
/// resource it does not hold.
pub const RESOURCE_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// Why a tag operation's `ResourceArn` resolved to no resource of this service — the
/// classification every tag operation refuses (or, for the read, answers) such an ARN by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnresolvedResourceArn {
    /// The ARN is one this service MINTED for a resource it has since deleted
    /// ([`ComAmazonawsMqMqState::is_resource_arn_retired`]): the tagging surface still
    /// knows the value, so it answers ON THE ARN — a mutation is the bad ARN refusal
    /// ([`resource_arn_does_not_exist_message`]) and a read is the empty tag set the
    /// deletion left behind.
    Deleted,
    /// The ARN addresses a taggable resource of this service's own namespace
    /// ([`addresses_taggable_resource`]) that the service never held: the resource the
    /// request names is MISSING, which is the not-found class.
    NotFound,
    /// The value addresses no taggable resource of this service at all — it is no ARN, no
    /// ARN of this namespace, or it names a kind this service holds no tag set for: the
    /// request itself is at fault, which is the bad-request class.
    Malformed,
}

/// How many deleted resource ARNs one store remembers for its tagging surface.
///
/// A remembered ARN costs only the string, but one is added per delete, so the emulator
/// applies a RESOURCE bound of its own — not an AWS one — and keeps the most recently
/// deleted ARNs, dropping the oldest once the bound is reached. It is deliberately far
/// above the number of taggable resources an account may hold at once, so a workflow that
/// recycles its brokers and configurations still finds every ARN it deleted remembered.
pub const MAX_RETIRED_RESOURCE_ARNS: usize = 1_000;

impl ComAmazonawsMqMqState {
    /// Remember `resource_arn` as one this service minted for a resource it has deleted.
    ///
    /// Called by every path that removes a taggable resource, so the tagging surface can
    /// tell an ARN whose resource is GONE from one that never named a resource at all.
    /// The record is the ARN itself — nothing of the deleted resource is kept — and the
    /// oldest is dropped once [`MAX_RETIRED_RESOURCE_ARNS`] are remembered.
    pub fn retire_resource_arn(&mut self, resource_arn: &str) {
        if self.is_resource_arn_retired(resource_arn) {
            return;
        }
        self.retired_resource_arns.push_back(resource_arn.to_string());
        while self.retired_resource_arns.len() > MAX_RETIRED_RESOURCE_ARNS {
            self.retired_resource_arns.pop_front();
        }
    }

    /// Whether `resource_arn` is one this service minted for a resource it has since
    /// deleted.
    #[must_use]
    pub fn is_resource_arn_retired(&self, resource_arn: &str) -> bool {
        self.retired_resource_arns
            .iter()
            .any(|retired| retired == resource_arn)
    }

    /// Which class a `ResourceArn` that [`Self::tags_of`] resolved to nothing falls into.
    /// Shared by every tag operation, so the read and the two mutations classify one ARN
    /// identically.
    #[must_use]
    pub fn unresolved_resource_arn(&self, resource_arn: &str) -> UnresolvedResourceArn {
        if self.is_resource_arn_retired(resource_arn) {
            UnresolvedResourceArn::Deleted
        } else if addresses_taggable_resource(resource_arn) {
            UnresolvedResourceArn::NotFound
        } else {
            UnresolvedResourceArn::Malformed
        }
    }

    /// The tag set a tag READ reports for `resource_arn`, or why that ARN resolves to no
    /// resource of this service — the one lookup-and-classification `ListTags` goes
    /// through.
    pub fn tags_for_read(
        &self,
        resource_arn: &str,
    ) -> Result<&BTreeMap<String, String>, UnresolvedResourceArn> {
        self.tags_of(resource_arn)
            .ok_or_else(|| self.unresolved_resource_arn(resource_arn))
    }

    /// The tag set a tag MUTATION changes for `resource_arn`, or why that ARN resolves to
    /// no resource of this service — the one lookup-and-classification `CreateTags` and
    /// `DeleteTags` go through, taken BEFORE either writes anything.
    pub fn tags_for_mutation(
        &mut self,
        resource_arn: &str,
    ) -> Result<&mut BTreeMap<String, String>, UnresolvedResourceArn> {
        let unresolved = self.unresolved_resource_arn(resource_arn);
        self.tags_of_mut(resource_arn).ok_or(unresolved)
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

    /// RULE: a `ResourceArn` that resolves to no resource is classified by WHAT the value
    /// is — an ARN this service minted for a resource it has since deleted is answered on
    /// the ARN, an ARN addressing a taggable resource of this service's namespace it never
    /// held is a MISSING resource, and a value addressing no such resource at all is a bad
    /// request.
    #[test]
    fn an_unresolved_arn_is_classified_by_whether_this_service_ever_held_it() {
        // Two ARNs of the forms this service mints, deleted here the way every delete
        // path retires one — one per taggable kind.
        let deleted_configuration = "arn:aws:mq:eu-west-2:123456789012:configuration:c-9999";
        let deleted_broker = "arn:aws:mq:us-east-1:123456789012:broker:gone:b-9999";
        let mut store = ComAmazonawsMqMqState::default();
        store.retire_resource_arn(deleted_configuration);
        store.retire_resource_arn(deleted_broker);
        // Retiring an ARN twice remembers it once: a store that deletes the same resource
        // id again holds no second record of it.
        store.retire_resource_arn(deleted_configuration);
        assert_eq!(
            store.retired_resource_arns.len(),
            2,
            "case \"a repeated retirement\": expected the two deleted ARNs to be remembered \
             once each, got {:?}",
            store.retired_resource_arns
        );

        // The rows the addressing rule spans, read as the class each takes: the ARNs of
        // both taggable kinds this service deleted, the same kinds in both separator forms
        // it never held, another partition, another Region-and-account spelling, a kind it
        // tags nothing of, an id-less and an empty-id resource field, another vendor, and
        // a value that is no ARN. Every row but the first two names a resource no delete
        // of this store ever retired.
        let rows: &[(&str, &str, UnresolvedResourceArn)] = &[
            (
                "a configuration this service deleted",
                deleted_configuration,
                UnresolvedResourceArn::Deleted,
            ),
            (
                "a broker this service deleted",
                deleted_broker,
                UnresolvedResourceArn::Deleted,
            ),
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
            let got = store.unresolved_resource_arn(value);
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
