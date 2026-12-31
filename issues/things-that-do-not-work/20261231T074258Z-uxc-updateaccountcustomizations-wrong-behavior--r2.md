Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.uxc#AWSAccountUXSetting
Issue-Commit: f089a4cd177b2f0457c57a615fa1e91ea28be65f

# A scalar body member carried as JSON `null` (`accountColor`) is refused as an unreadable body, contradicting the front door's own stated premise that a `null` member reads as unset

_Filed: 2026-12-31T07:42:58Z_
_Operation: UpdateAccountCustomizations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f089a4cd177b2f0457c57a615fa1e91ea28be65f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The front door of this crate is built on an explicitly stated premise: that the codec reads a member carried as JSON `null` and an omitted member into the SAME typed value, so the only thing left to recover is WHICH members were sent as `null`. That premise holds for the two list members (`visibleServices`, `visibleRegions`) and is false for the scalar member (`accountColor`): the codec this crate calls errors on a `null` where a string/enum is modelled, so `{"accountColor": null}` never becomes an input at all and the front door classifies the whole request as a body it could not read — HTTP 400 `BadRequestException`, nothing persisted.

The result is an asymmetry inside one operation that the crate's own comment says cannot exist: `{"visibleServices": null}` is SERVED (200, the documented reset), while `{"accountColor": null}` is REFUSED (400), and `{"accountColor": null, "visibleServices": null}` — one body resetting everything with `null`, the form the comment says a Smithy client sends for "unset" — is refused in its entirety, so not even the list reset the same body asks for takes effect.

Two further consequences inside the crate: (1) `members_sent_as_null` deliberately collects EVERY top-level body member carried as `null`, `accountColor` included, but an `accountColor: null` request is refused before any handler runs, so that half of the collection can never be observed; (2) nothing in `tests/all` sends `accountColor: null`, so the divergence between the stated premise and the codec is unasserted anywhere.

## Evidence

Premise, stated twice in this crate's front door:
- services/service-com-amazonaws-uxc-awsaccountuxsetting/src/service.rs:103-105 — "The typed input a handler is handed cannot: the codec reads an absent member and a `null` one into the same `Option::None` / empty collection, so the distinction is gone by the time `handle` runs."
- src/service.rs:313-316 — "The typed boundary cannot tell them apart: the codec reads a `null` member and an omitted one into the same value (`None` for a scalar, an empty collection for a list), by design — that is what makes a Smithy client's `null` mean 'unset' on every protocol."

What the codec this crate calls actually does (cited, not edited):
- vendor/smithy-schema-server/src/json.rs:984-991 — `fn read_string(...) { match self.next_token()? { Token::ValueString { value, .. } => unescape(value), t => Err(SerdeError::custom(format!("expected string, got {}", TokenKind::from(&t)))) } }` — ONLY `ValueString` is accepted; `TokenKind::ValueNull` renders as "null" (json.rs:726). `accountColor` is an enum, i.e. a string on the wire (OPERATIONS.md:46).
- vendor/smithy-schema-server/src/json.rs:837-840 — `read_list` does the opposite: `if self.peek_kind()? == TokenKind::ValueNull { self.next_token()?; return Ok(()); }` — which is why the premise holds for the two LIST members and not for the scalar one.

Where the refusal is produced:
- src/service.rs:464-476 (`read_request`) — a codec failure whose request reads cleanly without a body becomes `RequestReading::UnreadableBody(failure)`; src/service.rs:625-627 then calls `front_door_rejection`, which answers with `BAD_REQUEST_EXCEPTION` / `INVALID_REQUEST_BODY` (src/service.rs:666-675). src/service.rs:70-73 states the rule: a body "whose JSON type is not the type the model gives it never become an input at all ... so they all earn the same `BadRequestException` answer".

That the identical code path is reached for a `null` enum value is pinned for its sibling token type: tests/all/unreadable_body_refusal.rs:61 — ("a number where the enum is modelled", json!({"accountColor": 7})) — asserts HTTP 400 `BadRequestException` and that nothing is written. `read_string` (json.rs:985-991) makes no distinction between `ValueNumber` and `ValueNull`.

The served side of the same request form, for comparison: tests/all/list_setting_reset.rs:343-356 — `json!({"visibleServices": null, "visibleRegions": null})` answers 200 and the members go absent; src/ops/update_account_customizations.rs:220-221 reads the reset through `crate::service::sent_as_null(ctx, VISIBLE_SERVICES/VISIBLE_REGIONS)`.

Coverage: `grep -n 'accountColor\s*:\s*null' services/service-com-amazonaws-uxc-awsaccountuxsetting/tests` → no matches; every nulled-member row in tests/all/list_setting_reset.rs, tests/all/shared_front_door_readings.rs:437-442 and tests/all/identity_authorization.rs:547 nulls only the two list members (shared_front_door_readings.rs:442 carries `"accountColor":"orange"` with a VALUE beside the nulled lists).

## Steps to Reproduce

1. Boot the emulator with the uxc service mounted.
2. PATCH /v1/account-customizations with {"accountColor": "teal", "visibleServices": ["s3"]} — 200, the record is stored.
3. PATCH /v1/account-customizations with {"visibleServices": null} — 200: a JSON `null` on a LIST member is read as 'unset' and resets the setting (src/service.rs:313-316's premise holds here).
4. PATCH /v1/account-customizations with {"accountColor": null} — HTTP 400 with x-amzn-errortype/__type `BadRequestException` and message "Invalid request body": the same JSON `null` on the SCALAR member is not read as 'unset' but as a body the service cannot read (vendor/smithy-schema-server/src/json.rs:984-991 → src/service.rs:464-476 → 666-675).
5. PATCH /v1/account-customizations with {"accountColor": null, "visibleServices": null} — refused 400 as well, so the list reset the same body asks for does not take effect either; GET /v1/account-customizations shows the record from step 2 unchanged.
6. Compare with tests/all/unreadable_body_refusal.rs:61 ({"accountColor": 7}), which pins that 400 answer for the sibling token type, and with src/service.rs:103-105, which states the opposite reading for a `null` member.
