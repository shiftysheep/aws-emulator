Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: ee653226e85e2b1d9fd17b8b7c9ab2f289286066

# The unresolved-ARN rule's header counts "Two entry points" while the list under it, and the suite below it, name three

_Filed: 2026-12-31T17:37:30Z_
_Operation: UpdateAppInstanceUser | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ee653226e85e2b1d9fd17b8b7c9ab2f289286066`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/unresolved_arn.rs` is the crate's single statement of how an ARN it holds no live resource under is refused, and its module header is the census a reader of any of the ~18 handlers that resolve through it is pointed at. That census miscounts the very thing it is enumerating: it says "Two entry points carry that verdict to a handler, and which one a handler reads follows from the shapes its own model declares", and then lists THREE bullets, each naming a distinct entry point — `unresolved_arn_refusal`/`unresolved_refusal`, `unresolved_user_arn_refusal`/`unresolved_user_refusal`, and `unresolved_bot_decision`.

The omitted one is the user-addressed entry point, which is the one the nine handlers addressed by an `AppInstanceUserArn` read — `UpdateAppInstanceUser` among them, which calls `crate::state::unresolved_user_refusal` at update_app_instance_user.rs:178. The module's own test suite, in the same file, already counts three ("the two-shape `UnresolvedRefusal` … the `UnresolvedDecision` for the bot-addressed handlers … and the user-addressed handlers' own refusal"), so the header contradicts both the list directly beneath it and the suite that pins the rule.

A stale census in the one module every refusal of this service is routed through is what lets the next reader add or move a handler against a count that no longer describes the rule — the same class of defect as the already-fixed `unresolved_arn_decision` caller census in this file.

## Evidence

The header's count and the three entries it introduces — services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs:46-61:
```
//! vocabulary of CAUSES ([`UnresolvedClass`]) and not in any one operation's error enum. Two
//! entry points carry that verdict to a handler, and which one a handler reads follows from
//! the shapes its own model declares:
//!
//! * [`unresolved_arn_refusal`] — and [`unresolved_refusal`], the same answer for a handler
//!   that has ALREADY read [`super::UnresolvedArn`] off the store — answers in the two-shape
//!   [`UnresolvedRefusal`], …
//! * [`unresolved_user_arn_refusal`] — and [`unresolved_user_refusal`], the same answer for a
//!   handler that has already read the class off the store — answers in that same two-shape
//!   enum for the handlers addressed BY an `AppInstanceUserArn`, …
//! * [`unresolved_bot_decision`] answers in [`UnresolvedDecision`] — the class, the `Code`
//!   and the sentence, with no shape chosen yet — …
```

The same file's test suite counts three — unresolved_arn.rs:404-409:
```
    //! The RULE pinned here: whichever entry point a handler reads — the two-shape
    //! [`UnresolvedRefusal`] for the handlers whose model declares one absence shape, the
    //! [`UnresolvedDecision`] for the bot-addressed handlers, which do not agree on theirs,
    //! and the user-addressed handlers' own refusal — the CLASS, the `Code` and the sentence
    //! are the one rule's for that ARN, and the entry point adds only the shape (or leaves it
    //! unchosen) and the identity spaces' permanent-refusal override.
```

And all three are published side by side — unresolved_arn.rs:279-284, 353-362, 371-383 define `unresolved_arn_refusal`, `unresolved_bot_decision` and `unresolved_user_arn_refusal`/`unresolved_user_refusal` as `pub`.

The handler this is attributed to reads the uncounted one — src/ops/update_app_instance_user.rs:172-181:
```
        // … The decision itself is the crate's ONE unresolved-ARN
        // rule for the ARNs of this service's identities
        // ([`crate::state::unresolved_user_refusal`]); …
        let unresolved = crate::state::unresolved_user_refusal(
            state.unresolved_arn(&input.app_instance_user_arn),
            &input.app_instance_user_arn,
        );
```

Note the file states a correct count elsewhere for a narrower claim — unresolved_arn.rs:290 ("it is the step the two entry points a handler reads are built from", of `unresolved_arn_decision`, which only `unresolved_arn_refusal` and `unresolved_bot_decision` are built from) — so the header's "Two" is not a shorthand the file uses consistently.

## Steps to Reproduce

1. Open services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/state/unresolved_arn.rs and read lines 46-71: the sentence says "Two entry points carry that verdict to a handler" and three bulleted entry points follow.
2. Count the `pub` entry points the bullets name: `unresolved_arn_refusal` (line 279) / `unresolved_refusal` (line 392), `unresolved_user_arn_refusal` (line 371) / `unresolved_user_refusal` (line 381), `unresolved_bot_decision` (line 353) — three entry points, five functions, not two.
3. Read the same file's test-module header at lines 402-409: it enumerates three ("the two-shape `UnresolvedRefusal` …, the `UnresolvedDecision` for the bot-addressed handlers …, and the user-addressed handlers' own refusal"), contradicting the header above it.
4. Confirm the uncounted entry point has real readers: `grep -n 'unresolved_user_refusal\|unresolved_user_arn_refusal' src/ops/` matches update_app_instance_user.rs:178, put_app_instance_user_expiration_settings.rs:172, describe_app_instance_user.rs:157, delete_app_instance_user.rs:209, list_app_instance_user_endpoints.rs:166, describe_app_instance_user_endpoint.rs:166, update_app_instance_user_endpoint.rs:177, deregister_app_instance_user_endpoint.rs:184 and register_app_instance_user_endpoint.rs:259.
