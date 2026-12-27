Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.codestarnotifications#CodeStarNotifications_20191015
Issue-Commit: 0228b1da102430cf85c85d2758b14e496b64a690

# The TagKeysRefusal -> modelled-error mapping is hand-rolled three times and two copies discard the refusal's own text, while crate::state::TagKeysRefusal::into_message has no caller

_Filed: 2026-12-13T05:19:59Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0228b1da102430cf85c85d2758b14e496b64a690`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every path of this crate that takes tag keys from a caller (`CreateNotificationRule$Tags`, `TagResource$Tags`, `UntagResource$TagKeys`) funnels the two refusal conditions through the one shared helper `crate::state::tag_keys_refusal`, which returns a `TagKeysRefusal` carrying BOTH the error class and the refusal text. Each of the three handlers then re-implements the same two-arm branch (`OverLimit` -> `LimitExceededException`, `ReservedKey` -> `ValidationException`) in its own file, so the rule the state module declares once exists in three copies that can drift.

The copies have already drifted in one respect: `CreateNotificationRule` answers `OverLimit` with the text the refusal CARRIES, while `TagResource` and `UntagResource` throw that text away (`OverLimit(_)`) and re-derive it by calling `crate::state::over_tag_limit()` a second time. The two spellings agree today only because `tag_keys_refusal` happens to construct `OverLimit` with exactly `over_tag_limit()`; a future bound-text change that flows through the refusal value (for example one that names the submitted count) would reach the create path and silently not reach the two tagging paths.

The crate already owns the accessor that would make the text one-sourced on all three paths - `TagKeysRefusal::into_message`, documented as "The refusal text, which the handler puts in the modelled error of its own class" - and NO handler calls it (a crate-wide grep for `into_message` matches only its own definition). This is the "one path has the helper, the others hand-roll it" shape: the class branch stays in each handler (the error enums are per-operation generated types), but the TEXT can come from the refusal in all three, which leaves every response byte and every existing test unchanged.

## Evidence

The shared source of both facts - `services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/src/state.rs:1316-1339`:
```
/// Why a caller-supplied set of tag keys is refused — which carries, besides the text,
/// the error CLASS the condition belongs to, because the two conditions a submitted set
/// of keys can break are two different modelled errors.
...
pub enum TagKeysRefusal {
    OverLimit(String),
    ReservedKey(String),
}

impl TagKeysRefusal {
    /// The refusal text, which the handler puts in the modelled error of its own class.
    pub fn into_message(self) -> String {
        match self {
            Self::OverLimit(message) | Self::ReservedKey(message) => message,
        }
    }
}
```
That accessor has no caller: grep for `into_message` across the crate returns exactly one hit, `src/state.rs:1334` (its definition).

Copy 1, which USES the carried text - `src/ops/create_notification_rule.rs:170-178`:
```
fn refused_tags(refusal: crate::state::TagKeysRefusal) -> CreateNotificationRuleError {
    match refusal {
        // "Limits apply to accounts, notification rules, notifications, resources, and
        // targets" — the per-rule tag bound is one of them, and the text it carries is
        // [`crate::state::over_tag_limit`], the one text for that bound.
        crate::state::TagKeysRefusal::OverLimit(message) => over_limit(message),
        crate::state::TagKeysRefusal::ReservedKey(message) => invalid(message),
    }
}
```

Copy 2, which DISCARDS it and re-derives the text - `src/ops/tag_resource.rs:146-151` with its `over_tag_limit` at `src/ops/tag_resource.rs:135-140`:
```
fn refused_tags(refusal: crate::state::TagKeysRefusal) -> TagResourceError {
    match refusal {
        crate::state::TagKeysRefusal::OverLimit(_) => over_tag_limit(),
        crate::state::TagKeysRefusal::ReservedKey(message) => invalid(message),
    }
}
```
```
fn over_tag_limit() -> TagResourceError {
    TagResourceErrorModeled::LimitExceededException(LimitExceededException {
        message: Some(crate::state::over_tag_limit()),
    })
    .into()
}
```

Copy 3, identical to copy 2 - `src/ops/untag_resource.rs:147-152`:
```
fn refused_tag_keys(refusal: crate::state::TagKeysRefusal) -> UntagResourceError {
    match refusal {
        crate::state::TagKeysRefusal::OverLimit(_) => over_tag_limit(),
        crate::state::TagKeysRefusal::ReservedKey(message) => invalid(message),
    }
}
```

The rule the three copies are meant to keep is stated in each of them, e.g. `src/ops/tag_resource.rs:142-145`: "The modelled error a refused tag map is answered with: the class comes from the condition the map broke, as [`crate::state::tag_keys_refusal`] names it, so this path answers each condition with the same error code as every other path that takes tag keys from a caller."

Test coverage that pins the current responses on all three paths (so a one-sourced text must leave them byte-identical): `tests/all/tag_resource.rs:508` ("the reserved-prefix test and its wording belong to the tag map, not to one..."), `tests/all/tag_resource.rs:572` ("a rule holds a bounded number of tags, so a caller cannot grow one without..."), `tests/all/tag_resource.rs:689` ("the two conditions a caller-supplied set of tag keys can break are tested in ONE..."), `tests/all/list_tags_for_resource.rs:524` ("a rule holds a bounded number of tags, so a request naming more keys than that..."), `tests/all/list_tags_for_resource.rs:748` and `tests/all/list_tags_for_resource.rs:1006`.

## Steps to Reproduce

1. Grep the crate for `into_message`: the only hit is its definition at `src/state.rs:1334`, so the documented accessor ("The refusal text, which the handler puts in the modelled error of its own class") is never used.
2. Open `src/ops/create_notification_rule.rs:170-178`, `src/ops/tag_resource.rs:146-151` and `src/ops/untag_resource.rs:147-152` side by side: the same `OverLimit`/`ReservedKey` -> error-class branch appears three times.
3. Compare the `OverLimit` arms: the create path forwards `message` from the refusal, the two tagging paths bind `_` and call `crate::state::over_tag_limit()` again, so the per-rule tag-bound text is derived from two different places for the same condition.
4. Change `crate::state::tag_keys_refusal` to build `TagKeysRefusal::OverLimit` with any text that is not exactly `over_tag_limit()` (e.g. one that names the submitted key count): `CreateNotificationRule` reports the new text, `TagResource` and `UntagResource` keep reporting the old one - the drift the three copies permit.
