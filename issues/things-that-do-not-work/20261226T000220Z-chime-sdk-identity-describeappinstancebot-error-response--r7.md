Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: d9b0249c129d9c95a3c7ee2f90cf57056ba6febd

# Bot-space non-disclosure rule misses the `app-instance:<id>` ARN spelling its own crate admits

_Filed: 2026-12-26T00:02:20Z_
_Operation: DescribeAppInstanceBot | Class: error-response_

> _Note: this issue was identified against the code base at commit `d9b0249c129d9c95a3c7ee2f90cf57056ba6febd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states ONE rule for a call addressed by an `AppInstanceBotArn`: every ARN spelled in an app instance's bot space earns the permanent `ForbiddenException` (403) with the fixed sentence, so a caller learns nothing about which bots exist. That rule is gated by `crate::state::addresses_app_instance_bot`, which hand-rolls the ARN parse as `arn.splitn(6, ':').nth(5)` followed by `split('/')` and therefore only recognises the `app-instance/<id>/bot/<id>` spelling.

The sibling predicate in the SAME module, `crate::state::names_identity_resource`, resolves the identical question through `service_common::arn::resource_type` / `resource_id_of_type`, which end the resource type at `/` OR `:` — and its doc explicitly says BOTH id-separator forms are this service's space, naming `app-instance:<id>` by hand. For `arn:aws:chime:us-east-1:000000000000:app-instance:AAA/bot/BBB` the two disagree:

* `names_identity_resource` strips `app-instance:` and gets `AAA/bot/BBB`, whose tokens match the `[_, USER_SEGMENT | BOT_SEGMENT, ..]` arm — the ARN IS in the bot space.
* `addresses_app_instance_bot` splits the raw resource field on `/` and gets `["app-instance:AAA", "bot", "BBB"]`, whose first token is not `app-instance` — so it answers false.

Because `unresolved_bot_decision` consults only the second predicate, such an ARN falls through to the shared absence verdict instead of the permanent refusal: `DescribeAppInstanceBot` answers `404 NotFoundException` carrying `Code: NotFound` and the message `AppInstanceBot <arn> does not exist`, echoing the caller's ARN — exactly the disclosure the rule exists to prevent, and a different status/shape from the 403 the `/` spelling of the same bot space earns. `UpdateAppInstanceBot` and `DeleteAppInstanceBot` read the same decision and answer `400 BadRequestException` instead of 403 for the same input. The ARN is reachable: `AppInstanceBotArn`'s modelled pattern only forbids the resource field from STARTING with `/`.

## Evidence

The rule, stated in the crate (src/state/unresolved_arn.rs:291-294 on `unresolved_bot_decision`):
```
/// It covers the bot's SPACE and nothing beyond it ([`super::addresses_app_instance_bot`]):
/// an ARN handed to one of these operations that names no bot at all — an app instance's own
/// ARN, an `AppInstanceUser`, another member's or another service's resource — withholds
/// nothing about any bot, so it stays the ABSENCE the shared rule above decides
```
and src/state.rs:1049-1052 on `addresses_app_instance_bot`:
```
/// this one holds for
/// every path spelled in that bot's space, an id-less `…/bot`, a path running deeper than a
/// bot and an id of any shape alike, because a caller addressing any of them is addressing
/// a bot of that app instance and this service mints no other resource there.
```

The code under that doc — src/state.rs:1055-1064:
```
pub fn addresses_app_instance_bot(arn: &str) -> bool {
    let Some(resource) = arn.splitn(6, ':').nth(5) else {
        return false;
    };
    let tokens: Vec<&str> = resource.split('/').collect();
    matches!(
        tokens.as_slice(),
        [APP_INSTANCE_RESOURCE_TYPE, id, BOT_SEGMENT, ..] if !id.is_empty()
    )
}
```

The other side of the inconsistency — src/state.rs:956-960, the doc of `names_identity_resource`:
```
/// The question is about the resource TYPE and the child SEGMENT the ARN names, never about
/// what the path carries BELOW them: which store can resolve an ARN is settled by whose
/// resource space its path is spelled in, so EVERY spelling of this service's own space is
/// this store's to resolve — the two id-separator forms (`app-instance/<id>`,
/// `app-instance:<id>`), …
```
and its implementation, src/state.rs:967-991, which reaches both forms because the shared parse ends the type at either separator (services/common/src/arn.rs:70-79):
```
    /// The resource TYPE the resource field names: the token before its first `/` or
    /// `:` (`custom-model` of `custom-model/imported/abc123def456`, `execution` of
    /// `execution:machine:run`). The whole resource field when it carries neither.
    pub fn resource_type(&self) -> &'a str {
        self.resource
            .split(['/', ':'])
            .next()
            .unwrap_or(self.resource)
    }
```
and services/common/src/arn.rs:336-339:
```
pub fn resource_id_of_type<'a>(value: &'a str, resource_type: &str) -> Option<&'a str> {
    let rest = resource(value)?.strip_prefix(resource_type)?;
    rest.strip_prefix('/').or_else(|| rest.strip_prefix(':'))
}
```

The handler that reads the decision — src/ops/describe_app_instance_bot.rs:199-205:
```
        let Some(record) = state.bot(&input.app_instance_bot_arn) else {
            return Err(unresolved_bot_refusal(crate::state::unresolved_bot_decision(
                &state,
                &input.app_instance_bot_arn,
            ))
            .into());
        };
```
mapping `UnresolvedClass::Absence` to `NotFoundException` with the ARN-naming message (src/ops/describe_app_instance_bot.rs:146-152, and src/state/unresolved_arn.rs:240-242: `format!("{} {arn} does not exist", addressed.shape_name())`).

Test coverage: tests/all/undisclosed_bot_arns.rs:6-13 pins the rule ("an ARN spelled in that instance's `…/bot/…` space … answered with the modelled `ForbiddenException` (HTTP 403, `Code` `Forbidden`) carrying the service's one fixed forbidden sentence, which names nothing of the request") but every ARN it exercises uses the `/` id separator — `grep -n 'app-instance:' services/service-com-amazonaws-chimesdkidentity-chimeidentityservice` matches only the doc line src/state.rs:959, so no test and no comment justifies excluding the colon spelling.

## Steps to Reproduce

1. Create an AppInstance: `POST /app-instances` with `{"Name":"inst","ClientRequestToken":"tok-1"}`; note the returned `AppInstanceArn`, e.g. `arn:aws:chime:us-east-1:000000000000:app-instance/AAA`.
2. Call `GET /app-instance-bots/{arn}` with the bot ARN written in the slash form, `arn:aws:chime:us-east-1:000000000000:app-instance/AAA/bot/BBB` (no such bot). Observe `403 ForbiddenException`, `Code: Forbidden`, message `You are not allowed to make this request.` — nothing of the request echoed.
3. Call `GET /app-instance-bots/{arn}` with the SAME bot written in the colon id form the crate documents as its own space, `arn:aws:chime:us-east-1:000000000000:app-instance:AAA/bot/BBB`.
4. Observe `404 NotFoundException`, `Code: NotFound`, message `AppInstanceBot arn:aws:chime:us-east-1:000000000000:app-instance:AAA/bot/BBB does not exist` — a different status, a different shape, and the caller's ARN echoed back, for an ARN `crate::state::names_identity_resource` classifies in the very bot space whose calls are documented to disclose nothing.
5. Repeat with `PUT /app-instance-bots/{colon-form arn}` and `DELETE /app-instance-bots/{colon-form arn}`: both answer `400 BadRequestException` / `NotFound` instead of the 403 the slash form earns.
