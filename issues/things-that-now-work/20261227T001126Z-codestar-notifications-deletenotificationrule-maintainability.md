Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 86acb4c4614224367d455d8d2600eeaa0670e431

# State the RuleArnRefusal class->modelled-error mapping once, as TagKeysRefusal::into_error already does

_Filed: 2026-12-27T00:11:26Z_
_Operation: DeleteNotificationRule | Class: maintainability_

> _Note: this issue was identified against the code base at commit `86acb4c4614224367d455d8d2600eeaa0670e431`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate holds TWO refusal classifications that have exactly the same shape: a `state`-owned enum carrying (class, text), which each handler has to word in its OWN per-operation error enum.

For tag keys the crate solves this ONCE: `TagKeysRefusal::into_error(over_limit, reserved_key)` takes the two per-operation constructors and owns the branch, and the handlers (`tag_resource.rs`, `untag_resource.rs`, `create_notification_rule.rs`) each reduce to a three-line `refusal.into_error(over_limit, invalid)`.

For the rule ARN the identical branch — `NotAuthorized` -> `AccessDeniedException`, `OutsideModelledForm` -> `ValidationException` — is re-derived in EIGHT handlers, one `fn refused_arn` per operation, and `crate::state::rule_arn` itself documents that re-derivation as the design ("each operation maps the class onto the modelled error of its own channel"). The eight copies have already drifted in form — three spell it as a `match` over the error enum followed by one `.into()`, five spell it as a `match` whose second arm calls the local `invalid(...)` — so nothing in the crate holds them to one answer. `RuleArnRefusal` carries no `into_error` at all, although the sibling refusal type next to it does, and the two classes it has to reach are exactly the two modelled shapes every one of these operations already constructs.

Fix: give `RuleArnRefusal` an `into_error<E>(not_authorized, outside_form)` beside `TagKeysRefusal::into_error`, and let each handler pass its own two constructors. Every response byte and every existing test stays unchanged — the mapping being centralised is the mapping each copy already performs.

## Evidence

The rule stated ONCE for the sibling refusal type — services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/state.rs:1327-1348:

    /// Word this refusal in the caller's OWN error type: `over_limit` builds the operation's
    /// `LimitExceededException` and `reserved_key` its `ValidationException` ...
    /// The error enums are per-operation generated types, so the two CONSTRUCTORS have to
    /// come from the handler; which condition reaches which of them, and what text it is
    /// stated with, is the business of this ONE function — so no path that takes tag keys
    /// from a caller re-derives either, and a change to a refusal's text or its class
    /// reaches every such path at once.
    pub fn into_error<E>(
        self,
        over_limit: impl FnOnce(String) -> E,
        reserved_key: impl FnOnce(String) -> E,
    ) -> E {

The SAME rule re-derived per operation — src/state/rule_arn.rs:79-81:

    /// Why a submitted `Arn` is refused, as the CLASS of the answer that states it: each
    /// operation maps the class onto the modelled error of its own channel, so the status and
    /// the code a caller branches on are the model's.

Copy 1 of 8 — src/ops/delete_notification_rule.rs:101-114:

    fn refused_arn(refusal: crate::state::RuleArnRefusal) -> DeleteNotificationRuleError {
        match refusal {
            crate::state::RuleArnRefusal::NotAuthorized(message) => {
                DeleteNotificationRuleErrorModeled::AccessDeniedException(AccessDeniedException {
                    message: Some(message),
                })
            }
            crate::state::RuleArnRefusal::OutsideModelledForm(message) => {
                DeleteNotificationRuleErrorModeled::ValidationException(ValidationException {
                    message: Some(message),
                })
            }
        }
        .into()
    }

Copy 2 of 8, the SAME rule written a different way — src/ops/subscribe.rs:128-138:

    fn refused_arn(refusal: crate::state::RuleArnRefusal) -> SubscribeError {
        match refusal {
            crate::state::RuleArnRefusal::NotAuthorized(message) => {
                SubscribeErrorModeled::AccessDeniedException(AccessDeniedException {
                    message: Some(message),
                })
                .into()
            }
            crate::state::RuleArnRefusal::OutsideModelledForm(message) => invalid(message),
        }
    }

The remaining six copies, all matching on the same two variants: src/ops/describe_notification_rule.rs:120, src/ops/list_tags_for_resource.rs:103, src/ops/tag_resource.rs:117, src/ops/untag_resource.rs:120, src/ops/unsubscribe.rs:108, src/ops/update_notification_rule.rs:117.

Test coverage that must stay green and unchanged: tests/all/rule_arn_authorization.rs:369-377 `an_arn_that_cannot_name_a_rule_is_refused_by_every_operation_that_takes_one`, :448-458 `an_unauthorized_arn_reveals_nothing_about_which_rules_exist`, :303-312 `an_arn_the_modelled_expression_admits_reaches_the_handler`, tests/all/list_tags_for_resource.rs:658-672, and the unit test src/state/rule_arn.rs:149-265 `an_arn_is_judged_by_the_resource_type_it_names_before_the_form_it_is_in`.

## Steps to Reproduce

1. Open src/state.rs:1319-1349 and read `TagKeysRefusal::into_error`, the crate's stated single place for 'which condition reaches which [error constructor]'.
2. Open src/state/rule_arn.rs:79-109 and note `RuleArnRefusal` has no counterpart — only the enum and `rule_arn_refusal`.
3. grep -n 'fn refused_arn' services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/ops/*.rs — eight hits (delete_notification_rule.rs:101, describe_notification_rule.rs:120, list_tags_for_resource.rs:103, subscribe.rs:128, tag_resource.rs:117, untag_resource.rs:120, unsubscribe.rs:108, update_notification_rule.rs:117), each re-writing the same two-arm NotAuthorized/OutsideModelledForm branch, in two different spellings.
