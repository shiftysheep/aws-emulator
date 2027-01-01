Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 05b1d58213f34858a44eb0635437d459432a65db

# Clause::value_half is documented as "decided by its FIRST violation" while the code under it explicitly re-decides it from a later violation

_Filed: 2026-12-28T02:59:33Z_
_Operation: RegisterSubscriptionProvider | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `05b1d58213f34858a44eb0635437d459432a65db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/validation.rs` builds the `ValidationException` envelope by grouping boundary violations into `Clause`es keyed by (member path, requirement). The `Clause` struct documents its `value_half` field as being fixed by the first violation that created the clause. The loop that fills those clauses states — and implements — the opposite rule: it says in so many words that EVERY violation of a clause decides its half, and it writes `clause.value_half = ValueHalf::Withheld` (plus `clause.values.clear()`) for a *later* violation whose value this service withholds. The two statements sit ~190 lines apart in one file and cannot both be the rule.

A second symptom of the same stale field doc is on the neighbouring `values` field, documented as "empty for a clause that states no value half at all": a clause whose `value_half` is `ValueHalf::Null` (created by a violation carrying no value) still accumulates values from any later violation of the same key at lines 479-483, because only the `Withheld` half short-circuits that push at lines 476-478. `Clause::render` then renders `"Value null"` and silently drops whatever was collected, so `values` is non-empty for a clause that states no value from them.

The defect is in the recorded rule, not in the wording of a response: the code's behaviour is the one its inline comment describes, and the field doc that contradicts it is what a reader (or the next editor of this file) consults when deciding whether a clause's half may be revised. Nothing in the crate pins the field doc's claim, which is how the two halves could drift: `grep value_half` over the crate matches only `src/service/validation.rs`, and the only suite about this rule (`tests/all/withheld_value_clause.rs`) asserts the withheld rendering, not which violation decided it. Note that the file's OTHER "first violation decides" sentence, at `src/service/validation.rs:503`, is about `tag_api_refusal` and is correct there — which is precisely why the identical-sounding sentence at line 275 reads as deliberate rather than stale.

## Evidence

Side 1 — the field doc, `services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/service/validation.rs:272-276`:
```
    /// The offending values, in walk order, capped at [`MAX_RENDERED_ELEMENTS`] — empty
    /// for a clause that states no value half at all.
    values: Vec<String>,
    /// Which value half the clause states, decided by its FIRST violation.
    value_half: ValueHalf,
```

Side 2 — the code under it, in the same file, `src/service/validation.rs:465-483`:
```
        // EVERY violation of a clause decides its half, not only the first one that
        // reached it: violations are grouped by the member path and the requirement they
        // share, so one of them carrying a value this service withholds withholds the
        // value half of the clause they share — and the values already collected for it.
        if half == ValueHalf::Withheld {
            clause.value_half = ValueHalf::Withheld;
            clause.values.clear();
            continue;
        }
        // A clause that states no value half holds no values either: a value this service
        // withholds is not carried into the rendering at all.
        if clause.value_half == ValueHalf::Withheld {
            continue;
        }
        if let Some(value) = violation.value.as_deref() {
            if clause.values.len() < MAX_RENDERED_ELEMENTS {
                clause.values.push(value.to_string());
            }
        }
```
The clause is created with `value_half: half` from the first violation at `src/service/validation.rs:455-462` (`value_half: half,` at line 460), and the half is then overwritten at line 470 by a later violation — the exact case the field doc says cannot happen.

That the `Null` half still collects values it never renders: `Clause::render` branches only on `self.value_half` (`src/service/validation.rs:364-380`), with `ValueHalf::Null => "Value null".to_string()` at line 366, so `self.values` is unread for such a clause.

The correct, non-contradicting use of the same phrase elsewhere in the file, `src/service/validation.rs:503-504`:
```
/// The FIRST violation decides, because it is the first thing the walk found wrong and
/// the tag APIs state one refusal rather than an envelope of clauses.
```

Test coverage: `tests/all/withheld_value_clause.rs:210` (`a_withheld_tag_selection_is_stated_with_no_value_half`) and the in-file unit test `src/service/validation.rs:881` (`a_withheld_value_leaves_the_clause_with_no_value_half`) pin the WITHHELD rendering; neither asserts which violation of a grouped clause decided the half, so no test holds the field doc's claim. `grep -n 'value_half\|FIRST violation' services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions` matches only this one source file plus those two tests.

## Steps to Reproduce

1. Open services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/service/validation.rs and read the doc on the `Clause::value_half` field at line 275: "Which value half the clause states, decided by its FIRST violation."
2. Scroll to lines 465-472 in the same file: the comment states "EVERY violation of a clause decides its half, not only the first one that reached it" and the code immediately assigns `clause.value_half = ValueHalf::Withheld;` for a violation that is NOT the first one to reach that clause (the clause was created at line 460 with `value_half: half` from the first).
3. Confirm the path is live rather than hypothetical: send POST /subscription/RegisterSubscriptionProvider with a `SecretArn` outside its modelled pattern AND a `Tags` map of 51 entries. `tag_api_refusal` (src/service/validation.rs:512-552) returns None because the first violation sits on `secretArn`, so both violations reach `envelope`, and the `Tags` violation is classified `ValueHalf::Withheld` by `ValueHalf::of` (lines 315-325) via `WITHHELD_MEMBERS`.
4. Read the neighbouring `values` field doc at lines 272-274 ("empty for a clause that states no value half at all") against lines 476-483: only the `Withheld` half short-circuits the push, so a clause whose half is `ValueHalf::Null` accumulates values that `Clause::render` (lines 364-380) never reads, because the `Null` arm renders the fixed string "Value null".
5. Note that no test asserts either claim: `grep -n value_half` over the crate matches only src/service/validation.rs and the two suites named in the evidence, neither of which pins which violation decided the half.
