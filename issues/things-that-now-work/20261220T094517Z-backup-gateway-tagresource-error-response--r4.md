Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# TagResource's `## Errors` census says the missing-resource refusal is asked only after the per-resource tag ceiling, while the handler answers it before the ceiling is ever judged

_Filed: 2026-12-20T09:45:17Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate carries a `## Errors` census that is the operation's own contract for each shape it names, and `tests/all/error_census_states_what_the_handler_answers.rs` pins that an entry has to state what THAT handler really answers the shape for.

`tag_resource.rs`'s `ResourceNotFoundException` entry states a PRECEDENCE: the refusal for an ARN the store holds no record under is "asked only once the tag rules the entry below states admit the request". The entry below enumerates three such rules — "the two tag PAIR rules and the per-resource tag ceiling (`crate::state::validate_tags`, `crate::state::merged_tags`)". So the contract tells a reader that a `TagResource` whose `Tags` would push the resource past the tag ceiling is refused with `ValidationException` before the ARN is resolved.

The handler does not do that, and says so itself. Only the PAIR rules are answered ahead of the store (`validate_tags` at :178). The ceiling lives inside `merged_tags`, which is reached through `merge_resource_tags` — and that helper's first act is `self.taggable_mut(arn, now)?`, so an ARN with no record short-circuits to `None` and the handler returns the missing-resource refusal (:226-230) before `merged_tags` is ever called. The handler's own comment two lines later admits the split: "The one tag rule left that is NOT a fact of the request: the per-resource tag ceiling, which can only be judged against the tags the resource already carries."

The same file's module header states the accurate rule — "Either way only once the tag PAIRS the request carries have been accepted" — so the file contradicts itself: the header scopes the precedence to the pair rules, the census scopes it to all three.

Consequence for a reader of the contract: for a request carrying more tags than a resource may carry AND a well-formed ARN the store holds no record under, the census predicts a 400 `ValidationException` naming the `tags` member, while the handler answers the missing-resource refusal and never mentions the ceiling. The two statements in one file cannot both be true.

## Evidence

The census entry that states the precedence — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/tag_resource.rs:72-83`:
```
//! ## Errors
//!
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found: the refusal for a well-formed `ResourceARN` of a kind this service names
//!   that the store holds no record under, asked only once the tag rules the entry below
//!   states admit the request. Answered at HTTP 400 — not the 404 the shape declares — with
//!   the `ErrorCode`
```

The entry it points at, which names the ceiling among those rules — `src/ops/tag_resource.rs:84-90`:
```
//! * `ValidationException` (HTTP 400) — the service-common validation refusal: the two tag
//!   PAIR rules and the per-resource tag ceiling ([`crate::state::validate_tags`],
//!   [`crate::state::merged_tags`]), answered with no `ErrorCode` member at all because the
//!   sentence names the offending member and value instead, and — with `ErrorCode`
//!   [`crate::state::INVALID_RESOURCE_ARN`] — a `ResourceARN` that identifies no resource of
//!   this endpoint at all: ...
```

The handler, which answers the missing resource BEFORE the ceiling — `src/ops/tag_resource.rs:221-239`:
```
        let written = state.merge_resource_tags(
            &input.resource_arn,
            &input.tags,
            ::std::time::SystemTime::now(),
        );
        let Some(merged) = written else {
            return Err(kind
                .missing()
                .refusal(TagResourceErrorModeled::ResourceNotFoundException));
        };
        // The one tag rule left that is NOT a fact of the request: the per-resource tag
        // ceiling, which can only be judged against the tags the resource already carries.
        // Nothing is written when it refuses.
        let resource_arn = merged.map_err(|message| {
            TagResourceErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(message),
            })
        })?;
```

The helper that makes the ARN lookup strictly first — `src/state.rs:3030-3041`:
```
    pub fn merge_resource_tags(
        &mut self,
        arn: &str,
        requested: &[Tag],
        now: SystemTime,
    ) -> Option<Result<String, String>> {
        let (resource_arn, tags) = self.taggable_mut(arn, now)?;
        Some(merged_tags(tags, requested).map(|merged| {
            *tags = merged;
            resource_arn
        }))
    }
```
and the ceiling itself, reachable only on the `Some(..)` branch — `src/state.rs:3530-3546`:
```
pub fn merged_tags(
    existing: &BTreeMap<String, String>,
    requested: &[Tag],
) -> Result<BTreeMap<String, String>, String> {
    validate_tags(requested)?;
    let mut merged = existing.clone();
    for tag in requested {
        merged.insert(tag.key.clone(), tag.value.clone());
    }
    if merged.len() > MAX_TAGS_PER_RESOURCE {
        return Err(crate::service::handler_constraint_violation(
```

The same file's header, stating the accurate (pairs-only) scope — `src/ops/tag_resource.rs:14-17`:
```
//! ([`crate::state::resolve_resource_arn`]). Either way only once the tag pairs the
//! request carries have been accepted: the prose-only tag rules
//! ([`crate::state::validate_tags`]) are facts of the request alone, so they are answered
//! first, as they are for every other member of this service that carries an AWS tag pair.
```

The crate's own rule for what a census entry must say — `tests/all/error_census_states_what_the_handler_answers.rs:6-10`:
```
//! The rule under test: a census entry is the operation's own contract for the shape it
//! names, so it has to state what THAT handler really answers it for — the condition, the
//! status this service answers at and the `ErrorCode` the answer carries — or state that the
//! operation never answers it.
```

Test coverage: `tests/all/tag_rules_precede_the_resource_lookup.rs` and `tests/all/aws_tag_rules_span_every_tag_pair.rs` drive the PAIR rules against a record-less ARN; a grep of `tests/all` for a case combining a tag count past `MAX_TAGS_PER_RESOURCE` with a record-less ARN returns no match, so the combination the census predicts an answer for is untested.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/tag_resource.rs:72-83` and read the `ResourceNotFoundException` entry: the refusal is "asked only once the tag rules the entry below states admit the request".
2. Read the entry it points at, `:84-90`: those rules are "the two tag PAIR rules and the per-resource tag ceiling (`crate::state::validate_tags`, `crate::state::merged_tags`)" — three rules, not two.
3. Read the handler at `:178`: only `crate::state::validate_tags(&input.tags)` (the pair rules) runs before the store is consulted.
4. Read `:221-230`: `merge_resource_tags` is called and a `None` returns the missing-resource refusal.
5. Read `src/state.rs:3036`: `merge_resource_tags` begins with `let (resource_arn, tags) = self.taggable_mut(arn, now)?;`, so for a record-less ARN `merged_tags` — the only place the ceiling is judged (`src/state.rs:3539`) — is never reached.
6. Read the handler's own comment at `:231-233`: "The one tag rule left that is NOT a fact of the request: the per-resource tag ceiling, which can only be judged against the tags the resource already carries."
7. Compare with the same file's header at `:14-17`, which scopes the precedence to "the tag pairs" only: the census and the header state two different rules for one handler.
