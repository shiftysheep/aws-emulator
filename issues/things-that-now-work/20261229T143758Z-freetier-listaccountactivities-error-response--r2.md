Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: 0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe

# state.rs documents the `[Message = …]` envelope as carrying every self-worded refusal — including the unissued-token one — while ListAccountActivities states that very condition outside it

_Filed: 2026-12-29T14:37:58Z_
_Operation: ListAccountActivities | Class: error-response_

> _Note: this issue was identified against the code base at commit `0a95ec73b5a40c9f5f96600e7fc0ce00678e25fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::stated_validation` is this crate's ONE statement of the envelope a `ValidationException` that a handler raises for itself carries. Its doc makes two unqualified claims that the crate's own code and its own sibling doc, ten lines above, contradict:

1. It names "a pagination token the service did not issue" among the refusals that are "all recorded carrying it" (the `[Message = …]` envelope). But the doc of `ACTIVITIES_INVALID_NEXT_TOKEN`, declared immediately above it in the same file, says of that same condition: "What `ListAccountActivities` states for that same condition, and it states it VERBATIM — no envelope." So state.rs asserts both that every unissued-token refusal carries the envelope and that one of this service's two unissued-token refusals does not.

2. It closes with "so it is written ONCE here and every handler that refuses a request itself states its sentence through this." Three of the four handlers that refuse a request for themselves do NOT: `list_account_activities.rs` has no call of `stated_validation` at all and words its page-size-ceiling refusal and its unissued-token refusal verbatim (its own `refusal` doc says the opposite of state.rs: "Every refusal this operation words itself carries its sentence alone, not wrapped in the envelope `crate::state::stated_validation` states a condition in"); `upgrade_account_plan.rs` states `PAYMENT_INSTRUMENT_VET_FAILURE` through `stated_verbatim`; `get_free_tier_usage.rs` states its enum clauses through `stated_verbatim`. `stated_validation` has exactly two callers (`get_free_tier_usage.rs::validation`, `upgrade_account_plan.rs::validation`), not "every handler".

The same overreach is repeated on the test side: the header of `tests/all/unissued_page_token_offset.rs` says an unissued token is refused "in the one wording this service refuses every unissued token in" — singular, service-wide — while `tests/all/activity_plane_refusals.rs` asserts with `assert_ne!` that the two listings' sentences DIFFER, and the test body of `unissued_page_token_offset.rs` is in fact careful to re-read the wording per operation inside its loop (so the suite passes only because its code is narrower than its header).

Nothing on the wire is wrong today and nothing here asks for a wording change: the two sentences are pinned by `activity_plane_refusals.rs` with a stated reason. The defect is that the crate's single census of "which refusals carry the service envelope" states a universal rule that its own code breaks in three handlers, so a reader of `stated_validation` — the place a later refusal is wired through — concludes `ListAccountActivities` already states its unissued-token refusal in that envelope, when its handler routes that sentence through a function documented as deliberately avoiding it.

## Evidence

The claim, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:879-891:
```
/// The `message` a `ValidationException` this service's OWN validation layer
/// raises carries: the sentence stating the condition, in the envelope that
/// layer states every one of them in.
///
/// The envelope is the layer's rather than any one condition's — a refusal of a
/// filter's root-operator arity, of a match-option count and of a pagination
/// token the service did not issue are all recorded carrying it — so it is
/// written ONCE here and every handler that refuses a request itself states its
/// sentence through this.
```
```
pub fn stated_validation(sentence: &str) -> String {
    format!("[Message = {sentence}]")
}
```

The same file, ten lines above, denying it for the same condition — state.rs:869-877:
```
/// What `ListAccountActivities` states for that same condition, and it states it
/// VERBATIM — no envelope.
///
/// The two listings do not share one sentence: each states the one the live
/// service answers it with, so the wording is a property of the operation that
/// states it and not of the condition alone ...
pub const ACTIVITIES_INVALID_NEXT_TOKEN: &str = "Invalid nextToken";
```

The handler that breaks the rule — src/ops/list_account_activities.rs:211-218:
```
        let offset = match crate::state::page_offset(
            PAGE_KIND,
            input.next_token.as_deref(),
            catalog.len(),
        ) {
            Some(offset) => offset,
            None => return Err(refusal(crate::state::ACTIVITIES_INVALID_NEXT_TOKEN)),
        };
```
with its own refusal writer, src/ops/list_account_activities.rs:261-276:
```
/// Refuse the request with this operation's own modelled `ValidationException`
/// (HTTP 400), stating `message` VERBATIM.
///
/// Every refusal this operation words itself carries its sentence alone, not
/// wrapped in the envelope `crate::state::stated_validation` states a condition
/// in: an input BOUND (a page size above the ceiling it serves, a `nextToken` it
/// never issued) is worded where the bound lives (`crate::state`) ...
fn refusal(message: impl Into<String>) -> ListAccountActivitiesError {
    ListAccountActivitiesErrorModeled::ValidationException(ValidationException {
        message: message.into(),
    })
    .into()
}
```

The sibling listing, which DOES use the envelope for the identical condition — src/ops/get_free_tier_usage.rs:186-193:
```
        let offset = match crate::state::page_offset(
            PAGE_KIND,
            input.next_token.as_deref(),
            records.len(),
        ) {
            Some(offset) => offset,
            None => return Err(validation(crate::state::INVALID_NEXT_TOKEN)),
        };
```

Two more handlers that refuse for themselves outside the envelope — src/ops/upgrade_account_plan.rs:220-224:
```
        if target == crate::state::PLAN_TYPE_PAID && !store.payment_instrument_vetted(account_id) {
            return Err(stated_verbatim(
                crate::state::PAYMENT_INSTRUMENT_VET_FAILURE,
            ));
        }
```
and src/ops/get_account_activity.rs:239-247, whose doc restates the rule state.rs breaks:
```
/// Every refusal of a value the MODEL constrains goes through here: ... and as the service's
/// own validation envelope ([`crate::state::stated_validation`]) is reserved for
/// the conditions a handler checks that no constraint declares.
```
(an unissued `nextToken` and a page size above `ACTIVITIES_MAX_RESULTS_CEILING` are exactly "conditions a handler checks that no constraint declares", and `ListAccountActivities` states both outside that envelope).

The same overreach on the test side — tests/all/unissued_page_token_offset.rs:10-14:
```
//! past the end of the stored collection — is as unissued as a token of the
//! other listing or of no listing at all, and is refused with the modelled
//! `ValidationException` (HTTP 400) in the one wording this service refuses
//! every unissued token in, rather than answered as "the listing is
//! exhausted".
```
against tests/all/activity_plane_refusals.rs:512-519, which asserts the opposite:
```
    // The two listings do not share one sentence, so a client must not read one
    // listing's wording off the other.
    let [(first_op, _, first), (second_op, _, second)] = &listings;
    assert_ne!(
        first, second,
        "case the two listings: {first_op} and {second_op} state their own sentence, got \
         {first:?} for both"
    );
```

Test coverage: `tests/all/activity_plane_refusals.rs:463-519` (`each_listing_states_its_own_unissued_token_sentence`) pins both sentences — `ACTIVITIES_INVALID_NEXT_TOKEN` verbatim for the activity listing and `stated_validation(INVALID_NEXT_TOKEN)` for the usage listing — and `tests/all/validation_message_rules.rs:290-389` pins the same pair. Correcting the two overreaching sentences (state.rs:883-886 and unissued_page_token_offset.rs:12-14) changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:883-886 — "a refusal of ... a pagination token the service did not issue are all recorded carrying it — so it is written ONCE here and every handler that refuses a request itself states its sentence through this".
2. Read state.rs:869-877, ten lines above, for the SAME condition — "What `ListAccountActivities` states for that same condition, and it states it VERBATIM — no envelope."
3. Grep the crate for `stated_validation(`: the only callers are src/ops/get_free_tier_usage.rs:663 and src/ops/upgrade_account_plan.rs:275 — two handlers, not "every handler".
4. Read src/ops/list_account_activities.rs:217 and :271-276 — the unissued-token sentence and the page-size-ceiling sentence are returned through a `refusal` whose own doc says it deliberately does not use that envelope.
5. Read src/ops/upgrade_account_plan.rs:220-224 and src/ops/get_account_activity.rs:248-253 — two more self-worded refusal paths outside the envelope.
6. Compare tests/all/unissued_page_token_offset.rs:12-14 ("the one wording this service refuses every unissued token in") with tests/all/activity_plane_refusals.rs:512-519, which asserts `assert_ne!` on those two wordings.
