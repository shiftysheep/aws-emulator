Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 93f4c1742856112ba8f60ae2ba317130fb6f217a

# The suite that pins the five input-validation refusal rules numbers all five differently from the module that declares them, so "rule 3" and "rule 4" each name two different rules in this crate

_Filed: 2026-12-30T10:44:50Z_
_Operation: UpdateRecommendationLifecycle | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `93f4c1742856112ba8f60ae2ba317130fb6f217a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::validation` is the crate's one home for the WORDS of every input-validation refusal, and its header NUMBERS the five clause rules so the rest of the crate can cite them by number; four places in that file already do (`:470`, `:484`, `:644`, and the unit tests at `:863`, `:889`, `:988`). That numbering is normative enough that a mis-citation of it inside the same file was already treated as a defect and fixed (issue `20261229T022701Z-trustedadvisor-batchupdaterecommendationresourceexclusion-wrong-behavior--r2`, which corrected the header's "rule 3" to "rule 2" for the `@sensitive` exception).

The integration suite that pins those same five rules — the one the module itself points at ("pinned against recorded answers by `tests/all/validation_message_rendering.rs`") — labels its five sections 1..5 in a completely different order. Every single number disagrees:

| module header | suite section |
| --- | --- |
| rule 1 = the envelope | "Rule 5: the envelope counts and joins the clauses" |
| rule 2 = value echo + `@sensitive` exception | "Rule 3: a `@sensitive` member's value is never echoed" |
| rule 3 = unanchored `@pattern` | "Rule 1: a reported `@pattern` carries no anchors" |
| rule 4 = enum value-set order | "Rule 2: an enum's value set is listed in the order the service reports it" |
| rule 5 = collection rendering | "Rule 4: a collection member is stated as the collection the caller sent" |

So inside one crate "rule 3" means the unanchored `@pattern` in `src/` and the `@sensitive` suppression in `tests/`, and "rule 4" means the enum order in `src/` and the collection rendering in `tests/`. The suite's "Rule 3" section is the one driven through `UpdateRecommendationLifecycle` (and its organization sibling), whose `updateReason` is the only `@sensitive` input member this service models — so a maintainer who changes the `@sensitive` behaviour, greps for its rule number and lands on the suite's "Rule 1" (`@pattern`) rows is reading the wrong contract.

No response and no assertion changes: the fix is to cite the module's numbering from the suite's five section headers, leaving every expected message byte-identical.

## Evidence

The crate's one numbering — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs:17-38`:

```
//! 1. the envelope is `<N> validation error(s) detected: ` over one clause per failing
…
//! 2. a clause states the value the member held — the bytes the caller SUBMITTED, which
…
//!    value is never echoed ([`SENSITIVE_MEMBERS`], [`subject`]);
//! 3. a reported `@pattern` is the expression a value has to satisfy, WITHOUT the `^` /
//!    `$` anchors a model writes to demand a whole-string match ([`unanchored`]);
//! 4. an enum-constraint clause lists the member's legal values in the order the SERVICE
//!    reports that enum in …
//! 5. a clause about a COLLECTION member states the collection the caller sent, rendered
```

The same file citing that numbering from its own tests — `src/service/validation.rs:863` `/// Rule 3, over the forms a model writes a `@pattern` in: both anchors, one anchor,`, `:889` `/// Rule 4 is keyed by the enum's value SET: a set with a recorded order is reported in`, `:988` `/// Rule 2 reads the deepest NAMED segment, so a member inside a collection is`.

The same file pointing at the suite — `src/service/validation.rs:283-285`:

```
//! state and nothing here claims one. What IS recorded about this service's refusals — the
//! envelope and the clause skeleton, pinned against recorded answers by
//! `tests/all/validation_message_rendering.rs` — is reused rather than re-worded, so the
```

The suite's conflicting numbering — `tests/all/validation_message_rendering.rs`, `grep -n '[Rr]ule [0-9]'`:

```
186: // Rule 1: a reported `@pattern` carries no anchors
320: // Rule 2: an enum's value set is listed in the order the service reports it
478: // Rule 3: a `@sensitive` member's value is never echoed
595: // Rule 4: a collection member is stated as the collection the caller sent
749: // Rule 5: the envelope counts and joins the clauses
```

The suite's "Rule 3" section is driven through this operation — `tests/all/validation_message_rendering.rs:496-510`: rows `format!("UpdateRecommendationLifecycle with updateReason {reason:?}")` PUT to `/v1/recommendations/{priority}/lifecycle`, asserted with `sensitive_message(requirement)`; `updateReason` is the sole entry of `SENSITIVE_MEMBERS` (`src/service/validation.rs:132`).

Test coverage that must stay unchanged: every row of `tests/all/validation_message_rendering.rs` (the five sections above), `tests/all/refusal_sentence_one_builder.rs` and `tests/all/rejected_value_echo.rs` — only the five section-header comments change.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs` and read lines 17-38: the module numbers its five refusal rules (1 envelope, 2 value echo/`@sensitive`, 3 unanchored `@pattern`, 4 enum order, 5 collection rendering).
2. Run `grep -n '[Rr]ule [0-9]' src/service/validation.rs`: lines 470, 484, 644, 863, 889 and 988 all cite that numbering, and the fixed issue `20261229T022701Z-…-wrong-behavior--r2` corrected the one citation that did not.
3. Run `grep -n '[Rr]ule [0-9]' tests/all/validation_message_rendering.rs`: the suite the module names as the one that pins those rules (`src/service/validation.rs:283-285`) labels them Rule 1 = `@pattern`, Rule 2 = enum order, Rule 3 = `@sensitive`, Rule 4 = collection, Rule 5 = envelope — each number naming a different rule from the module's.
4. Observe that the suite's "Rule 3" section (`:478-524`) is the `UpdateRecommendationLifecycle` / `UpdateOrganizationRecommendationLifecycle` `updateReason` rows, i.e. the rule the module calls rule 2, so a grep for either number crosses the two files onto the wrong rule.
