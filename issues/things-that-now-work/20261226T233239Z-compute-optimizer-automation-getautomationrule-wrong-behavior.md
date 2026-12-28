Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: 483cd76242cf605c28fbe74d44994b12506dc36d

# The not-found wording census splits the rule operations by `@readonly`, a trait GetAutomationRule does not carry — so its own criterion puts GetAutomationRule among the four "mutations"

_Filed: 2026-12-26T23:32:38Z_
_Operation: GetAutomationRule | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `483cd76242cf605c28fbe74d44994b12506dc36d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/not_found_wording.rs` owns the crate's census of which rule operations name the ARN in their 404 and which answer the fixed, resource-independent sentence. `RULE_MUTATIONS` is `pub(crate)` precisely so the family is counted ONCE for the whole crate ("a census of it lives here once, so no suite can under-count it"), and two sibling suites iterate it.

The module states the criterion that census is derived from twice, and both statements are wrong about one operation: it says the four mutations are the `RuleArn`-ARN operations "which are not `@readonly`", and that "the reports are the two that are" — naming `GetAutomationRule` and `ListTagsForResource` as the @readonly pair. The model marks only `ListTagsForResource` `@readonly` of the six operations whose ARN member targets `RuleArn`; `GetAutomationRule` carries no `@readonly` trait at all. Applied literally, the stated criterion therefore selects FIVE operations as mutations (Update, Delete, TagResource, UntagResource and GetAutomationRule) and ONE as a report, while the table the file builds, the handler under it and the suite's own assertions treat GetAutomationRule as a report.

The criterion the rest of the crate states for the same family is the correct one and is not the `@readonly` one: the same doc comment's second half ("i.e. every operation that takes `ruleRevision` as its optimistic-concurrency token") and both sibling suites word it that way, and the handlers justify the split by MUTATION-vs-READ and never by `@readonly`. So the crate carries two criteria for one census, only one of which matches the model, and the one that does not is the one the census header leads with — a reader extending the family (say, for a new `RuleArn` operation) sizes it on a trait this service hardly uses.

No behaviour is wrong: the responses and every existing assertion stand. What is wrong is the stated derivation of the census the crate's rule-404 coverage is driven from.

## Evidence

The criterion, stated twice in the census file:

- `tests/all/not_found_wording.rs:12-16`:
```
//! The mutations are the four operations whose ARN member targets the model's
//! `RuleArn` and which are not `@readonly`
//! (`smithy_query(query="operation",operation="UpdateAutomationRule,DeleteAutomationRule,TagResource,UntagResource")`);
//! the reports are the two that are
//! (`GetAutomationRule`, `ListTagsForResource`).
```
- `tests/all/not_found_wording.rs:47-49`:
```
/// The four mutations of a rule: the operations whose ARN member targets the
/// model's `RuleArn` and which are not `@readonly`, i.e. every operation that
/// takes `ruleRevision` as its optimistic-concurrency token.
```

What the model says. `smithy_query(query="operation",operation="GetAutomationRule,ListTagsForResource")` answers, for `ListTagsForResource`:
```
"input_shape": "ListTagsForResourceRequest", "output_shape": "ListTagsForResourceResponse", "readonly": true
```
and for `GetAutomationRule` — whose `ruleArn` member does target `RuleArn` (`"ruleArn": {"target": "RuleArn", "required": true, ...}`) — the signature ends with no `readonly` flag at all:
```
"input_shape": "GetAutomationRuleRequest", "output_shape": "GetAutomationRuleResponse"
```
The crate's own generated surface agrees: `OPERATIONS.md:158-160` lists `## ListTagsForResource` with `- **Traits:** @readonly`, and `OPERATIONS.md:68-71` lists `## GetAutomationRule` with no `**Traits:**` line whatsoever (the first line under the heading is `- **Input:** \`ruleArn\` ...`).

The code and the table that contradict the criterion:

- `src/ops/get_automation_rule.rs:205-212` answers the fixed sentence, i.e. treats the operation as a report:
```
        let Some(rule) = guard.rules.get(&input.rule_arn) else {
            return Err(GetAutomationRuleErrorModeled::ResourceNotFoundException(
                ResourceNotFoundException {
                    message: Some(crate::state::RESOURCE_NOT_FOUND_MESSAGE.to_string()),
```
- `tests/all/not_found_wording.rs:53-58` holds exactly four names, GetAutomationRule not among them:
```
pub(crate) const RULE_MUTATIONS: [&str; 4] = [
    "UpdateAutomationRule",
    "DeleteAutomationRule",
    "TagResource",
    "UntagResource",
];
```

The criterion the rest of the crate states for the same census (the one that does select those four):

- `tests/all/revision_precondition.rs:12-14` — `//! of the four mutations received the request` / ``//! ([`crate::not_found_wording::RULE_MUTATIONS`], the census of the operations`` / `//! that take the token).`
- `tests/all/error_payloads.rs:107-110` — `/// an optimistic-concurrency token, which is each of the four mutations of a` / ``/// rule ([`crate::not_found_wording::RULE_MUTATIONS`]) and not only the two that`` / `/// carry the rule's body`
- and the handlers word the split by kind of call, never by the trait: `src/ops/tag_resource.rs:328-331` — `/// The modelled 404 (`ResourceNotFoundException`, HTTP 404). A tag addition is a` / `/// MUTATION of the rule the `resourceArn` names, so the message NAMES that ARN` / `/// ([`crate::state::rule_not_found_message`]); the fixed sentence that names no` / `/// resource is the wording the tag READ answers with.` (the same sentence at `src/ops/update_automation_rule.rs:469-472` and `src/ops/untag_resource.rs:309-312`).

Meanwhile the one handler that does justify its wording by the trait is the one that really carries it: `src/ops/list_tags_for_resource.rs:5` — ``//! IMPLEMENTED. A pure read (`@readonly` in the model): it looks the automation``.

Test coverage of the behaviour (unchanged by the fix): `tests/all/not_found_wording.rs::a_mutation_of_an_absent_rule_names_the_arn_it_was_sent` (:137), `::a_report_on_an_absent_rule_keeps_the_fixed_sentence` (:174, which drives `GetAutomationRule` and `ListTagsForResource`) and `::the_wording_splits_only_once_the_rule_is_gone` (:212).

## Steps to Reproduce

1. Read `tests/all/not_found_wording.rs:12-16`: the census is derived from "the operations whose ARN member targets the model's `RuleArn` and which are not `@readonly`", with `GetAutomationRule` and `ListTagsForResource` named as "the two that are" @readonly.
2. Ask the model: `smithy_query(query="operation", operation="GetAutomationRule,ListTagsForResource")`. `ListTagsForResource` comes back with `"readonly": true`; `GetAutomationRule` comes back with no `readonly` flag. The crate's own `OPERATIONS.md` shows the same: line 160 gives `ListTagsForResource` `- **Traits:** @readonly`, while the `## GetAutomationRule` section (lines 68-72) carries no `**Traits:**` line.
3. Apply the stated criterion to the six `RuleArn`-ARN operations (`GetAutomationRule`, `UpdateAutomationRule`, `DeleteAutomationRule`, `TagResource`, `UntagResource`, `ListTagsForResource`): five of them are not `@readonly`, so the criterion yields five "mutations", not four, and one report, not two.
4. Read `tests/all/not_found_wording.rs:53-58` and `src/ops/get_automation_rule.rs:205-212`: the table holds four names and the handler answers `RESOURCE_NOT_FOUND_MESSAGE`, i.e. both treat `GetAutomationRule` as a report — the opposite of what the criterion selects.
5. Compare the second half of the same comment (`:47-49`, "i.e. every operation that takes `ruleRevision` as its optimistic-concurrency token") and the sibling suites `tests/all/revision_precondition.rs:12-14` and `tests/all/error_payloads.rs:107-110`, which state that token-based criterion and really do select the four.
