Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.trustedadvisor#TrustedAdvisor
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# The validation module's header cites "rule 3" for the @sensitive-value rule that the code it describes, and every other reference in the file, call rule 2

_Filed: 2026-12-29T02:27:01Z_
_Operation: BatchUpdateRecommendationResourceExclusion | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::validation` is the crate's one home for the WORDS of every input-validation refusal, and its header numbers the five clause rules it states so the rest of the file (and the handlers that build a clause) can cite them by number. Rule 2 is the value echo and its `@sensitive` exception; rule 3 is the unanchored `@pattern`.

The header paragraph that explains why a `@sensitive` member reached INSIDE a collection declines the whole rendering cites "rule 3" for that behaviour. The code it describes — `Rendering::emit`, the only place in the file that checks `SENSITIVE_MEMBERS` while walking a collection — cites "Rule 2" for the very same sentence, as do the three other references in the file to the `@sensitive` exception, while the unit test that pins the unanchored-`@pattern` behaviour is the one labelled "Rule 3".

The rule numbers in this file are not decoration: they are how the module ties a behaviour to the rule it implements, and this one points a reader at the `@pattern` rule for a decision that has nothing to do with `@pattern`. The only collection input member of this service is `RecommendationResourceExclusionList` on `BatchUpdateRecommendationResourceExclusion`, so this is the paragraph that governs how that operation's refusal sentence states its list. Nothing in any response changes; the defect is that the one home for the clause rules mis-cites its own numbering, so a maintainer changing "rule 3" touches the wrong rule.

## Evidence

The header's numbering — `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs:24-30`:

```
//! 2. a clause states the value the member held — the bytes the caller SUBMITTED, which
//!    past the framework's own 256-byte echo cap means reading them off the same built
//!    input again ([`with_submitted_values`]) — its dotted path and the requirement it
//!    failed — except on a member whose target shape the model marks `@sensitive`, whose
//!    value is never echoed ([`SENSITIVE_MEMBERS`], [`subject`]);
//! 3. a reported `@pattern` is the expression a value has to satisfy, WITHOUT the `^` /
//!    `$` anchors a model writes to demand a whole-string match ([`unanchored`]);
```

The paragraph that mis-cites it — same file, `:66-69`:

```
//! A `@sensitive` member reached INSIDE a collection declines the same way, so rule 3
//! holds wherever a value is stated and not only where the violation was raised. Declining
//! is ALL OR NOTHING per request ([`rendered_collections`]): otherwise the sentence for one
//! member would depend on the order the request's other members happen to be written in.
```

The code that paragraph describes, which cites rule 2 for the identical sentence — same file, `:643-655`:

```
    fn emit(&mut self, schema: &Schema, rendered: &str) {
        // Rule 2 holds wherever a value is stated, not only where the violation was
        // raised: a `@sensitive` member reached INSIDE a collection would otherwise be
        // echoed through that collection's rendering, which the clause for the collection
        // states. Nothing of this service's model puts one there today, so declining is
        // the whole answer — the clause keeps the framework's own summary.
        if schema
            .member_name()
            .is_some_and(|member| SENSITIVE_MEMBERS.contains(&member))
        {
            self.declined = true;
            return;
        }
```

Every other reference in the file agrees that the value-echo/`@sensitive` rule is rule 2 and that rule 3 is the `@pattern` rule — `:470` "A clause states the value the member held (rule 2)", `:484` "so rule 2's exception is not undone by the restoring walk's own offer to put such a value back", `:988` "Rule 2 reads the deepest NAMED segment, so a member inside a collection is classified by its own name", versus `:863` "Rule 3, over the forms a model writes a `@pattern` in: both anchors, one anchor,".

Test coverage of the two rules, which must stay unchanged: the `@pattern` test at `src/service/validation.rs:863` (labelled Rule 3) and the `@sensitive` test `only_a_sensitive_member_suppresses_the_value` at `:992`, whose rows include `("exclusions.1.member.updateReason", true)` — the inside-a-collection case this paragraph is about.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-trustedadvisor-trustedadvisor/src/service/validation.rs` and read lines 17-38: the header numbers the clause rules, making rule 2 the value echo with its `@sensitive` exception and rule 3 the unanchored `@pattern`.
2. Read line 66: the paragraph about a `@sensitive` member reached inside a collection says "so rule 3 holds wherever a value is stated and not only where the violation was raised".
3. Read lines 643-648: `Rendering::emit`, the code that declines the rendering for exactly that case, states the same sentence as "Rule 2 holds wherever a value is stated, not only where the violation was raised".
4. Run `grep -n '[Rr]ule [0-9]' src/service/validation.rs`: lines 470, 484, 644 and 988 all attach the `@sensitive`/value-echo behaviour to rule 2, and line 863 attaches `@pattern` to Rule 3 — line 66 is the only citation that disagrees.
