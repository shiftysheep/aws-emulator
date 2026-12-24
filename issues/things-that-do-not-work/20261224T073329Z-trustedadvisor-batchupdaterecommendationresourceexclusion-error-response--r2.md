Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 428bf449eaf07464d214ba2a00bcb67c3f581714

# The batch's second "not stored" entry error hand-words its sentence instead of going through the crate's one home for it

_Filed: 2026-12-24T07:33:29Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: error-response_

> _Note: this issue was identified against the code base at commit `428bf449eaf07464d214ba2a00bcb67c3f581714`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchUpdateRecommendationResourceExclusion` has TWO per-entry "the store holds no entry under this identifier" paths, 15 lines apart in the same `handle` body, and only ONE of them goes through the crate's single home for that sentence.

* When the entry's own `arn` names no stored recommendation resource, the handler refuses through `crate::state::missing_resource_message::<ResourceEntry>` — the function `crate::state` declares EXACTLY so that a batch's per-entry message states the same sentence as the modelled `ResourceNotFoundException`.
* When the resource IS stored but `store.recommendations.get(&resource.recommendation_arn)` resolves to nothing — i.e. an identifier the handler resolved in the store names no entry of kind `RecommendationEntry` — the handler does NOT call that helper. It builds its own `format!("the recommendation that owns {} is not stored", exclusion.arn)` inline, under the same `"ResourceNotFoundException"` error code.

So the one rule the crate says must live in one place (how this service names a resource it holds nothing for) is decided twice inside one handler, and the second copy also names the WRONG identifier: the condition is about `resource.recommendation_arn` (a recommendation that is not stored), while the sentence echoes `exclusion.arn` (the recommendation-resource, which IS stored). A caller reading the entry is told the resource it named is missing when the helper would have told it which recommendation identifier resolved to nothing.

## Evidence

The crate names one home for this sentence, and names this very operation as the reason it exists — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:770-783`:

    /// The sentence this service refuses an identifier with when the store holds no
    /// entry of `Entry`'s kind under it: the kind of resource that was asked for,
    /// named by [`NamedResource::RESOURCE_NOUN`], and the identifier it was asked
    /// for by.
    ///
    /// Separate from [`missing_resource`] for the one refusal of this kind that is
    /// not a modelled exception shape but a code and a message per entry in a
    /// batch's error list (`BatchUpdateRecommendationResourceExclusion`), so that
    /// entry states the same sentence as the exception.
    pub fn missing_resource_message<Entry: NamedResource>(identifier: &str) -> String {
        format!(
            "no {} with the identifier {identifier}",
            Entry::RESOURCE_NOUN
        )
    }

and `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs:791-796`:

    /// This is the ONE home for that decision's wording, as
    /// [`lifecycle_update_conflict`] is for the 409 beside it: every handler that
    /// resolves an identifier in the store refuses through it, so the handlers that
    /// resolve the SAME identifier — the single read, the listings and the lifecycle
    /// update of one recommendation — cannot drift apart on how this service names a
    /// resource it holds nothing for.

The handler itself imports it with that same statement — `src/ops/batch_update_recommendation_resource_exclusion.rs:116-120`:

    /// The crate's one home for the sentence this service refuses an identifier
    /// with when the store holds no entry under it, worded from the stored entry's
    /// own noun — here as this batch's per-entry message rather than as the modelled
    /// exception shape.
    use crate::state::{missing_resource_message, ResourceEntry};

Path A uses it — `src/ops/batch_update_recommendation_resource_exclusion.rs:332-339`:

            let Some(resource) = store.recommendation_resources.get_mut(&exclusion.arn) else {
                errors.push(entry_error(
                    &exclusion.arn,
                    "ResourceNotFoundException",
                    missing_resource_message::<ResourceEntry>(&exclusion.arn),
                ));
                continue;
            };

Path B, resolving an identifier in the same store, does not — `src/ops/batch_update_recommendation_resource_exclusion.rs:344-359`:

            let owning_type = store
                .recommendations
                .get(&resource.recommendation_arn)
                .map(|recommendation| recommendation.r#type.as_str());
            match owning_type {
                None => {
                    errors.push(entry_error(
                        &exclusion.arn,
                        "ResourceNotFoundException",
                        format!(
                            "the recommendation that owns {} is not stored",
                            exclusion.arn
                        ),
                    ));
                    continue;
                }

For comparison, every sibling handler that resolves a recommendation ARN in the store refuses through the helper, e.g. `src/ops/get_recommendation.rs:287-292` (`missing_resource::<RecommendationEntry>(&input.recommendation_identifier)`) and `src/ops/update_recommendation_lifecycle.rs:248-258`.

Test coverage: `tests/all/missing_resource_one_builder.rs` pins that the "identifier names nothing in the store" refusal comes from one builder, and `tests/all/batch_exclusion_unique_arns.rs` / `tests/all/batch_exclusion_foreign_account.rs` cover the batch's other refusal paths; neither reaches the owning-recommendation-absent branch.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/state.rs` and read the doc on `missing_resource_message` (lines 770-783) and on `missing_resource` (lines 786-796): the crate declares one home for the sentence it refuses an identifier with when the store holds no entry under it, and says `missing_resource_message` exists so a batch's per-entry message states that SAME sentence.
2. Open `src/ops/batch_update_recommendation_resource_exclusion.rs` and read the import at lines 116-120, which repeats that claim.
3. Compare the two not-found branches in the same `handle` body: line 336 calls `missing_resource_message::<ResourceEntry>(&exclusion.arn)`; lines 352-357 build a bespoke `format!("the recommendation that owns {} is not stored", exclusion.arn)` for an identifier (`resource.recommendation_arn`) that likewise resolved to no stored entry.
4. Note the second branch also echoes `exclusion.arn` (the resource, which IS stored) rather than the `resource.recommendation_arn` whose lookup actually failed, so the message names the wrong identifier.
