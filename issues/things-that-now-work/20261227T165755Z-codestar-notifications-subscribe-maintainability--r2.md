Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Subscribe words the incomplete-target class a second time, inline, instead of through state::incomplete_target

_Filed: 2026-12-27T16:57:54Z_
_Operation: Subscribe | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` declares ONE text for the class "a Target did not carry both of its members" (`incomplete_target`), and says in so many words that stating both members through one function is what keeps the refusals of that class from drifting apart. The three paths that store a target (`CreateNotificationRule`, `UpdateNotificationRule`, `Subscribe`) all reach that text through `st::rule_targets_from`, which returns `Err(incomplete_target(member))`.

`Subscribe` additionally carries a second, hand-written sentence for the same class: after `rule_targets_from` succeeds it calls `.into_iter().next().ok_or_else(|| misconfigured("Target is required"))?`. That branch is a second copy of the same rule ("this request carried no usable Target") worded in the handler rather than beside the class in `crate::state`, so the two can drift. It is also unreachable: `rule_targets_from` is handed a one-element slice (`std::slice::from_ref(&input.target)`), and for a one-element slice it either returns `Err(incomplete_target(..))` or pushes exactly one normalized entry, so `next()` is always `Some`.

Removing the branch (or expressing the absent-target case through `st::incomplete_target`) changes no response and no existing test, since nothing can reach the inline sentence.

## Evidence

The crate's declared single text for the class, state.rs:1198-1211:
  "/// How this service states that a target did not carry one of its two members: ONE text
   /// for the class, naming the MEMBER the target is missing and nothing of the request.
   ...
   /// Stating both members through one function is what keeps the two refusals of this class
   /// from drifting apart.
   pub fn incomplete_target(member: &str) -> String {
       format!("Target.{member} is required for every target")
   }"

The second, inline wording in the handler, src/ops/subscribe.rs:194-205:
  "let target_list = std::slice::from_ref(&input.target);
   ...
   let target = st::rule_targets_from(target_list)
       .map_err(misconfigured)?
       .into_iter()
       .next()
       .ok_or_else(|| misconfigured(\"Target is required\"))?;"

Why the branch cannot be reached — `rule_targets_from` pushes one entry per target or returns Err, state.rs:1223-1250:
  "for target in targets { let address = target.target_address.as_deref().filter(..).ok_or_else(|| incomplete_target(\"TargetAddress\"))?; ... None => normalized.push(RuleTarget { .. }) }
   Ok(normalized)"

Test coverage that pins the class's one wording across all three paths, tests/all/error_message_rules.rs:305-404:
  "/// RULE: a refusal over a `Target` that did not carry both of its members states the
   /// MEMBER that is missing and no submitted value"
  with `let expected = format!("Target.{member} is required for every target");` asserted for
  `("CreateNotificationRule", "/createNotificationRule", ..), ("Subscribe", "/subscribe", ..), ("UpdateNotificationRule", "/updateNotificationRule", ..)` — none of which can produce the inline sentence.

## Steps to Reproduce

1. Read services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/state.rs:1198-1250 — `incomplete_target` is declared as the ONE text for the class and `rule_targets_from` is the one producer of it.
2. Read src/ops/subscribe.rs:194-205 — the handler adds `misconfigured("Target is required")` as a second wording of the same class.
3. Observe that `rule_targets_from` is called with a one-element slice, so its `Ok` value always holds exactly one entry and the `ok_or_else` branch is dead.
4. Run the suite in tests/all/error_message_rules.rs (`an_incomplete_target_names_the_missing_member_and_never_the_address`): every refused Subscribe reports `Target.TargetAddress is required for every target`, never `Target is required`.
