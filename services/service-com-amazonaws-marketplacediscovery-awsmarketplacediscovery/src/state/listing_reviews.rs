// SPDX-License-Identifier: CC0-1.0

//! What the catalog's review sources hold for a listing: which sources report about it, the
//! rating each of them reports over the reviews IT holds, and how many it holds.
//!
//! `ReviewSummary$reviewSourceSummaries` is "Review summaries from different sources, such as
//! AWS Marketplace, G2, and PeerSpot", `@required` and `@length(max 10)`, and
//! `ReviewSourceSummary` carries `sourceId`, `sourceName`, `averageRating` and `totalReviews`
//! as required members beside the OPTIONAL `sourceUrl`
//! (`smithy_query(query="shape",shape="ReviewSummary,ReviewSourceSummary")`). So a listing's
//! summary holds one entry per source that reports about it ([`REVIEW_SOURCES`]), each stating
//! its own rating and count.
//!
//! `sourceUrl` is "The URL where you can read the reviews at their source" — the page the
//! SOURCE ITSELF keeps for that listing, on the site that holds the reviews (`sourceId` names
//! which site that is). It is optional because a summary states it only where such a page
//! exists to be read, and this catalog holds no page of a listing's reviews at any of those
//! sites: the records here are this emulator's own, no review source publishes a reviews page
//! for one of them, and this process is not the site any of those sources answers on. An
//! address composed here would therefore name no reviews page at all — a client that rendered
//! it as the "read the reviews" link beside the rating would dereference it to nothing, and a
//! client that persisted it would hold an address it can relate to no page of reviews. The
//! optional member is absent on every entry instead, which is what tells such a client to
//! render no link, while what the catalog DOES hold about the reviews — each source's
//! `averageRating` and `totalReviews`, and the listing-level rating the
//! `AVERAGE_CUSTOMER_RATING` sort and the `MIN`/`MAX_AVERAGE_CUSTOMER_RATING` filters read off
//! them ([`super::average_customer_rating`]) — is reported as the record states it.

/// The review source that stands for the marketplace itself, as `(sourceId, sourceName)`.
///
/// `sourceName` is "The name of the review source", one of `AWS Marketplace`, `G2` and
/// `PeerSpot` (`smithy_query(query="shape",shape="ReviewSourceSummary")`).
pub const REVIEW_SOURCE: (&str, &str) = ("AWS_MARKETPLACE", "AWS Marketplace");

/// Every review source `ReviewSourceId` declares, as `(sourceId, sourceName)`: the marketplace
/// itself ([`REVIEW_SOURCE`]) first, then the third-party sources that also report about a
/// listing.
///
/// Both halves are the model's own — `sourceId` is "The machine-readable identifier of the
/// review source", one of `AWS_MARKETPLACE`, `G2` and `PEERSPOT`, and `sourceName` "The name
/// of the review source", one of `AWS Marketplace`, `G2` and `PeerSpot`
/// (`smithy_query(query="shape",shape="ReviewSourceSummary")`) — so a summary that names a
/// source names it by both and the two cannot disagree.
pub const REVIEW_SOURCES: [(&str, &str); 3] =
    [REVIEW_SOURCE, ("G2", "G2"), ("PEERSPOT", "PeerSpot")];

/// The name `sourceName` states for the source `source_id`, and `None` for an identifier
/// `ReviewSourceId` does not declare ([`REVIEW_SOURCES`]).
#[must_use]
pub fn review_source_name(source_id: &str) -> Option<&'static str> {
    REVIEW_SOURCES
        .iter()
        .find(|(id, _name)| *id == source_id)
        .map(|(_id, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{average_customer_rating, ReviewSourceSummary, ReviewSummary};

    /// Every source `ReviewSourceId` declares
    /// (`smithy_query(query="shape",shape="ReviewSourceId")`), with the name the model states
    /// for it (`smithy_query(query="shape",shape="ReviewSourceSummary")`).
    const SOURCES: &[(&str, &str)] = &[
        ("AWS_MARKETPLACE", "AWS Marketplace"),
        ("G2", "G2"),
        ("PEERSPOT", "PeerSpot"),
    ];

    /// RULE: a source is named by both halves the model declares for it, and an identifier the
    /// model does not declare names no source at all.
    #[test]
    fn every_declared_source_states_the_name_the_model_gives_it() {
        for (source_id, source_name) in SOURCES {
            let got = review_source_name(source_id);
            assert_eq!(
                got,
                Some(*source_name),
                "case {source_id:?}: expected the modelled source name {source_name:?}, got \
                 {got:?}"
            );
        }
        for undeclared in ["", "aws_marketplace", "G-2", "TRUSTRADIUS"] {
            let got = review_source_name(undeclared);
            assert_eq!(
                got, None,
                "case {undeclared:?}: an identifier ReviewSourceId does not declare names no \
                 source, got {got:?}"
            );
        }
    }

    /// One source mix the listing-level rating is read off, as
    /// `(sourceId, averageRating, totalReviews)` entries with the rating the rule says the
    /// listing carries.
    struct Mix {
        case: &'static str,
        sources: &'static [(&'static str, &'static str, i64)],
        rating: f64,
    }

    /// The source mixes a catalog holds, each with the rating a search ranks, filters and
    /// buckets the listing by: the highest rating any of its sources states.
    ///
    /// The rows differ along what the rule generalises over — how many sources report about
    /// one listing, whether an outside source rates it above, below or level with the
    /// marketplace's own source, how many reviews each of those sources holds (including the
    /// shape where the HIGHEST-rating source holds the FEWEST reviews, which an aggregate over
    /// the counts would rank below a lower-rated record), and both published bounds of the
    /// 0.0-5.0 rating range `SearchFilter$filterValues` documents.
    const MIXES: &[Mix] = &[
        Mix {
            case: "one source only",
            sources: &[("AWS_MARKETPLACE", "4.5", 164)],
            rating: 4.5,
        },
        Mix {
            case: "an outside source rating it below the marketplace's own",
            sources: &[("AWS_MARKETPLACE", "4.8", 310), ("G2", "4.6", 118)],
            rating: 4.8,
        },
        Mix {
            case: "an outside source rating it above on far fewer reviews",
            sources: &[("AWS_MARKETPLACE", "4.1", 88), ("PEERSPOT", "4.7", 3)],
            rating: 4.7,
        },
        Mix {
            case: "one source above and one below",
            sources: &[
                ("AWS_MARKETPLACE", "3.7", 42),
                ("G2", "4.2", 17),
                ("PEERSPOT", "3.1", 9),
            ],
            rating: 4.2,
        },
        Mix {
            case: "two sources agreeing",
            sources: &[("AWS_MARKETPLACE", "4.9", 7), ("PEERSPOT", "4.9", 3)],
            rating: 4.9,
        },
        Mix {
            case: "a source holding none of its reviews",
            sources: &[("AWS_MARKETPLACE", "3.2", 19), ("G2", "0.0", 0)],
            rating: 3.2,
        },
        Mix {
            case: "nobody has reviewed it",
            sources: &[("AWS_MARKETPLACE", "0.0", 0)],
            rating: 0.0,
        },
        Mix {
            case: "the top of the documented rating range",
            sources: &[("AWS_MARKETPLACE", "4.4", 51), ("G2", "5.0", 2)],
            rating: 5.0,
        },
        Mix {
            case: "the bottom of the documented rating range",
            sources: &[("AWS_MARKETPLACE", "0.0", 4), ("G2", "0.0", 1)],
            rating: 0.0,
        },
    ];

    fn summary(sources: &[(&str, &str, i64)]) -> ReviewSummary {
        ReviewSummary {
            review_source_summaries: sources
                .iter()
                .map(|(source_id, average_rating, total_reviews)| ReviewSourceSummary {
                    source_name: review_source_name(source_id).unwrap_or(source_id).to_string(),
                    source_id: (*source_id).to_string(),
                    source_url: None,
                    average_rating: (*average_rating).to_string(),
                    total_reviews: *total_reviews,
                })
                .collect(),
        }
    }

    /// RULE: the listing-level rating a search ranks, filters and buckets by is one of the
    /// ratings the response publishes for that listing — the highest its sources state — so it
    /// never falls below a rating the same body carries.
    #[test]
    fn the_listing_rating_is_the_highest_its_sources_state() {
        for mix in MIXES {
            let summary = summary(mix.sources);
            let got = average_customer_rating(Some(&summary));
            assert!(
                (got - mix.rating).abs() < 1e-9,
                "case {}: expected the highest rating its sources state, {}, got {got}",
                mix.case,
                mix.rating
            );
            let highest_published = mix
                .sources
                .iter()
                .filter_map(|(_, rating, _)| rating.parse::<f64>().ok())
                .fold(0.0_f64, f64::max);
            assert!(
                got + 1e-9 >= highest_published,
                "case {}: the rating a page is ordered by cannot fall below a rating the same \
                 page publishes, {highest_published}, got {got}",
                mix.case
            );
        }
    }

    /// RULE: a listing no source reports about at all carries no rating to publish, and rates
    /// 0 — the value a listing nobody has reviewed carries.
    #[test]
    fn a_listing_no_source_reports_about_rates_zero() {
        let got = average_customer_rating(None);
        assert!(
            got.abs() < 1e-9,
            "case no review summary: expected 0, got {got}"
        );
        let empty = ReviewSummary {
            review_source_summaries: Vec::new(),
        };
        let got = average_customer_rating(Some(&empty));
        assert!(
            got.abs() < 1e-9,
            "case no review source entries: expected 0, got {got}"
        );
    }
}
