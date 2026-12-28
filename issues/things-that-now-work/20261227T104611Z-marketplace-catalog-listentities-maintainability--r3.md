Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 93e67658b05e5a4ef4e9f3720c7e2d4553be4b85

# The `Sort$SortOrder` default-then-direction decision is spelled out in all three ordering sites instead of being made once beside its `Sort$SortBy` sibling

_Filed: 2026-12-27T10:46:11Z_
_Operation: ListEntities | Class: maintainability_

> _Note: this issue was identified against the code base at commit `93e67658b05e5a4ef4e9f3720c7e2d4553be4b85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::sort_attribute` holds the `Sort$SortBy` half of the ordering decision in ONE place — its module doc says a list operation "asks for the attribute to order by rather than spelling the default and the refusal out again", and names the sort DIRECTION as one of the sibling cross-operation decisions "this crate holds in one place each".

The direction half is only half-held. `crate::state::sorts_descending` answers "which value means descending", but the step in front of it — an absent `SortOrder` means `DEFAULT_SORT_ORDER` — is open-coded at every one of the three sites that order a page: twice as `sort.sort_order.unwrap_or_else(|| crate::state::DEFAULT_SORT_ORDER.to_string())` (once per list handler, each under an identical hand-copied comment) and once as `type_sort_order.unwrap_or(crate::state::DEFAULT_SORT_ORDER)` for `EntityTypeSort`. The three copies can drift: a fourth ordering site, or an edit to one of the three, can default differently from the others, which is exactly the drift `sort_attribute`, `page_size`, `page_offset` and `filter_predicates` were each centralised to prevent.

A single `state` helper taking the member as the request carried it and answering the direction (the composition `sorts_descending(asked.unwrap_or(DEFAULT_SORT_ORDER))`) would make the decision once. Every response and every existing test stays byte-for-byte unchanged: the three sites already compute the same value.

## Evidence

The crate's own statement that this is a one-place decision:

src/state/sort_attribute.rs:6-11 — "//! The sibling of the other cross-operation list decisions this crate holds in\n//! one place each — the page size ([`page_size`]), the page token\n//! ([`page_offset`]), the sort DIRECTION ([`sorts_descending`]) and the\n//! `FilterList` rule ([`filter_predicates`]) — so a list operation asks for the\n//! attribute to order by rather than spelling the default and the refusal out\n//! again."

Copy 1 — src/ops/list_change_sets.rs:236-240:
"        // `Sort$SortOrder` is a modelled enum, already refused at the boundary\n        // if it carried anything else; its documented default is DESCENDING.\n        let sort_order = sort\n            .sort_order\n            .unwrap_or_else(|| crate::state::DEFAULT_SORT_ORDER.to_string());"
(used at src/ops/list_change_sets.rs:296 — `if crate::state::sorts_descending(&sort_order)`)

Copy 2 — src/ops/list_entities.rs:311-315, the same comment and the same expression:
"        // `Sort$SortOrder` is a modelled enum, already refused at the boundary\n        // if it carried anything else; its documented default is DESCENDING.\n        let sort_order = sort\n            .sort_order\n            .unwrap_or_else(|| crate::state::DEFAULT_SORT_ORDER.to_string());"
(used at src/ops/list_entities.rs:364 — `descending: crate::state::sorts_descending(&sort_order),`)

Copy 3 — src/ops/list_entities.rs:358-360, the same composition for `EntityTypeSort`:
"                descending: crate::state::sorts_descending(\n                    type_sort_order.unwrap_or(crate::state::DEFAULT_SORT_ORDER),\n                ),"

The half that IS centralised, for contrast — src/state.rs:374-383:
"/// Whether `sort_order` reads a page from the greatest sort key down.\n…\n/// This is the one place that decision is made, so each list operation turns a\n/// `SortOrder` into a direction the same way, whatever order the default happens\n/// to be.\npub fn sorts_descending(sort_order: &str) -> bool {"

Existing tests that pin the behaviour the fix must leave unchanged: tests/all/sort_order_direction.rs, tests/all/one_sort_by_decision.rs, tests/all/one_sort_by_default_for_both_sort_members.rs, tests/all/model_declared_sort_attributes.rs.

## Steps to Reproduce

1. Read src/state/sort_attribute.rs:6-11: the crate states that the page size, the page token, the sort DIRECTION and the `FilterList` rule are each held "in one place", and that a list operation therefore does not spell "the default … out again".
2. Read src/ops/list_change_sets.rs:236-240 and src/ops/list_entities.rs:311-315: the identical two-line comment and the identical `sort.sort_order.unwrap_or_else(|| crate::state::DEFAULT_SORT_ORDER.to_string())` appear in both handlers.
3. Read src/ops/list_entities.rs:358-360: a third copy of the same composition, `sorts_descending(type_sort_order.unwrap_or(DEFAULT_SORT_ORDER))`, for `EntityTypeSort$SortOrder`.
4. Compare with src/state.rs:374-383 (`sorts_descending`) and src/state/sort_attribute.rs:46-58 (`sort_attribute`), where the other halves of the same decision are each made once.
5. Note that a `state` helper answering the direction from the member as carried would replace all three, leaving every served page and every assertion in tests/all/sort_order_direction.rs unchanged.
