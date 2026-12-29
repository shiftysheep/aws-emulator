Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: b64eb857f3add94da77a24e37b520b8d69cc9946

# The tagging suite's "every OTHER empty-output operation" census names six of this service's seven empty-output operations

_Filed: 2026-12-28T18:15:42Z_
_Operation: UpdateDataIntegrationAssociation | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b64eb857f3add94da77a24e37b520b8d69cc9946`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/resource_tags.rs` is this crate's written statement of why the two tagging mutations answer 204 while the rest of the service answers the protocol default: the suite's header says the no-content status "belongs to the tagging mutations and is not a blanket rule about an empty output", and the test `the_no_content_status_is_the_tagings_surfaces_own` states that claim as a census — "Every OTHER operation of this service whose output carries no members" — followed by a parenthetical model query naming exactly six operations (`UpdateApplication`, `UpdateEventIntegration`, `UpdateDataIntegration`, `DeleteApplication`, `DeleteEventIntegration`, `DeleteDataIntegration`).

This service has SEVEN operations whose output carries no members. The seventh is `UpdateDataIntegrationAssociation`: `smithy_query(query="operation", operation="UpdateDataIntegrationAssociation")` reports `"output": {}` with `"code": 200`, and OPERATIONS.md lists it as `**Output:** (no members)`. It is neither in the parenthetical census nor in the suite's row table, so the claim "Every OTHER operation …" is stated over a set that is one operation short, and the very proposition the test exists to establish — that 204 is not a blanket rule about an empty output — is left unexercised for one of the operations it generalises over.

The omitted handler does declare the default status (`const SUCCESS_STATUS: u16 = 200u16;`), so the census is wrong about its own scope rather than about the emulator's behaviour. Correcting the census (or adding the missing row) changes no response and no existing assertion.

## Evidence

The claim, as the suite's header states it (services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/resource_tags.rs:25-29):
```
//! The success STATUS of the two tagging mutations is part of that rule: both declare an
//! output with no members and AWS answers them with 204 No Content, so every successful
//! `TagResource` and `UntagResource` answers 204 and nothing to parse, whatever resource
//! type the ARN names and whatever the tag set or the key list is — while the other
//! empty-output operations of this service keep the default success status.
```

The census inside the test that is supposed to span them (tests/all/resource_tags.rs:1122-1127):
```
    // Every OTHER operation of this service whose output carries no members
    // (`smithy_query(query="operation", operation="UpdateApplication,
    // UpdateEventIntegration,UpdateDataIntegration,DeleteApplication,
    // DeleteEventIntegration,DeleteDataIntegration")`: each `output` is empty) answers the
    // default success status, so the no-content status belongs to the tagging mutations
    // and is not a blanket rule about an empty output.
```

The row table that follows holds exactly those six and no seventh (tests/all/resource_tags.rs:1134-1171): `"UpdateApplication"`, `"UpdateEventIntegration"`, `"UpdateDataIntegration"`, `"DeleteApplication"`, `"DeleteEventIntegration"`, `"DeleteDataIntegration"`.

The seventh empty-output operation the census omits — model (`smithy_query(query="operation", operation="UpdateDataIntegrationAssociation")`): `"output": {}`, `"http": {"method": "PATCH", "uri": "/dataIntegrations/{DataIntegrationIdentifier}/associations/{DataIntegrationAssociationIdentifier}", "code": 200}`; OPERATIONS.md:183: "- **Output:** (no members)".

The omitted operation's handler, which answers exactly the status the census asserts for the other six (src/ops/update_data_integration_association.rs:147):
```
    const SUCCESS_STATUS: u16 = 200u16;
```
and returns an empty success body (src/ops/update_data_integration_association.rs:252): `Ok(UpdateDataIntegrationAssociationOutput {})`.

Test coverage: the status assertion loop (tests/all/resource_tags.rs:1173-1180) compares each row against `DEFAULT_SUCCESS_STATUS` (tests/all/resource_tags.rs:64: `const DEFAULT_SUCCESS_STATUS: u16 = 200;`); `UpdateDataIntegrationAssociation` appears in no row of that loop, and the crate's own association suites (`tests/all/data_integration_associations.rs`, `tests/all/update_clock.rs`) assert its body and clock, not its status against the tagging surface's.

## Steps to Reproduce

1. Open services/service-com-amazonaws-appintegrations-amazonappintegrationservice/tests/all/resource_tags.rs and read lines 1122-1127: the test claims to cover "Every OTHER operation of this service whose output carries no members" and names six operations.
2. Read the row table at lines 1134-1171: exactly those six operations are driven.
3. Run `smithy_query(query="operation", operation="UpdateDataIntegrationAssociation")` (or read OPERATIONS.md:183): its output has no members and its success code is 200, so it belongs to the set the census claims to span.
4. Grep tests/all/resource_tags.rs for `UpdateDataIntegrationAssociation` or `associations` — the operation appears in no row, so the "every other empty-output operation" claim is asserted over six of seven.
