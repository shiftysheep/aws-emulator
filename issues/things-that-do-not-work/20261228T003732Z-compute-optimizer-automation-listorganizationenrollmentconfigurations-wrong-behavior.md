Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 5d22ca825c5732068f931893c1f9732b7a9731c6

# Seven listings document a `nextToken` refusal for a cursor the sequence does not reach that `walk_page`'s keyed arm hardcodes away, so the branch is unreachable for every token they mint

_Filed: 2026-12-28T00:37:32Z_
_Operation: ListOrganizationEnrollmentConfigurations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5d22ca825c5732068f931893c1f9732b7a9731c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Three of this crate's listings page their sequence with `crate::state::resume_keyed_page` and four more with `crate::state::resume_positioned_page` (which is `resume_keyed_page` keyed by `position_key`). Each of the seven carries a comment — and, for six of them, an `unissued_token()` doc — stating that the helper "answers nothing for a cursor naming a position this sequence does not reach", and each has a matching `let Some(..) = served else { return Err(unissued_token()) }` branch.

The helper does not do that. `walk_page`'s keyed arm hardcodes `reached` to `true` and says so in its own comment ("there is no position here to refuse"), and `resume_keyed_page`'s own doc confines the refusal to "a cursor that names no item (one minted before this listing ordered its sequence by a key)". Since `walk_page` mints every token with `resume_after: page.last().and_then(&key)` and these seven listings pass a `key` that always answers `Some`, every token they issue names an item — so `resume_keyed_page` returns `Some(..)` for all of them and the documented refusal branch is unreachable.

The consequence the comments deny is the one `tests/all/page_walk_across_a_removal.rs` deliberately pins: a walk whose tail has been removed resumes at the suffix after the cursor key and ends with an empty page and no `nextToken`, which is exactly the outcome `resume_page`'s own doc argues against for the OTHER walk ("instead of reporting an empty page and no `nextToken`, which a client reads as the authoritative end of the sequence"). The code is the side the tests fix; the seven handler comments are the side that is wrong, and a reader of any of them is told these listings refuse a stale token they in fact serve.

Affected (comment / doc making the claim, and the dead branch under it):
- `list_organization_enrollment_configurations.rs:252-255` + `:264-266`, and its `unissued_token` doc at `:286-289`
- `list_accounts.rs:255-258` + `:266-268`
- `list_organizational_units.rs:262-265` + `:274-276`, doc at `:296-299`
- `list_automation_rules.rs:247-249`, doc at `:267-269`
- `list_automation_events.rs:283-285`, doc at `:303-305`
- `list_recommended_actions.rs:291-293`, doc at `:311-313`
- `list_automation_rule_preview.rs:310-312`, doc at `:330-332`

The three listings that genuinely can reach the refusal — `ListAutomationEventSteps`, `ListRecommendedActionSummaries`, `ListAutomationRulePreviewSummaries` — use `page_entry_offset` + `resume_page`, where `reached` really is computed, and their identical wording is correct.

## Evidence

The claim, src/ops/list_organization_enrollment_configurations.rs:252-255:
```
        // id sorts after it: `crate::state::resume_keyed_page`. It answers
        // nothing for a cursor naming a position this sequence does not reach,
        // which is a token this listing never minted and so the same refusal as
        // one that does not decode at all.
```
and the branch it describes, src/ops/list_organization_enrollment_configurations.rs:264-266:
```
        let Some((page, next_token)) = served else {
            return Err(unissued_token());
        };
```

The same claim, src/ops/list_accounts.rs:255-258:
```
        // `crate::state::resume_keyed_page`. It answers nothing for a cursor
        // naming a position this sequence does not reach, which is a token this
        // listing never minted and so the same refusal as one that does not
        // decode at all.
```
and src/ops/list_organizational_units.rs:262-265 (identical sentence), plus the `unissued_token` docs at src/ops/list_automation_rules.rs:267-269, src/ops/list_automation_events.rs:303-305, src/ops/list_recommended_actions.rs:311-313, src/ops/list_automation_rule_preview.rs:330-332: "one that decodes to no cursor at all, or one naming a position the sequence this listing pages does not reach."

The code that cannot answer it, src/state.rs:4820-4830:
```
    let (resumed_at, reached) = match after {
        // Keyed: the first item the previous page's last key sorts before. Every
        // key is a position this sequence either still holds or has had the item
        // of removed, and the suffix after a removed key is the walk's own
        // remainder, so there is no position here to refuse.
        Some(after) => (
            items
                .by_ref()
                .find(|item| key(item).is_none_or(|item_key| item_key.as_str() > after)),
            true,
        ),
```

and the helper's own doc, src/state.rs:4722-4725:
```
/// `cursor` is what [`page_entry_cursor`] answered: `None` — a request carrying
/// no token — starts at the front of the sequence, and a cursor that names no
/// item (one minted before this listing ordered its sequence by a key) resumes
/// by position, under the rule [`resume_page`] states, refusal included.
```

Why no token these listings mint can reach that arm — src/state.rs:4743 (`resume_keyed_page` always supplies a key) and src/state.rs:4846-4851 (every minted token carries it):
```
        |item| Some(key(item)),
```
```
    let next_token = has_more.then(|| {
        encode_page_token(&PageCursor {
            offset: offset.saturating_add(page.len()),
            filter_fingerprint,
            resume_after: page.last().and_then(&key),
        })
    });
```

The opposite design, stated for the walk that DOES refuse, src/state.rs:4681-4683:
```
/// into: `None` is answered and the caller refuses the token it did not issue,
/// instead of reporting an empty page and no `nextToken`, which a client reads as
/// the authoritative end of the sequence.
```

Test coverage that pins the code (and therefore fixes the comments as the wrong side): tests/all/page_walk_across_a_removal.rs:5-13 — "a `nextToken` names the ITEM the previous page stopped after — by the position the store gave it, which it keeps while the store holds it, or by the key the sequence is ordered on — rather than a count of the items currently in front of it"; also tests/all/page_walk_across_writes.rs and tests/all/organizational_unit_page_walk_across_writes.rs. No test asserts that any of the seven listings refuses a token whose position the sequence no longer reaches.

## Steps to Reproduce

1. Read src/ops/list_organization_enrollment_configurations.rs:252-255: the comment states `resume_keyed_page` "answers nothing for a cursor naming a position this sequence does not reach", and :264-266 answers `unissued_token()` for that case.
2. Follow `resume_keyed_page` to src/state.rs:4737-4745: it forwards `cursor.resume_after` as `after` and `|item| Some(key(item))` as the key, then returns `reached.then_some(..)`.
3. Read src/state.rs:4820-4830: with `after` = `Some(..)` the arm returns `reached = true` unconditionally, with the comment "there is no position here to refuse".
4. Read src/state.rs:4846-4851: every token this walk mints sets `resume_after` from the same always-`Some` key, so `after` is `Some(..)` for every token these listings issue — the `else { return Err(unissued_token()) }` branch is unreachable.
5. Compare with src/state.rs:4722-4725 and :4681-4683, where the refusal is confined to a cursor that names no item, and with tests/all/page_walk_across_a_removal.rs:5-13, which pins the suffix-after-the-key behaviour the comments deny.
6. Repeat for the six sibling handlers listed in the description, each of which repeats the same sentence over a keyed or positioned walk.
