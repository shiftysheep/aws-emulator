// SPDX-License-Identifier: CC0-1.0

//! WHICH questions of a lens review the profile associated with a workload prioritizes.
//!
//! A profile "records your business priorities" so that a review can be weighed against
//! them, which is what the modelled `Profile`/`ProfileTemplate` pair expresses and what
//! `AnswerSummary$QuestionType`, `ListAnswers`' `QuestionPriority` filter and the
//! `PrioritizedRiskCounts` roll-up all report. The selections a profile records are answers
//! to the published profile template ([`super::profile_template`]), whose questions and
//! choices are this emulator's own content, and the questions of a lens are that lens's own
//! content — so the mapping BETWEEN them is this emulator's own too, exactly as both
//! catalogs are, and it lives here alone so that the per-question priority, the filter and
//! the roll-up cannot disagree about what a profile prioritizes.
//!
//! The mapping is by PILLAR: every lens AWS publishes is organized into the six pillars of
//! the Well-Architected Framework ([`super::official_lenses::WELL_ARCHITECTED_PILLARS`]),
//! and a business priority is a priority about one of them — reducing cost is the cost
//! optimization pillar, and keeping a workload available is the reliability pillar. A review
//! is therefore prioritized to the questions the pillars its profile's
//! selections name ask, which is a part of the review rather than all of it: the remaining
//! pillars' questions stay in the review and are reported as non-prioritized.
//!
//! A selection no row names prioritizes nothing on its own, and a lens organized into
//! pillars outside the published six (a custom lens's imported document defines its own)
//! has no question in a prioritized pillar, so nothing of it is prioritized.

use std::collections::{BTreeMap, BTreeSet};

/// The pillars one selected profile-template choice prioritizes a review to, by the
/// `ChoiceId` that choice is published under ([`super::PROFILE_TEMPLATE_QUESTIONS`]).
///
/// Only the selections that say what a review is FOR appear here: the business value the
/// profile is built around, which is what its workloads are worth to the organization and so
/// what a review of them has to protect first. The remaining selections say something else
/// about the review and the organization around it — the kind of organization, the phase the
/// workloads are at, and which improvements the next review is asked to look at, which names
/// an intention rather than the pillar a best practice belongs to — so they prioritize no
/// pillar of their own.
///
/// A test pins that every `ChoiceId` here is one the published template offers and every
/// `PillarId` one the framework publishes, so a revision of either catalog cannot leave a
/// row naming something no caller can see.
pub const PRIORITIZED_PILLARS_BY_CHOICE: &[(&str, &[&str])] = &[
    // The business cannot operate without them, so a review raises staying available and
    // staying protected first.
    ("value-business-critical", &["reliability", "security"]),
    // The people outside the organization judge them by how they respond and by what is done
    // with the data they are trusted with.
    ("value-external-strategic", &["performance", "security"]),
    // The organization's own teams carry a strategic initiative on them, so how they are run
    // is what a review raises first.
    ("value-internal-strategic", &["operationalExcellence"]),
    // They run the business day to day, which is weighed against how they are run and what
    // they cost.
    (
        "value-internal-business",
        &["operationalExcellence", "costOptimization"],
    ),
    // Nothing strategic rests on them, so a review raises what they cost.
    ("value-general-use", &["costOptimization"]),
    // They exist to try something out, so what they consume for it is what a review raises.
    (
        "value-experiment-test",
        &["costOptimization", "sustainability"],
    ),
];

/// The pillars the answers `answered` records prioritize: the union of the pillars each
/// selected choice names ([`PRIORITIZED_PILLARS_BY_CHOICE`]).
///
/// `answered` is a profile's answers as the store holds them
/// ([`super::ProfileRecord::questions`]), so this is read off the SELECTIONS rather than
/// off which questions were answered — a profile that selects nothing prioritizes nothing.
pub fn prioritized_pillars_of(answered: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<String> {
    answered
        .values()
        .flatten()
        .filter_map(|choice_id| {
            PRIORITIZED_PILLARS_BY_CHOICE
                .iter()
                .find(|(choice, _)| choice == choice_id)
        })
        .flat_map(|(_, pillars)| pillars.iter().map(|pillar| (*pillar).to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::official_lenses::WELL_ARCHITECTED_PILLARS;
    use crate::state::PROFILE_TEMPLATE_QUESTIONS;

    /// Every row names a choice the published template offers and a pillar the framework
    /// publishes: the mapping is between the two catalogs, so neither side may name
    /// something the other does not.
    #[test]
    fn every_mapped_choice_and_pillar_is_published() {
        for (choice_id, pillars) in PRIORITIZED_PILLARS_BY_CHOICE {
            let offered = PROFILE_TEMPLATE_QUESTIONS
                .iter()
                .any(|question| question.offers_choice(choice_id));
            assert!(
                offered,
                "case {choice_id:?}: the published template must offer the mapped choice"
            );
            for pillar in *pillars {
                assert!(
                    WELL_ARCHITECTED_PILLARS
                        .iter()
                        .any(|(published, _)| published == pillar),
                    "case {choice_id:?}: expected a published PillarId, got {pillar:?}"
                );
            }
        }
    }

    /// A profile answering the template prioritizes a part of the review rather than all of
    /// it: the business priority it names is one pillar, so the pillars it prioritizes are
    /// fewer than the framework's.
    #[test]
    fn a_profiles_selections_prioritize_some_of_the_pillars() {
        for question in PROFILE_TEMPLATE_QUESTIONS {
            for choice in question.choices {
                let answered: BTreeMap<String, BTreeSet<String>> = [(
                    question.question_id.to_string(),
                    [choice.choice_id.to_string()].into_iter().collect(),
                )]
                .into_iter()
                .collect();
                let prioritized = prioritized_pillars_of(&answered);
                assert!(
                    prioritized.len() < WELL_ARCHITECTED_PILLARS.len(),
                    "case {:?}: one selection cannot prioritize every pillar, got \
                     {prioritized:?}",
                    choice.choice_id
                );
            }
        }
    }
}
