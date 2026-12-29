Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.licensemanagerlinuxsubscriptions#LicenseManagerLinuxSubscriptions
Issue-Commit: 378f53dd2edccc37de6a77c81da1bbfb878d5829

# validation.rs states that an unworded violation class declines the WHOLE refusal, while the code under it keeps every other clause worded

_Filed: 2026-12-28T18:51:10Z_
_Operation: DeregisterSubscriptionProvider | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `378f53dd2edccc37de6a77c81da1bbfb878d5829`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/validation.rs` is the single formatter every operation's boundary refusal is worded through (`service.rs:199-208` routes `override_refusal` here, so this rule governs `DeregisterSubscriptionProvider`'s `SubscriptionProviderArn` pattern refusal and every other constrained member of this service).

Its module doc records the fallback rule for a `ViolationKind` this module has no wording for as: the whole refusal is declined with `None`, so the framework's default sentence stands for the entire response. The code implements the opposite rule, and says so in two other places in the same file: `envelope` falls back to the framework's clause for THAT ONE violation only and keeps wording every other clause itself, and `refused` answers `None` only when `envelope` found nothing at all to state (i.e. no violations), never because a class was unworded.

The three statements cannot all be the rule. The code's behaviour is the one its `envelope`/`requirement` docs describe and the one an in-file test pins; the module-level sentence is the stale side, and it is the sentence a reader (or the next editor of this file) consults first, because it sits in the file's numbered statement of "the rules it implements". Acting on it — making an unworded class return `None` for the whole refusal — would silently drop this service's tag-API taxonomy and its unanchored-`@pattern` wording for every other member of the same request.

## Evidence

Side 1 — the module doc's statement of the rule, `services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/service/validation.rs:80-82`:
```
//! A violation class this module has no wording for declines the WHOLE refusal
//! (`None`), which keeps the framework's default sentence rather than inventing one:
//! [`ViolationKind`] is `#[non_exhaustive]`, so a class can be added upstream.
```

Side 2 — the doc on the function that actually implements the fallback, `src/service/validation.rs:400-405`:
```
/// A violation of a class this module has no wording for falls back to the FRAMEWORK's
/// own clause for that one violation, so one unworded class (a `#[non_exhaustive]`
/// `ViolationKind` added upstream, say) cannot cost the rest of the refusal its wording —
/// and for a WITHHELD value it is the framework's clause for a withheld violation, so
/// such a class cannot disclose what every worded one withholds either.
/// `None` only when there is nothing to state.
```

Side 3 — the same contradiction stated a third time on `requirement`, `src/service/validation.rs:160-163`:
```
/// class whose clause the framework words differently enough that the requirement cannot
/// be read off it answers `None`, and only THAT clause falls back to the framework's own
/// sentence (see [`envelope`]); the rest of the refusal is still worded here.
```

The code, `src/service/validation.rs:426-445` — an unworded class keeps the framework's sentence for its own clause and sets `verbatim`, it does not abort the refusal:
```
        let (requirement, verbatim) = match requirement(&violation.kind) {
            Some(requirement) => (nested(&requirement, depth), None),
            None => {
                let stated = match half { ... };
                (stated.clone(), Some(stated))
            }
        };
```
and `src/service/validation.rs:604-615`, where `None` is reachable only through `envelope(violations)?` — which is `None` only when `rendered.is_empty()` (`src/service/validation.rs:490-492`):
```
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    match refusal {
        Refusal::Invalid(violations) => match tag_api_refusal(violations) {
            Some(tag_refusal) => Some(tag_refusal),
            None => Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message: envelope(violations)?,
            }),
        },
```

Test coverage: the behaviour is pinned by the in-file unit test `an_unrewarded_class_keeps_the_frameworks_own_requirement` (`src/service/validation.rs:842-843`), which asserts `envelope` returns `Some("1 validation error detected: <framework clause>")` rather than `None` for every class it drives; and `a_large_refusal_is_bounded_in_clauses_and_in_rendered_elements` (`src/service/validation.rs:1045-1046`) relies on `envelope` returning `Some` for multi-clause refusals. No test anywhere in the crate asserts the module doc's "declines the WHOLE refusal" claim — `grep -n "declines the WHOLE refusal" services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions` matches only `src/service/validation.rs:80`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-licensemanagerlinuxsubscriptions-licensemanagerlinuxsubscriptions/src/service/validation.rs and read lines 80-82 in the file's numbered statement of "The rules it implements": "A violation class this module has no wording for declines the WHOLE refusal (`None`), which keeps the framework's default sentence rather than inventing one".
2. Read lines 400-405 on `envelope` in the same file: "falls back to the FRAMEWORK's own clause for that one violation, so one unworded class ... cannot cost the rest of the refusal its wording", and lines 160-163 on `requirement`: "only THAT clause falls back to the framework's own sentence ...; the rest of the refusal is still worded here".
3. Follow the code: `refused` (lines 604-615) returns `None` only via `envelope(violations)?`, and `envelope` returns `None` only when `rendered.is_empty()` (lines 490-492) — i.e. when there was nothing to state at all, never because `requirement(&violation.kind)` answered `None` (lines 426-445 keep the framework's clause for that one violation in `verbatim`).
4. Confirm the code side is the pinned one: run the in-file test `an_unrewarded_class_keeps_the_frameworks_own_requirement` (line 843), which asserts `envelope` yields `Some("1 validation error detected: …")` for every class it drives, so no class can make the formatter decline the whole refusal.
5. Note that nothing holds the module doc's claim: `grep -n "declines the WHOLE refusal" <crate>` matches only src/service/validation.rs:80, so the two halves can keep drifting.
