// SPDX-License-Identifier: CC0-1.0

//! WHICH id a call that REMOVES a bucket configuration addresses it by, and the refusal a value
//! that is no id at all earns.
//!
//! A bucket's analytics, metrics, S3 Inventory and S3 Intelligent-Tiering configurations are
//! each addressed by an id the caller states on the `id` query parameter, and what may be an id
//! is one rule for all four ([`crate::state::configuration_id_fault`]): non-empty, spelled in
//! the published character class and inside the published length bound. What every family makes
//! of a stated value is one reading, so no family words the refusal differently from the family
//! beside it:
//!
//! * a call that states NO id addresses no configuration at all, and one whose id is longer
//!   than the published bound states a value no id may be
//!   ([`crate::state::MAX_CONFIGURATION_ID_CHARS`] is the bound AWS publishes on the id members
//!   themselves): each is refused against the ID ITSELF,
//!   [`crate::state::INVALID_CONFIGURATION_ID_CODE`] at HTTP 400, ahead of the lookup — a
//!   permanent fault of the request, not a resource a caller could create its way out of;
//! * an id spelled OUTSIDE the published character class
//!   ([`crate::state::CONFIGURATION_ID_PATTERN`]) is still a value the request named, which a
//!   delete LOOKS UP like any other and answers as the configuration that is not there — the
//!   answer a read of the same id gives (recorded behaviour of every one of the four).
//!
//! What a family makes of a request that states that parameter MORE THAN ONCE is that family's
//! own ([`RepeatedId`]), which is recorded behaviour: the S3 Inventory and S3
//! Intelligent-Tiering deletes take such a request to name no one configuration and refuse it
//! against the id, while the analytics and metrics deletes resolve it to the one value a query
//! reader takes — the FIRST, the reading this service gives every other parameter a request
//! states — and answer for that configuration.
//!
//! Which refusal a PUT of such a configuration answers is that family's own as well
//! ([`crate::state::ConfigurationIdFault::code`]): a put states the id a configuration would be
//! RECORDED under, and S3 reports it against the rule that id broke.

/// What a family's DELETE makes of a request that states the `id` parameter more than once — the
/// one half of the id's resolution the four families do not share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatedId {
    /// The request names no ONE configuration, so it is refused against the ID ITSELF, as every
    /// other value that is no id is: the S3 Inventory and S3 Intelligent-Tiering deletes, each
    /// recorded refusing a doubly stated id `InvalidConfigurationId`.
    NamesNoConfiguration,
    /// The call is served for the one value a query reader takes, the FIRST the request states:
    /// the analytics and metrics deletes, each recorded answering such a request for that
    /// configuration — `NoSuchConfiguration` where the bucket carries none under it.
    Resolved,
}

/// The id a delete addresses the configuration by, or the refusal its request earns instead of
/// one.
///
/// One reading for the four deletes, so neither the value a call resolves to nor the status, the
/// code and the sentence a caller branches on can differ by which configuration family the
/// request was about — except where the families themselves differ, which is `repeated`.
///
/// `deserialized` is the value the request walk filled the `Id` member with, which answers for a
/// request whose query states the parameter nowhere this reading can see it.
pub fn addressed_id<E>(
    query: &str,
    deserialized: &str,
    repeated: RepeatedId,
) -> Result<String, crate::scaffolded::Scaffolded<E>> {
    let mut stated = stated_ids(query);
    let first = stated.next();
    if stated.next().is_some() && repeated == RepeatedId::NamesNoConfiguration {
        // The parameter states one value: a request that spells it again names a second, and
        // which of them the configuration is addressed by is not something the request says.
        return Err(refused_against_the_id());
    }
    let id = first.unwrap_or_else(|| deserialized.to_string());
    match crate::state::configuration_id_fault(&id) {
        // A spelling the character class does not admit is still ONE value the request named,
        // so the delete looks it up and answers the configuration it does not find.
        None | Some(crate::state::ConfigurationIdFault::OutsidePattern) => Ok(id),
        Some(
            crate::state::ConfigurationIdFault::Unstated
            | crate::state::ConfigurationIdFault::TooLong,
        ) => Err(refused_against_the_id()),
    }
}

/// The one refusal every value this module reads against the id answers with.
fn refused_against_the_id<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        crate::state::INVALID_CONFIGURATION_ID_CODE,
        crate::state::INVALID_CONFIGURATION_ID_STATUS,
        crate::state::INVALID_CONFIGURATION_ID_MESSAGE,
    )
}

/// Every value `query` states the configuration id parameter with, in the order the request
/// spelled them, decoded as the request carried them ([`super::sigv4::percent_decoded`]) — a
/// parameter spelled as a bare flag (`?id`) states the empty value, which is what it names.
fn stated_ids(query: &str) -> impl Iterator<Item = String> + '_ {
    query.split('&').filter_map(|parameter| {
        let (name, value) = match parameter.split_once('=') {
            Some((name, value)) => (name, value),
            None => (parameter, ""),
        };
        (super::sigv4::percent_decoded(name) == super::CONFIGURATION_ID_PARAMETER)
            .then(|| super::sigv4::percent_decoded(value))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a request resolves to: the id it addresses, or the code and the status of the
    /// refusal it earns instead.
    fn resolved(
        query: &str,
        deserialized: &str,
        repeated: RepeatedId,
    ) -> Result<String, (&'static str, u16)> {
        addressed_id::<crate::ops::delete_bucket_inventory_configuration::DeleteBucketInventoryConfigurationErrorModeled>(
            query, deserialized, repeated,
        )
        .map_err(|refusal| match refusal {
            crate::scaffolded::Scaffolded::Unmodeled(unmodeled) => {
                (unmodeled.code, unmodeled.status)
            }
            other => panic!("expected a refusal naming the id, got {other:?}"),
        })
    }

    /// The id a call addresses is the one value its query states for the parameter, whatever the
    /// deserialized member holds — and a value that is no id at all is refused against the id.
    #[test]
    fn the_addressed_id_is_the_value_the_query_states() {
        // (the case, the query string, the member the walk filled, the id the call addresses)
        let rows = [
            ("no id parameter at all", "inventory", "daily", "daily"),
            ("one id", "inventory&id=daily", "daily", "daily"),
            (
                "an id the request percent-encoded",
                "inventory&id=daily%2Ereport",
                "daily.report",
                "daily.report",
            ),
            (
                "an id spelled outside the published character class",
                "inventory&id=daily%20report",
                "daily report",
                "daily report",
            ),
            (
                "a parameter whose name merely starts with the id's",
                "inventory&identifier=7&id=daily",
                "daily",
                "daily",
            ),
        ];
        for (case, query, deserialized, addressed) in rows {
            for repeated in [RepeatedId::NamesNoConfiguration, RepeatedId::Resolved] {
                assert_eq!(
                    resolved(query, deserialized, repeated),
                    Ok(addressed.to_string()),
                    "case {case:?} ({repeated:?}): expected the call to address \
                     {addressed:?}, got {:?}",
                    resolved(query, deserialized, repeated)
                );
            }
        }
    }

    /// A value that is no id at all is refused against the id, whichever family asks.
    #[test]
    fn a_value_that_is_no_id_is_refused_against_the_id() {
        let too_long = "i".repeat(crate::state::MAX_CONFIGURATION_ID_CHARS + 1);
        let at_the_bound = "i".repeat(crate::state::MAX_CONFIGURATION_ID_CHARS);
        for (case, query, refused) in [
            ("an id stated empty", "inventory&id=".to_string(), true),
            ("an id stated as a bare flag", "inventory&id".to_string(), true),
            (
                "an id past the published bound",
                format!("inventory&id={too_long}"),
                true,
            ),
            (
                "an id at the published bound",
                format!("inventory&id={at_the_bound}"),
                false,
            ),
        ] {
            for repeated in [RepeatedId::NamesNoConfiguration, RepeatedId::Resolved] {
                let answer = resolved(&query, "", repeated);
                assert_eq!(
                    answer.is_err(),
                    refused,
                    "case {case:?} ({repeated:?}): expected refused={refused}, got {answer:?}"
                );
                if refused {
                    assert_eq!(
                        answer,
                        Err((
                            crate::state::INVALID_CONFIGURATION_ID_CODE,
                            crate::state::INVALID_CONFIGURATION_ID_STATUS
                        )),
                        "case {case:?} ({repeated:?}): expected the refusal naming the id"
                    );
                }
            }
        }
    }

    /// A request that states the id MORE THAN ONCE names no one configuration where the family
    /// reads it that way, and resolves to the first value stated where it does not.
    #[test]
    fn a_repeated_id_is_read_the_way_the_family_reads_it() {
        // (the case, the query string, the id a resolving family addresses)
        let rows = [
            (
                "two ids that differ",
                "inventory&id=daily&id=weekly",
                "daily",
            ),
            ("the same id twice", "inventory&id=daily&id=daily", "daily"),
            ("an id and an empty one", "inventory&id=daily&id=", "daily"),
            ("three ids", "inventory&id=daily&id=weekly&id=daily", "daily"),
        ];
        for (case, query, addressed) in rows {
            assert_eq!(
                resolved(query, addressed, RepeatedId::NamesNoConfiguration),
                Err((
                    crate::state::INVALID_CONFIGURATION_ID_CODE,
                    crate::state::INVALID_CONFIGURATION_ID_STATUS
                )),
                "case {case:?}: a family that takes a repeated id to name no configuration must \
                 refuse it against the id, got {:?}",
                resolved(query, addressed, RepeatedId::NamesNoConfiguration)
            );
            assert_eq!(
                resolved(query, addressed, RepeatedId::Resolved),
                Ok(addressed.to_string()),
                "case {case:?}: a family that resolves a repeated id must address {addressed:?}, \
                 got {:?}",
                resolved(query, addressed, RepeatedId::Resolved)
            );
        }
    }
}
