Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.notificationscontacts#NotificationsContacts
Issue-Commit: e8017235682d5d28e469a5be92d9ea18870ce39b

# Hand-applied @pattern violation finding is inlined in state.rs, where service_common::unapplied_patterns — already a dependency of this crate — is the declared home of that rule

_Filed: 2026-12-27T23:04:36Z_
_Operation: CreateEmailContact | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e8017235682d5d28e469a5be92d9ea18870ce39b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate recovers the modelled `@pattern`s the framework's constraint walk declares but does not apply as the model reads them with machinery it wrote itself: a `PatternViolation` type, a `pattern_violations` constructor, an `element_path` spelling, a `declared_violations` renderer into `aws_smithy_schema_server::Violation`, four per-shape finders (`email_contact_name_violations`, `email_contact_address_violations`, `tag_map_key_violations`, `tag_key_list_violations`) and three per-operation judges (`hand_applied_pattern_violations` in `create_email_contact.rs`, `tag_resource.rs`, `untag_resource.rs`).

`service_common::unapplied_patterns` is the workspace's declared home for exactly that rule, and this crate ALREADY depends on it — `src/service/validation.rs:362` calls `service_common::unapplied_patterns::stated_together` to merge the violations it hand-rolled with the walk's. The same module exposes the finding half the crate re-implements: `violations_outside_the_applied_class::<Op>(protocol, req, applied, nested)` takes precisely the predicates this crate already has (`AdmittedValues = fn(&str) -> bool` — `satisfies_email_contact_name_pattern`, `satisfies_email_contact_address_pattern`, `satisfies_tag_key_pattern` are each exactly that), walks the operation's own input schema, and reports each violation as the member's DECLARED expression with the framework's own path spelling — which is what `element_path` + `declared_violations` reproduce by hand.

So one rule has two implementations in the workspace and the copies can drift: the shared module's walk reads which members carry a declared expression off the input schema, while this crate's judges name `name`, `emailAddress`, `tags` and `tagKeys` in hand-written code that no model change touches.

Scope note for the fix: the three sites the shared walk reaches are the two top-level members (`name`, `emailAddress`) and the `tagKeys` LIST elements. The `tags` map KEY sites stay with this crate, because the shared module documents that position as out of its walk's reach ("A map KEY is not reached, because the walk captures it as a path segment rather than as a leaf of its own"). The three PREDICATES stay where they are — they are the `AdmittedValues` the shared API takes — so every verdict, every clause, every `fieldList` entry and every status is unchanged; only who walks the input and assembles the `Violation`s moves.

This is a different span from the already-fixed `createemailcontact-maintainability` issue (which was about the modelled `ValidationException` being ASSEMBLED twice, in state.rs and service/validation.rs); this one is about the violation FINDING being implemented twice, once here and once in service-common.

## Evidence

The shared module declares itself the home and forbids new inline copies — services/common/src/unapplied_patterns.rs:20-21, 39-45:
```
//! This module is that gap closed, and THE HOME for it: no member and no expression is named
//! here, because which members carry one is read off the operation's own input schema, ...
//! Two service crates still carry their own copy of this rule, written before there was
//! anywhere shared to put it
//! (`grep -rln 'fn unapplied_violations' services/*/src` lists them: today
//! `eventbridgev2` and `iotsitewise`). Those copies are to be MIGRATED onto this module;
//! ... Nothing new should inline the rule again — call this module.
```
(this crate is not among the two grandfathered copies — its finder is spelled `hand_applied_pattern_violations`, so the grep that lists them misses it)

The API that takes exactly this crate's predicates — services/common/src/unapplied_patterns.rs:1277 and :1317:
```
pub type AdmittedValues = fn(&str) -> bool;
...
pub fn violations_outside_the_applied_class<Op: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
    applied: AppliedClass,
    nested: NestedBodyShapes,
) -> Vec<(Violation, SubmittedEcho)> {
```
and services/common/src/unapplied_patterns.rs:1300-1302: "Each violation is reported as the member's DECLARED expression (`ViolationKind::Pattern`), because which expression a CLAUSE quotes stays with the service that words it".

The crate's own copy of that half — services/service-com-amazonaws-notificationscontacts-notificationscontacts/src/state.rs:272-294, :255-262, :337-352:
```
pub struct PatternViolation { path: String, pattern: &'static str }
fn pattern_violations<I>(pattern: &'static str, paths: I) -> Vec<PatternViolation>
fn element_path(member: &str, position: usize) -> String {
    ::aws_smithy_schema_server::constraints::path::join(&[...])
pub fn declared_violations(offences: &[PatternViolation]) -> Vec<::aws_smithy_schema_server::Violation>
```
and its four finders at state.rs:222 (`tag_map_key_violations`), :242 (`tag_key_list_violations`), :460 (`email_contact_name_violations`), :517 (`email_contact_address_violations`), driven by the three per-op judges at src/ops/create_email_contact.rs:142-157, src/ops/tag_resource.rs:151-155, src/ops/untag_resource.rs:134-138.

The crate already reaches into the very same shared module for the MERGE half — src/service/validation.rs:362:
```
                let violations = service_common::unapplied_patterns::stated_together(
```

Test coverage that pins today's verdicts and must stay green unchanged: tests/all/hand_applied_pattern_refusals.rs, tests/all/email_contact_name_pattern.rs, tests/all/email_contact_address_pattern.rs, tests/all/tag_key_constraints.rs, tests/all/untag_resource_tag_keys.rs, plus the unit suites in src/ops/create_email_contact.rs (`mod tests`) and src/state.rs (`mod tests`).

## Steps to Reproduce

1. Read services/common/src/unapplied_patterns.rs:20-45 — the module states it is THE HOME for applying the modelled @patterns the boundary declares but cannot apply, names the only two crates still carrying their own copy (`eventbridgev2`, `iotsitewise`), and says "Nothing new should inline the rule again — call this module".
2. Read services/common/src/unapplied_patterns.rs:1277-1331 — `AdmittedValues = fn(&str) -> bool` and `violations_outside_the_applied_class::<Op>` take exactly a per-expression predicate and return `Violation`s reported as the member's declared expression.
3. Read src/service/validation.rs:362 — this crate already calls `service_common::unapplied_patterns::stated_together`, so the module is a dependency and in Cargo.lock.
4. Read src/state.rs:255-352, :450-522 and :203-253 — the same crate re-implements the violation finding and assembly (PatternViolation, pattern_violations, element_path, declared_violations, the four `*_violations` finders) around its own predicates.
5. Read src/ops/create_email_contact.rs:142-157, src/ops/tag_resource.rs:151-155, src/ops/untag_resource.rs:134-138 — the three per-operation judges that name the members by hand instead of reading them off the input schema.
