Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 1de6b5de5af2315fb6b30878f96aba218db6c46c

# The handler's own doc claims the authorization denial is the only unmodelled answer, but the handler itself answers an unmodelled ValidationException for the over-budget batch

_Filed: 2026-12-24T15:40:34Z_
_Operation: PutAuditEvents | Class: error-response_

> _Note: this issue was identified against the code base at commit `1de6b5de5af2315fb6b30878f96aba218db6c46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `PutAuditEvents` handler module documentation states a rule about this operation's answer set: every refusal travels as a shape this service's model declares, and the identity-based denial taken by the gate in front of the operation is the ONLY answer that does not. The code under that doc breaks the rule it states: the same file's `handle` body answers a request whose summed `eventData` is past the per-request budget with `crate::scaffolded::Scaffolded::validation(..)`, i.e. HTTP 400 `ValidationException` — a shape this service's model declares nowhere, as this crate's own `service.rs` says in so many words. So there are TWO answers of this operation that do not travel as a modelled shape, not one, and the inline comment directly above the over-budget return says exactly that while the module doc 780 lines above it denies it.

The consequence a reader is misled about is concrete and spelled out in the crate itself: a client generated from this model has no handler for `ValidationException` at all. A maintainer who trusts the module doc's "the only answer here that does not" would conclude that any client branching on this operation's modelled error set plus the gate's `AccessDeniedException` covers every answer, when a third, unmodelled code (`ValidationException`/400) is reachable from the handler on an input the model admits (a batch of <=100 events whose `eventData` sums past the budget — exactly the input the crate's own `the_payload_budget_is_charged_once_per_request` test drives).

The defect is the contradiction between the stated rule and the code beneath it; the behaviour is pinned by an existing test with a stated reason, so the rule as written in the operation's summary doc is the side that is wrong about what this handler answers.

## Evidence

Side 1 — the rule the operation's own doc states, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:35-39:
```
//! — are worded alike and neither tells the caller which of them the registry decided. A
//! refusal this service's model declares a
//! shape for travels as that shape, under the status the model gives it; the
//! identity-based denial the gate in front of this operation takes is the only answer here
//! that does not, and it carries neither `successful` nor `failed`.
```

Side 2 — the code under it that breaks the rule, same file, put_audit_events.rs:801-805 and 813-823:
```
        // which part. The model declares no error for a request outside a bound it does
        // not express as a constraint, so the refusal is the one this service states for
        // every such request (`ValidationException`, 400): the request has to be split
        // before it can be served, which is a fault in the request and not in the channel
        // or in the caller's grants.
```
```
        if charged > MAX_REQUEST_EVENT_DATA_BYTES {
            record_access(
                ctx,
                &input.channel_arn,
                VALIDATION_EXCEPTION_CODE,
                OVER_BUDGET_DETAIL,
            );
            return Err(crate::scaffolded::Scaffolded::validation(
                over_budget_message(charged),
            ));
        }
```

Side 3 — this crate confirming that code is NOT a modelled shape, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/service.rs:210-211:
```
        // `ValidationException` is not modelled anywhere in this service, so a
        // generated client has no handler for it at all.
```
and the model agrees: `smithy_query(query="digest")` lists this service's whole error set as `ChannelInsufficientPermission, ChannelNotFound, ChannelUnsupportedSchema, DuplicatedAuditEventId, InvalidChannelARN, UnsupportedOperationException` — no `ValidationException`.

Test coverage of the behaviour (which stays unchanged): services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/put_audit_events.rs:690-807 `the_payload_budget_is_charged_once_per_request` asserts `reply.status == 400` and `reply.error_code() == "ValidationException"` for every over-budget row — so the second unmodelled answer is real, reachable and pinned, and only the module doc's "only answer" claim is unsupported.

## Steps to Reproduce

1. Read services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/ops/put_audit_events.rs:35-39 and note the stated rule: the gate's identity-based denial is "the only answer here" that does not travel as a shape this service's model declares.
2. Read the same file at lines 801-823 and note the handler returning `crate::scaffolded::Scaffolded::validation(over_budget_message(charged))` for a batch whose summed `eventData` exceeds `MAX_REQUEST_EVENT_DATA_BYTES`.
3. Read src/scaffolded.rs:382-402: `Scaffolded::ValidationException` renders `shape_name() == "ValidationException"` at `http_status() == 400`.
4. Read src/service.rs:210-211, which states that `ValidationException` is not modelled anywhere in this service, and confirm with `smithy_query(query="digest")` that the service's error set contains only the six modelled shapes.
5. Conclude that the handler answers a second unmodelled error code, contradicting the "only answer here that does not" rule its own module doc states; `tests/all/put_audit_events.rs:690-807` pins that answer, so the doc is the side that misdescribes the handler.
