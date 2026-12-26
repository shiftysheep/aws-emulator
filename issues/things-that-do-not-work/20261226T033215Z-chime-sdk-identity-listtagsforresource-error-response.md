Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: c8b898c99b86d840561d5c3a46000b46e6b2cd07

# The three shared tagging routes never apply the crate's bot-space non-disclosure rule, so they answer an absent AppInstanceBot ARN with a different class and Code than the bot-keyed operations

_Filed: 2026-12-26T03:32:15Z_
_Operation: ListTagsForResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `c8b898c99b86d840561d5c3a46000b46e6b2cd07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for a call whose addressed resource is an `AppInstanceBot` the store holds no bot under: it earns the permanent `ForbiddenException` (403, `Code` `Forbidden`) carrying the one fixed sentence, "whether no bot was ever minted under that ARN, one was minted and deleted, or the app instance it hangs off is gone", so a caller learns nothing about which bots exist. `DescribeAppInstanceBot`, `UpdateAppInstanceBot` and `DeleteAppInstanceBot` all read that decision through `crate::state::unresolved_bot_decision`.

The three generic tagging routes — `ListTagsForResource`, `TagResource`, `UntagResource` — are also addressed by the resource's own ARN (`ResourceARN`), and the crate's own doc says the bot rule is "about the resource the request addresses" and explicitly excludes only "an operation that merely CARRIES a bot ARN as a member of a request addressed to another resource". Yet `crate::state::tagging_arn_refusal`, the one verdict all three tagging handlers resolve, never consults `unresolved_bot_decision` / `addresses_app_instance_bot`: it goes straight from `store.taggable(arn)` to `unresolved_tagging_refusal(store.unresolved_arn(arn), arn)`, which classifies a never-created bot ARN as `UnresolvedClass::Absence` and answers the modelled `BadRequestException` (400) with `Code` `NotFound` and the message `resource <arn> does not exist`.

Two consequences inside this one crate:

1. The same unresolvable bot ARN gets two different answers depending on the route — 403 `Forbidden` from `/app-instance-bots/{arn}`, 400 `NotFound` from `/tags` — which directly contradicts the sentence under `classify_unresolved_arn` that "a tagging call and a describe/update/delete cannot answer the same unresolvable ARN with different `Code`s".
2. The disclosure the bot rule exists to prevent is reachable through `GET /tags?arn=...`: a live bot answers 200 with its tag set, an absent bot answers 400 `resource <arn> does not exist`, so a caller can enumerate which bot ARNs this emulator holds.

The same gap is written into the shared directory on delete: `DeleteAppInstanceBot` records `crate::state::withdrawal_for(&state, bot_arn)`, which runs through the same `unresolved_tagging_refusal` and therefore publishes the ABSENCE refusal for a deleted bot — so whichever family member serves the next tagging call for that ARN also discloses that the bot is gone, while this service's own `DescribeAppInstanceBot` answers 403 for it.

## Evidence

The rule, and its stated scope — services/.../src/state/unresolved_arn.rs:35-38:
```
//! One space of ARNs is answered before that question is even asked: a call ADDRESSED BY the
//! ARN of an `AppInstanceBot` this store holds no bot under ([`unresolved_bot_decision`]) is
//! not told whether a bot is there, so it earns the permanent refusal whichever way the ARN
//! came to resolve to nothing.
```
and src/state/unresolved_arn.rs:283-298 (doc of `unresolved_bot_decision`):
```
/// A request whose addressed resource is a bot of an app instance that this store holds no
/// bot under is one the caller is not allowed to make: it is answered with the modelled
/// permanent refusal ([`forbidden_decision`] — HTTP 403, naming no ARN and no reason),
/// whether no bot was ever minted under that ARN, one was minted and deleted, or the app
/// instance it hangs off is gone.
...
/// Nor does it reach
/// an operation that merely CARRIES a bot ARN as a member of a request addressed to another
/// resource (the identity `CreateAppInstanceAdmin` promotes under an app instance it is
/// addressed by): the refusal is about the resource the request addresses.
```

The claim the tagging path breaks — src/state/unresolved_arn.rs:203-208 (doc of `classify_unresolved_arn`):
```
/// Every caller of this rule — the operations addressed by an ARN of their own
/// ([`unresolved_refusal`]) and the three generic tagging routes
/// ([`super::tagging_arn::tagging_arn_refusal`], which also PUBLISHES it on a delete) —
/// reads the class and the code from here and only wraps them in its own reporting enum, so
/// a tagging call and a describe/update/delete cannot answer the same unresolvable ARN with
/// different `Code`s.
```

The other side — src/state/tagging_arn.rs:527-537, the one verdict all three tagging handlers read, with no bot-space consultation anywhere in it:
```
pub fn tagging_arn_refusal(
    store: &ComAmazonawsChimesdkidentityChimeidentityserviceState,
    directory: &ChimeTagDirectory,
    resource_arn: &str,
) -> Option<TaggingArnRefusal> {
    // `None` when the ARN names a resource a tagging call may address; otherwise WHY
    // it does not, which is what decides the refusal.
    let unresolved = (!store.taggable(resource_arn)).then(|| store.unresolved_arn(resource_arn));
    if let Some(unresolved) = unresolved {
        return Some(unresolved_tagging_refusal(unresolved, resource_arn));
    }
```
(a grep for `unresolved_bot_decision` / `addresses_app_instance_bot` in src/state/tagging_arn.rs matches nothing; the only `bot` tokens in that file are `BOT_SEGMENT` for `owned_resource_kinds` and prose about the three creates.)

That verdict resolves to the absence class for a bot ARN under a LIVE instance, via src/state.rs:691-700:
```
    pub fn unresolved_arn(&self, arn: &str) -> UnresolvedArn {
        if self
            .deleted_app_instances
            .keys()
            .any(|deleted| arn_is_at_or_under(arn, deleted))
        { return UnresolvedArn::DeletedAppInstance; }
        UnresolvedArn::NeverExisted
    }
```
and src/state/unresolved_arn.rs:230-234:
```
        UnresolvedArn::NeverExisted => UnresolvedDecision {
            class: UnresolvedClass::Absence,
            code: NOT_FOUND_CODE,
            message: absent_resource_sentence(),
        },
```
which src/state/tagging_arn.rs:442 maps to `Self::BadRequest { code, message }` and src/ops/list_tags_for_resource.rs:184-188 serves as:
```
                crate::state::TaggingArnRefusal::BadRequest { code, message } => {
                    ListTagsForResourceErrorModeled::BadRequestException(BadRequestException {
                        code: Some(code),
                        message: Some(message),
                    })
                }
```

The bot-keyed sibling in the same crate, which DOES apply the rule — src/ops/describe_app_instance_bot.rs:199-205:
```
        let Some(record) = state.bot(&input.app_instance_bot_arn) else {
            return Err(unresolved_bot_refusal(crate::state::unresolved_bot_decision(
                &state,
                &input.app_instance_bot_arn,
            ))
            .into());
        };
```

The delete half that publishes the absence refusal for a deleted bot — src/ops/delete_app_instance_bot.rs:237-240:
```
        let withdrawal = crate::state::withdrawal_for(&state, &input.app_instance_bot_arn);
        tag_directory
            .lock()
            .withdraw(&input.app_instance_bot_arn, withdrawal);
```

Test coverage: tests/all/undisclosed_bot_arns.rs:6-13 pins the rule ("a request whose addressed resource is a bot of an `AppInstance` … is a request the caller is not allowed to make, answered with the modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`) … Every operation addressed by such an ARN answers that way and none of them reports whether a bot is there") but exercises only `GET/PUT/DELETE /app-instance-bots/{arn}`; it never issues a `/tags` call. tests/all/resource_tagging.rs and tests/all/reserved_tag_keys.rs exercise the tagging routes only against an `AppInstance` and an `AppInstanceUser`, and src/ops/list_tags_for_resource.rs's own test module mints bots only to tag LIVE ones — so no test or comment in the crate states a reason for exempting the tagging routes from the bot rule.

## Steps to Reproduce

1. Create an AppInstance: `POST /app-instances` with `{"Name":"inst","ClientRequestToken":"tok-1"}`; note `AppInstanceArn`, e.g. `arn:aws:chime:us-east-1:000000000000:app-instance/AAA`.
2. Ask the bot-keyed read about a bot that does not exist: `GET /app-instance-bots/arn%3Aaws%3Achime%3Aus-east-1%3A000000000000%3Aapp-instance%2FAAA%2Fbot%2FZZZ`. Observe `403 ForbiddenException`, `Code: Forbidden`, message `You are not allowed to make this request.` — nothing of the request echoed, nothing disclosed about whether the bot exists.
3. Ask the shared tagging route about the SAME ARN: `GET /tags?arn=arn%3Aaws%3Achime%3Aus-east-1%3A000000000000%3Aapp-instance%2FAAA%2Fbot%2FZZZ`.
4. Observe `400 BadRequestException` with `Code: NotFound` and `Message: resource arn:aws:chime:us-east-1:000000000000:app-instance/AAA/bot/ZZZ does not exist` — a different status, a different shape, a different `Code`, and the caller's ARN echoed back, for the very ARN space whose calls the crate documents as disclosing nothing.
5. Now create a real bot under AAA (`POST /app-instance-bots`) and call `GET /tags?arn=<that bot's ARN>`: 200 with its tag set. Comparing the two answers tells a caller exactly which bot ARNs this emulator holds — the enumeration the bot rule exists to prevent.
6. Repeat with `POST /tags?operation=tag-resource` and `POST /tags?operation=untag-resource` naming the absent bot ARN: both answer 400 `NotFound` instead of the 403 the bot-keyed routes answer.
7. Delete the real bot (`DELETE /app-instance-bots/{arn}`) and call `GET /tags?arn=<that bot's ARN>` again: the withdrawal `DeleteAppInstanceBot` published is the absence refusal, so the tagging route (and any sibling family member serving it) answers 400 `resource <arn> does not exist`, while `GET /app-instance-bots/{arn}` for the same deleted bot answers 403 Forbidden.
