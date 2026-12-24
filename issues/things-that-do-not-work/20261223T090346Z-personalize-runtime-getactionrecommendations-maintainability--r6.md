Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: a85e12c11530ec709746b28412e942f769a2da19

# The prediction seed's personalization part is hand-inlined as the raw userId in two of the three handlers, bypassing RequiredInput::personalization

_Filed: 2026-12-23T09:03:46Z_
_Operation: GetActionRecommendations | Class: maintainability_

> _Note: this issue was identified against the code base at commit `a85e12c11530ec709746b28412e942f769a2da19`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`scoring::Seed` declares that its `personalization` field is "The ONE personalization input the resolved resource uses" and points at `RequiredInput::personalization` as the predicate that answers it. `GetRecommendations` asks that predicate before composing its seed. `GetActionRecommendations` and `GetPersonalizedRanking` do not: each asks the registry for the two SIBLING questions (`missing_input` for "was the input supplied?" and `personalizing_user` for "whose interactions do we read?") and then hands the RAW `user_id` straight into `Seed::without_context` / `Seed::with_context`, re-stating inline — by the handler knowing its own recipe type — the very branch the registry owns.

This is the same rule implemented twice: once as `RequiredInput::personalization`'s exhaustive `match` (which the compiler forces a new recipe type to update), and once as the hard-coded assumption "the input this operation's recipe type uses is `userId`" written into two seed compositions. The copies agree only because `RecipeType::required_input` happens to map both `PERSONALIZED_RANKING` and `PERSONALIZED_ACTIONS` to `RequiredInput::User`, a value neither seed line reads. The interaction-reader half of exactly this split was already filed and fixed (issue `20261210T010123Z-personalize-runtime-getactionrecommendations-maintainability--r5`, which routed `interactions_of` / `action_interactions_of` through `personalizing_user`); the SCORE-SEED half of the same split was left behind, so the two handlers now ask the predicate for the interaction rows one statement before hard-coding the answer for the score.

The fix is the same shape as that one: hand `campaign.required_input().personalization(user_id, "")` (and `RecipeType::PersonalizedRanking.required_input().personalization(user_id, "")`) to the seed, matching the `missing_input` / `personalizing_user` calls each handler already makes. Every response and every existing test stays byte-identical, because `personalization(user_id, "") == user_id` for `RequiredInput::User`, which is what both recipe types map to today.

## Evidence

The rule and the field that names it — `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/scoring.rs:174-176`:
```
    /// The ONE personalization input the resolved resource uses — `userId` or
    /// `itemId`; see [`crate::state::RequiredInput::personalization`].
    personalization: &'a str,
```

The predicate itself — `src/state.rs:247-263`:
```
    /// The personalization input a resource that needs `self` actually USES, out of a
    /// request's `userId` and `itemId`: "USER_PERSONALIZATION - userId required, itemId
    /// not used RELATED_ITEMS - itemId required, userId not used"
...
    pub fn personalization<'a>(self, user_id: &'a str, item_id: &'a str) -> &'a str {
```

The path that ASKS it — `src/ops/get_recommendations.rs:367-372`:
```
        let personalization = resolved.required_input.personalization(user_id, item_id);
        let seed = scoring::Seed::with_context(
            &resolved.scope,
            personalization,
            input.context.as_ref(),
        );
```

Bypass 1 — `src/ops/get_action_recommendations.rs:293-294` asks the registry for the sibling question, `:310` hard-codes the answer for the seed:
```
        let recorded =
            ingested.action_interactions_of(campaign.required_input().personalizing_user(user_id));
...
        let seed = scoring::Seed::without_context(&campaign.arn, user_id);
```
and the same handler's own prose two lines above the first of those, `src/ops/get_action_recommendations.rs:289-292`, states the rule line 310 breaks:
```
        //    ([`crate::state::RequiredInput::personalizing_user`]), asked of the campaign
        //    this handler resolved, one statement after its sibling question. The handler
        //    therefore does not re-state which personalization input its recipe type uses:
        //    a recipe type that stopped personalizing for a user would stop reading a
```

Bypass 2 — `src/ops/get_personalized_ranking.rs:326-330` asks the sibling predicate, `:370` does not:
```
        let recorded = ingested.interactions_of(
            RecipeType::PersonalizedRanking
                .required_input()
                .personalizing_user(user_id),
        );
...
        let seed = scoring::Seed::with_context(&campaign.arn, user_id, input.context.as_ref());
```

Why the copies agree today, and only today — `src/state.rs:226-232`:
```
    pub fn required_input(self) -> RequiredInput {
        match self {
            Self::UserPersonalization | Self::PersonalizedRanking => RequiredInput::User,
            Self::RelatedItems => RequiredInput::Item,
            Self::PersonalizedActions => RequiredInput::User,
        }
    }
```

Tests that cover the seam and must stay byte-identical (the substituted expression evaluates to the same `&str`):
- `tests/all/shared_score_seed.rs:3-13` — "ONE composition of the prediction-score seed, driven through all three inference operations... these suites call that same helper from the test side and compare its shares against what each operation actually reports".
- `tests/all/one_user_id_reading.rs` — pins that one reading of `userId` feeds every consumer, the score seed included.
- `tests/all/unused_personalization_input.rs`, `tests/all/personalize_runtime_shared_scoring_order.rs`, `tests/all/tie_break_order.rs`, `tests/all/score_denominator.rs`.

## Steps to Reproduce

1. Read `src/state/scoring.rs:174-176`: the `Seed.personalization` field is documented as "The ONE personalization input the resolved resource uses — `userId` or `itemId`; see [`crate::state::RequiredInput::personalization`]".
2. Read `src/ops/get_recommendations.rs:367`: that handler asks the predicate — `let personalization = resolved.required_input.personalization(user_id, item_id);` — and hands the result to `Seed::with_context`.
3. Read `src/ops/get_action_recommendations.rs:293-294` then `:310`: the handler asks `campaign.required_input().personalizing_user(user_id)` for the interaction rows, then hands the RAW `user_id` to `scoring::Seed::without_context(&campaign.arn, user_id)` instead of `campaign.required_input().personalization(user_id, "")`.
4. Read the same file's `:289-292`, which claims "The handler therefore does not re-state which personalization input its recipe type uses" — line 310 re-states it.
5. Read `src/ops/get_personalized_ranking.rs:326-330` then `:370`: same pattern — the predicate is asked for the interaction rows, the raw `user_id` is handed to `Seed::with_context`.
6. Read `src/state.rs:226-232`: the three paths agree only because `PERSONALIZED_RANKING` and `PERSONALIZED_ACTIONS` both map to `RequiredInput::User` in a `match` the two seed lines never read; change either arm and only `GetRecommendations`' seed follows.
7. Route the two seed compositions through the predicate each handler already calls one statement earlier and re-run `cargo test -p service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime`: every suite above passes unchanged, since both expressions evaluate to the same `&str` for `RequiredInput::User`.
