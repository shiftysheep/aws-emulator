// SPDX-License-Identifier: CC0-1.0

//! WHICH resource an entry of a `resourceArns` member names, so two spellings of one
//! resource are one resource everywhere this service compares them.
//!
//! An ARN's resource field writes the resource type and the resource id with either
//! separator AWS uses — `…:<type>/<id>` and `…:<type>:<id>` — and the workspace's one parse
//! reads the id out from under both ([`service_common::arn::resource_id_of_type`]). So the
//! two spellings carry the same six fields, the same resource type and the same id: they
//! name ONE resource. Everything in this crate that asks WHICH resource an entry names
//! already reads it that way — the syntax gate ([`super::resource_arn_syntax`]) and the
//! classification the eligibility gate places a resource by
//! ([`super::resource_eligibility`]) both go through that parse — so everything that asks
//! WHETHER two entries name the same resource has to agree, or the same value would be one
//! resource when the plan rules read it and two when a set rule compares it. A subscription
//! covering a resource under one spelling therefore covers it under the other: a second
//! subscription cannot be sold over it, a list naming it twice names it twice however each
//! entry is written, an association of a resource already covered is already covered, and a
//! disassociation naming it takes it off.
//!
//! [`identity`] is that one reading: the resource an entry names, written in a single
//! spelling, borrowed when the entry already is in it — so comparing two entries allocates
//! only for the spelling that has to be rewritten. A value that is no ARN at all names
//! whatever it says and is compared as the text it is; such an entry never reaches a stored
//! set anyway, since the syntax gate refuses it first.
//!
//! The reading is not only about the resources a plan covers: a caller that has to MEET a
//! spelling it already holds — the ARN this service mints its own subscriptions with, which
//! is the key its store is ordered by — asks for that spelling through [`respelt_with`], so
//! the question "which resource does this value name?" is still answered here and in one
//! place ([`super::subscription_key`]). A caller that asks what the resource FIELD of an
//! entry says — which type it names and what the segments under that type are, the question
//! the syntax gate and the kind classification ask — reads it through [`resource_field`],
//! the same reading narrowed to that field, so no gate of this crate reads the raw text of a
//! field whose separator this module folds.

use std::borrow::Cow;

/// The separator this reading writes between a resource type and a resource id: the one
/// the services whose resources a plan covers mint their ARNs with
/// (`arn:aws:cloudfront::<account>:distribution/<id>`, `arn:aws:route53:::hostedzone/<id>`,
/// `arn:aws:wafv2:<region>:<account>:<scope>/webacl/<name>/<id>`).
const CANONICAL_SEPARATOR: char = '/';

/// The resource the ARN `value` names, written in one spelling: `value` itself unless its
/// resource field separates the resource type from the id with a colon, in which case the
/// separator is written as [`CANONICAL_SEPARATOR`] instead.
pub fn identity(value: &str) -> Cow<'_, str> {
    respelt_with(value, CANONICAL_SEPARATOR)
}

/// The resource the ARN `value` names, written with `separator` between its resource type
/// and its resource id — [`identity`] for a caller that only has to compare two values, and
/// this for one that has to meet a spelling it already holds (the keys of a store whose
/// entries were minted with the other separator).
///
/// Only the first separator of the resource field is rewritten and the rest of the ARN is
/// kept exactly as the caller wrote it ([`respelt_resource`]).
pub fn respelt_with(value: &str, separator: char) -> Cow<'_, str> {
    let Some(arn) = ::service_common::arn::parse(value) else {
        return Cow::Borrowed(value);
    };
    match respelt_resource(arn.resource, separator) {
        // Nothing to rewrite: the value is already its own spelling.
        Cow::Borrowed(_) => Cow::Borrowed(value),
        Cow::Owned(resource) => Cow::Owned(format!(
            "arn:{}:{}:{}:{}:{resource}",
            arn.partition, arn.vendor, arn.region, arn.account
        )),
    }
}

/// The RESOURCE FIELD of the ARN `value`, read in the one spelling [`identity`] writes it
/// in, and `None` when `value` is no resource ARN at all.
///
/// The same reading as [`identity`], for a caller that asks what the field says rather than
/// which whole ARN it is: whether the type is one it knows, and what the segments under that
/// type are. Reading the field here is what keeps the classification a resource is PLACED by
/// — which kind of resource an entry names — on the reading the set rules compare entries
/// with, so one value can never be a resource of some kind to one half of this crate and of
/// none to the other.
pub fn resource_field(value: &str) -> Option<Cow<'_, str>> {
    ::service_common::arn::parse(value).map(|arn| respelt_resource(arn.resource, CANONICAL_SEPARATOR))
}

/// `resource`, an ARN's resource field, with the separator between its resource type and
/// its id written as `separator`.
///
/// Only the FIRST separator is rewritten, because only it stands between the type and the
/// id: everything after it belongs to the id and is left exactly as the caller wrote it (a
/// web ACL's `<scope>/webacl/<name>/<id>` keeps all three of its slashes, and an id that
/// carries a colon keeps it). A field with no separator at all names a resource whose id IS
/// the field, so there is nothing to rewrite, and one already written with `separator` is
/// borrowed rather than rebuilt.
fn respelt_resource(resource: &str, separator: char) -> Cow<'_, str> {
    // The first separator of EITHER form ends the resource type; everything past it is the
    // id, whatever it carries.
    let Some(boundary) = resource.find([':', CANONICAL_SEPARATOR]) else {
        return Cow::Borrowed(resource);
    };
    let (resource_type, rest) = resource.split_at(boundary);
    let mut id = rest.chars();
    if id.next() == Some(separator) {
        // Already written with this separator.
        return Cow::Borrowed(resource);
    }
    Cow::Owned(format!("{resource_type}{separator}{}", id.as_str()))
}

/// Whether `left` and `right` name the same resource.
///
/// The one comparison every set rule of this service makes: the duplicate gate on a
/// request's own list, the exclusivity scan across stored subscriptions, the resources an
/// association would add and the ones a disassociation takes off.
pub fn names_the_same_resource(left: &str, right: &str) -> bool {
    identity(left) == identity(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: two entries name the same resource exactly when they carry the same six ARN
    /// fields, the same resource type and the same id — whichever separator each writes
    /// between the type and the id.
    ///
    /// The rows differ along the vendor and resource type (a CloudFront distribution and
    /// KeyValueStore, a Route 53 hosted zone, a WAF web ACL, a service whose id form this
    /// crate fixes nothing about), the separator each side writes, the partition, the
    /// account, the id itself, and whether either side is an ARN at all.
    #[test]
    fn two_spellings_of_one_resource_name_the_same_resource() {
        // (case, the one entry, the other, whether they name the same resource)
        let rows: &[(&str, &str, &str, bool)] = &[
            (
                "the identical distribution ARN",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                true,
            ),
            (
                "a distribution written with either separator",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                true,
            ),
            (
                "a hosted zone written with either separator",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                true,
            ),
            (
                "a KeyValueStore written with either separator",
                "arn:aws:cloudfront::000000000000:key-value-store/kvs-1",
                "arn:aws:cloudfront::000000000000:key-value-store:kvs-1",
                true,
            ),
            (
                "a resource of a service whose id form this crate fixes nothing about",
                "arn:aws:s3:::example-bucket",
                "arn:aws:s3:::example-bucket",
                true,
            ),
            (
                "two hosted zones of one vendor",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone:Z2D633PJN98FT9",
                false,
            ),
            (
                "the same id under two resource types",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:key-value-store:E1EXAMPLE",
                false,
            ),
            (
                "the same resource in another partition",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
                "arn:aws-cn:route53:::hostedzone:Z1D633PJN98FT9",
                false,
            ),
            (
                "the same distribution id under another account",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::111111111111:distribution:E1EXAMPLE",
                false,
            ),
            (
                "a web ACL, whose segments are not the type separator",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                true,
            ),
            (
                "two web ACLs that differ in their id",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 66666666-7777-8888-9999-000000000000",
                false,
            ),
            (
                "two web ACLs of different namespaces",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                "arn:aws:wafv2:us-east-1:000000000000:regional/webacl/acl/\
                 11111111-2222-3333-4444-555555555555",
                false,
            ),
            (
                "the same text that is no ARN at all",
                "distribution/E1EXAMPLE",
                "distribution/E1EXAMPLE",
                true,
            ),
            (
                "two spellings of something that is no ARN at all",
                "distribution/E1EXAMPLE",
                "distribution:E1EXAMPLE",
                false,
            ),
            ("two empty entries", "", "", true),
        ];

        for (case, left, right, expected) in rows {
            let actual = names_the_same_resource(left, right);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the same resource == {expected}, got {actual} for \
                 {left:?} against {right:?}"
            );
            assert_eq!(
                names_the_same_resource(right, left),
                *expected,
                "case {case:?}: the comparison must not depend on the order of its sides, \
                 got {:?} against {:?}",
                identity(right),
                identity(left)
            );
        }
    }

    /// RULE: the id the workspace parse reads out of an entry is the id its identity
    /// carries, and an entry already written with the one separator is borrowed rather than
    /// rewritten.
    #[test]
    fn an_identity_keeps_the_id_the_workspace_parse_reads() {
        // (case, the entry, its resource type, the id under it, whether it is rewritten)
        let rows: &[(&str, &str, &str, &str, bool)] = &[
            (
                "a distribution in the minted spelling",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "distribution",
                "E1EXAMPLE",
                false,
            ),
            (
                "a distribution in the colon spelling",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                "distribution",
                "E1EXAMPLE",
                true,
            ),
            (
                "a hosted zone in the colon spelling",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                "hostedzone",
                "Z1D633PJN98FT9",
                true,
            ),
            (
                "an id that itself carries a colon",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9:extra",
                "hostedzone",
                "Z1D633PJN98FT9:extra",
                true,
            ),
        ];

        for (case, entry, resource_type, id, rewritten) in rows {
            let actual = identity(entry);
            assert_eq!(
                matches!(actual, Cow::Owned(_)),
                *rewritten,
                "case {case:?}: expected rewritten == {rewritten}, got {actual:?}"
            );
            let read = ::service_common::arn::resource_id_of_type(&actual, resource_type);
            assert_eq!(
                read,
                Some(*id),
                "case {case:?}: expected the id {id:?} under {resource_type:?}, got {read:?} \
                 from {actual:?}"
            );
            assert_eq!(
                identity(&actual),
                actual,
                "case {case:?}: an identity is its own identity, got {:?}",
                identity(&actual)
            );
        }
    }

    /// RULE: the resource FIELD an entry is read with is the field its identity carries —
    /// the separator between the resource type and the id folded — so every gate that places
    /// an entry by what its field says places it the same way under either spelling, and a
    /// value that is no ARN carries no field at all.
    ///
    /// The rows differ along the vendor and resource type, the separator the entry is
    /// written with, how many segments the id carries, whether the field carries a separator
    /// at all, and whether the entry is an ARN.
    #[test]
    fn a_resource_field_is_read_in_the_identity_spelling() {
        // (case, the entry, the resource field it is read with)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a distribution in the minted spelling",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                Some("distribution/E1EXAMPLE"),
            ),
            (
                "a distribution in the colon spelling",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                Some("distribution/E1EXAMPLE"),
            ),
            (
                "a web ACL in the minted spelling",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/1111",
                Some("global/webacl/acl/1111"),
            ),
            (
                "a web ACL in the colon spelling",
                "arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/1111",
                Some("global/webacl/acl/1111"),
            ),
            (
                "a hosted zone in the colon spelling",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                Some("hostedzone/Z1D633PJN98FT9"),
            ),
            (
                "an id that itself carries a colon",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9:extra",
                Some("hostedzone/Z1D633PJN98FT9:extra"),
            ),
            (
                "a resource field carrying no separator at all",
                "arn:aws:s3:::example-bucket",
                Some("example-bucket"),
            ),
            (
                "a value that is no ARN at all",
                "global:webacl/acl/1111",
                None,
            ),
        ];

        for (case, entry, expected) in rows {
            let actual = resource_field(entry);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected the field {expected:?}, got {actual:?}"
            );
            let of_identity = resource_field(&identity(entry)).map(Cow::into_owned);
            assert_eq!(
                of_identity.as_deref(),
                *expected,
                "case {case:?}: the field of an entry is the field of its identity, got \
                 {of_identity:?}"
            );
        }
    }

    /// RULE: an ARN respelt with a separator carries the same six fields, the same resource
    /// type and the same id — so respelling it either way reads as one resource, and a value
    /// already written with the asked-for separator is borrowed rather than rebuilt.
    ///
    /// The rows differ along the resource type and the separator the value is written with,
    /// the vendor (this service's own subscription among them), whether the region and
    /// account fields are populated, whether the id carries a separator of its own, and
    /// whether the value is an ARN at all.
    #[test]
    fn respelling_an_arn_keeps_the_resource_it_names() {
        // (case, the value, its spelling with the colon, its spelling with the slash)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a subscription of this service, as it is minted",
                "arn:aws:pricingplanmanager::000000000000:subscription:sub_abc123",
                "arn:aws:pricingplanmanager::000000000000:subscription:sub_abc123",
                "arn:aws:pricingplanmanager::000000000000:subscription/sub_abc123",
            ),
            (
                "a subscription written with the other separator",
                "arn:aws:pricingplanmanager::000000000000:subscription/sub_abc123",
                "arn:aws:pricingplanmanager::000000000000:subscription:sub_abc123",
                "arn:aws:pricingplanmanager::000000000000:subscription/sub_abc123",
            ),
            (
                "a distribution, account populated and region not",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution:E1EXAMPLE",
                "arn:aws:cloudfront::000000000000:distribution/E1EXAMPLE",
            ),
            (
                "a hosted zone, neither field populated",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9",
            ),
            (
                "a web ACL, whose id carries the separator itself",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/1111",
                "arn:aws:wafv2:us-east-1:000000000000:global:webacl/acl/1111",
                "arn:aws:wafv2:us-east-1:000000000000:global/webacl/acl/1111",
            ),
            (
                "an id that itself carries a colon",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9:extra",
                "arn:aws:route53:::hostedzone:Z1D633PJN98FT9:extra",
                "arn:aws:route53:::hostedzone/Z1D633PJN98FT9:extra",
            ),
            (
                "a resource field carrying no separator at all",
                "arn:aws:s3:::example-bucket",
                "arn:aws:s3:::example-bucket",
                "arn:aws:s3:::example-bucket",
            ),
            (
                "a value that is no ARN at all",
                "subscription:sub_abc123",
                "subscription:sub_abc123",
                "subscription:sub_abc123",
            ),
        ];

        for (case, value, colon, slash) in rows {
            for (separator, expected) in [(':', *colon), (CANONICAL_SEPARATOR, *slash)] {
                let actual = respelt_with(value, separator);
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?} under {separator:?}, got {actual:?}"
                );
                assert_eq!(
                    matches!(actual, Cow::Borrowed(_)),
                    actual == *value,
                    "case {case:?}: only a value that has to be rewritten is rebuilt, got \
                     {actual:?} under {separator:?}"
                );
                assert_eq!(
                    respelt_with(&actual, separator),
                    actual,
                    "case {case:?}: a respelling is its own respelling under {separator:?}, \
                     got {:?}",
                    respelt_with(&actual, separator)
                );
            }
            assert!(
                names_the_same_resource(colon, slash),
                "case {case:?}: both spellings must name one resource, got {:?} against {:?}",
                identity(colon),
                identity(slash)
            );
        }
    }
}
