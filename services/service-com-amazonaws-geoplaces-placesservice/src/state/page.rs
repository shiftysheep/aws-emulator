// SPDX-License-Identifier: CC0-1.0

//! The copy a response is composed from, and the rule that makes it one.
//!
//! Every search operation of this service reads the shared catalog under one
//! guard and then composes a response out of what it read. The part of that work
//! whose cost is driven by the LENGTH of the caller's query — marking the
//! sections each result's own text spells, scoring a catalog term against the
//! words the caller typed, completing a partially typed word — must NOT run under
//! the guard, or one caller's query holds the catalog against every other request
//! while its own response is assembled.
//!
//! So a handler copies out of the catalog everything its response is composed
//! FROM, releases the guard ([`copied_out`]), and only then composes:
//!
//! * the records the page reports, cloned beside the scores that selected them
//!   ([`page_records`]) — bounded by the page, which the operation's own
//!   `MaxResults` ceiling bounds;
//! * the catalog vocabulary the candidates carry ([`QueryVocabulary`]) — bounded
//!   by the catalog.
//!
//! Both copies are bounded by the CATALOG and the page, never by the request's
//! text, so the one part of a handler a caller can enlarge runs with the catalog
//! free. Composing from the copy emits exactly what composing from the catalog
//! emitted: the copy holds the same records, and the only other input is the
//! request's own text.

use super::*;

/// The catalog guard a handler holds: what locking [`service_state`]'s handle
/// hands back.
pub type CatalogGuard<'a> = std::sync::MutexGuard<'a, ComAmazonawsGeoplacesPlacesserviceState>;

/// Copy out of the catalog everything one response is composed FROM and RELEASE
/// the guard, handing the copy back.
///
/// `copy` runs under the guard and must only read the catalog — the query-driven
/// composition belongs after this call, on what it returns.
pub fn copied_out<T>(
    state: CatalogGuard<'_>,
    copy: impl FnOnce(&ComAmazonawsGeoplacesPlacesserviceState) -> T,
) -> T {
    let copied = copy(&state);
    drop(state);
    copied
}

/// The records one page of results reports, cloned out of the catalog beside the
/// scores that selected them.
pub fn page_records(
    state: &ComAmazonawsGeoplacesPlacesserviceState,
    candidates: &[Scored],
) -> Vec<(PlaceRecord, Scored)> {
    candidates
        .iter()
        .map(|candidate| (state.places[candidate.index].clone(), *candidate))
        .collect()
}

/// The catalog vocabulary one query's candidates carry: the terms a `Query`
/// suggestion can stand for, and the words a refinement can complete a partially
/// typed word to.
///
/// Gathering it walks the CANDIDATES, so it is copied out under the guard; matching
/// it against the words a caller typed is driven by the query, so [`terms`] and
/// [`refinements`] run after the guard is released.
///
/// [`terms`]: QueryVocabulary::terms
/// [`refinements`]: QueryVocabulary::refinements
#[derive(Debug, Clone, Default)]
pub struct QueryVocabulary {
    /// Every `(QueryType, term)` pair the candidates carry, in candidate order and
    /// as the catalog spells it: each candidate's categories and food types — both
    /// of them terms for what a place IS or offers, which is what a `Category`
    /// query searches by ([`PlaceRecord::has_category_term`]) — then its business
    /// chains, the other kind `QueryType` enumerates.
    terms: Vec<(&'static str, String)>,
    /// The words a partially typed word may be completed to: the words of the text
    /// the candidates REPORT (every name they are known by and their assembled
    /// label) and of the vocabulary they are found by (their categories, food types
    /// and business chains), each kept as the catalog spells it, sorted and
    /// deduplicated so one query always refines to the same word.
    words: Vec<String>,
}

impl QueryVocabulary {
    /// The query TERMS a free-form query names: the categories, the food types and
    /// the business chains carried by the records it matched, whose own words
    /// account for every word of the query.
    ///
    /// Suggest answers "relevant places, points of interest, QUERY TERMS or
    /// SEARCH CATEGORY" and "possible matches or refinements that can be used to
    /// formulate a more accurate query", and `QueryType` enumerates exactly two
    /// kinds of such term — a category and a business chain — so these are the
    /// terms a `Query` suggestion can stand for.
    ///
    /// The term the caller typed most of comes first: a suggestion is ranked by
    /// how much of its OWN name the typed words accounted for
    /// ([`named_share`]), which is what puts the term a caller is part way
    /// through typing ahead of a longer one that merely contains that word. Then
    /// by how much of the query the term answered, then alphabetically, so one
    /// catalog always suggests the same terms in the same order.
    pub fn terms(&self, query: &str) -> Vec<QueryTerm> {
        let tokens = normalize_tokens(query);
        let mut found: Vec<QueryTerm> = Vec::new();
        for (query_type, term) in &self.terms {
            // The term answers the query only when its own words account for
            // every word the caller typed: a query naming a place and nothing
            // about what it IS suggests no category to search by.
            let Some(score) = score_against(&normalize_tokens(term), &tokens) else {
                continue;
            };
            if found
                .iter()
                .any(|kept| kept.query_type == *query_type && kept.term == *term)
            {
                continue;
            }
            found.push(QueryTerm {
                term: term.clone(),
                query_type,
                score,
                named_share: named_share(term, &tokens),
            });
        }
        found.sort_by(|left, right| {
            right
                .named_share
                .total_cmp(&left.named_share)
                .then(right.score.total_cmp(&left.score))
                .then_with(|| left.term.cmp(&right.term))
        });
        found
    }

    /// The refinements of a free-form query: for each word the caller typed that
    /// is NOT a whole word of anything the query matched, the shortest word of
    /// those matches it is the leading part of, reported with the span it
    /// replaces.
    ///
    /// A `QueryRefinement` is "the query term to be used in place of the original
    /// term" with the `[StartIndex, EndIndex)` span of that original term, so a
    /// refinement is a WORD-level substitution grounded in the catalog's own text:
    /// a partially typed word is refined to the word it completes to. A word that
    /// already spells a term of a matched record is complete, so there is nothing
    /// to refine about it. At most `limit` refinements are reported, in the order
    /// the words occur in the query.
    ///
    /// `query` is the text the request carried, so every span reported is an
    /// offset into it: a caller slicing its own query text with one gets the
    /// original term back.
    pub fn refinements(&self, query: &str, limit: usize) -> Vec<Refinement> {
        if limit == 0 {
            return Vec::new();
        }
        let complete: Vec<String> = self.words.iter().map(|word| word.to_lowercase()).collect();
        let mut refinements: Vec<Refinement> = Vec::new();
        for (typed, normalized, start_index, end_index) in QueryTokens::new(query).spans() {
            if complete.iter().any(|word| word == normalized) {
                continue;
            }
            let completion = self
                .words
                .iter()
                .filter(|word| {
                    let lowered = word.to_lowercase();
                    lowered != normalized && lowered.starts_with(normalized)
                })
                .min_by(|left, right| {
                    left.chars()
                        .count()
                        .cmp(&right.chars().count())
                        .then_with(|| left.cmp(right))
                });
            let Some(completion) = completion else {
                continue;
            };
            refinements.push(Refinement {
                original_term: typed.to_string(),
                refined_term: completion.clone(),
                start_index,
                end_index,
            });
            if refinements.len() == limit {
                break;
            }
        }
        refinements
    }
}

impl ComAmazonawsGeoplacesPlacesserviceState {
    /// The [vocabulary](QueryVocabulary) the candidates of one query carry, read
    /// out of the catalog so the matching runs off the guard.
    pub fn query_vocabulary(&self, candidates: &[Scored]) -> QueryVocabulary {
        let mut terms: Vec<(&'static str, String)> = Vec::new();
        let mut words: Vec<String> = Vec::new();
        for candidate in candidates {
            let place = &self.places[candidate.index];
            terms.extend(
                place
                    .categories
                    .iter()
                    .map(|category| (QUERY_TYPE_CATEGORY, category.name.clone()))
                    .chain(
                        place
                            .food_types
                            .iter()
                            .map(|food_type| (QUERY_TYPE_CATEGORY, food_type.clone())),
                    )
                    .chain(
                        place
                            .business_chains
                            .iter()
                            .map(|chain| (QUERY_TYPE_BUSINESS_CHAIN, chain.clone())),
                    ),
            );
            let mut sources: Vec<String> = place.names().map(str::to_string).collect();
            sources.push(place.assembled_label());
            sources.extend(place.categories.iter().map(|category| category.name.clone()));
            sources.extend(place.food_types.iter().cloned());
            sources.extend(place.business_chains.iter().cloned());
            for source in &sources {
                words.extend(display_words(source));
            }
        }
        words.sort();
        words.dedup();
        QueryVocabulary { terms, words }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The catalog guard is RELEASED by [`copied_out`], so the composition that
    /// follows it runs with the catalog free: another caller takes the catalog
    /// while this request still holds its copy.
    #[test]
    fn copying_the_page_out_releases_the_catalog() {
        let engine = ::engine::InMemoryEngine::new();
        let catalog = engine.state::<ComAmazonawsGeoplacesPlacesserviceState>();

        let copy = copied_out(catalog.lock(), |state| {
            page_records(
                state,
                &[Scored {
                    index: 0,
                    score: 1.0,
                    name_score: 1.0,
                    named_share: 1.0,
                    distance: 0,
                }],
            )
        });

        // Another request, on another thread, takes the catalog now — before this
        // one has composed anything out of its copy.
        let (taken, took) = std::sync::mpsc::channel();
        let other = catalog.clone();
        let thread = std::thread::spawn(move || {
            let held = other.lock();
            taken.send(held.places.len()).expect("the waiting receiver");
        });
        // Wait for the catalog to be taken, not for any length of time: a guard
        // this request still held would leave the condition unmet until the
        // deadline passes.
        let places = took
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("case concurrent-take: expected the catalog to be free, it was still held");
        thread.join().expect("the catalog-taking thread");

        assert_eq!(
            copy.len(),
            1,
            "case copied-page: expected one record copied out, got {}",
            copy.len()
        );
        assert!(
            places > 0,
            "case concurrent-take: expected the catalog the other caller took to hold \
             records, got {places}"
        );
        let state = catalog.lock();
        assert_eq!(
            copy[0].0.place_id, state.places[0].place_id,
            "case copied-page: expected the copy to carry the record the catalog holds \
             ({:?}), got {:?}",
            state.places[0].place_id, copy[0].0.place_id
        );
    }
}
