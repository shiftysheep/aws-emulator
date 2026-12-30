Issue-Source: trace-sweep-divergence
Issue-Trace: aiops-list-investigation-groups-next-token-length-bound
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: aiops-list-investigation-groups-next-token-length-bound
Issue-Shape-Id: com.amazonaws.aiops#AIOps
Issue-Key: aiops|ListInvestigationGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.aiops#AIOps
Issue-Trace-Services: com.amazonaws.aiops#AIOps
Issue-Commit: 9bed58119196917d53d39273fbe5d8c50694abad

# ListInvestigationGroups rejects an unusable nextToken with the wrong ValidationException message

> _Note: this issue was identified against the code base at commit `9bed58119196917d53d39273fbe5d8c50694abad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListInvestigationGroups

## Description
Cause 1 of 1: the ValidationException message the emulator returns for a nextToken it cannot resolve is not the message AWS returns for that error class.

AWS: Smithy model (services/service-com-amazonaws-aiops-aiops/smithy-model/com-amazonaws-aiops-aiops.json) — ListInvestigationGroups.nextToken targets SensitiveStringWithLengthLimits (@sensitive, @length min 0 max 2048, bound @httpQuery "nextToken"); ListInvestigationGroups declares ValidationException (@error client, @httpError 400, single member `message`). The model says nothing about the wording of a pagination-token refusal, so for the message this is recorded behavior only: the recording shows AWS answering HTTP 400 ValidationException with the message "Pagination token exception in operation 'ListInvestigationGroups': invalid payload wrapping schema 0". Fixed text of that error class: "Pagination token exception in operation '" + <operation name> + "': invalid payload wrapping schema " + <wrapping-schema number>. Variable parts: the operation name, taken from the request being served (here ListInvestigationGroups), and the wrapping-schema number read out of the supplied token (0 when no usable wrapping schema can be read from it). The literal "0" and the operation name in the recorded line are values filling that template, not part of it. Note that AWS classifies an unusable pagination token as a token-decoding failure, NOT as an input-constraint violation on the nextToken member: the token is accepted by the @length bound and still refused by the pagination layer.

Emulator: for the same request it answers HTTP 400 ValidationException (status and error code match) but with the message "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must be a pagination token returned by a previous ListInvestigationGroups call" — the service's generic input-constraint wording, produced by decode_page_token building its refusal from crate::state::validation_message("nextToken", NEXT_TOKEN_REQUIREMENT). Replay verdict: mismatch on $.message (value_mismatch), divergence_key service=aiops|ListInvestigationGroups|status=400->400|keys=$.message; 2 steps of the fixture are affected.

Why: a client that keys off the message to tell a malformed/expired pagination token apart from a bad request parameter mis-routes this failure. SDK and console paging code that matches AWS's "Pagination token exception in operation ..." text (to drop the token and restart paging from the first page) never matches the emulator's text and instead surfaces a parameter-validation error to the user; conversely, code that parses the "N validation error(s) detected: Value at '<member>' failed to satisfy constraint" shape will report a nextToken member constraint violation that AWS never reports for this input.

Fix: the ListInvestigationGroups handler's pagination-token validation — services/service-com-amazonaws-aiops-aiops/src/ops/list_investigation_groups.rs, decode_page_token / NEXT_TOKEN_REQUIREMENT. The refusal must stop being worded through the shared input-constraint helper and instead carry the pagination-token wording, with the operation name and the wrapping-schema number filled in from the request and the token. Nothing about the status (400) or the shape (ValidationException with `message`) changes.

Traces: aiops-list-investigation-groups-next-token-length-bound#task#2 (representative) and aiops-list-investigation-groups-next-token-length-bound#task#3, both ListInvestigationGroups with a nextToken the emulator cannot resolve.

## Evidence
Fixture aiops-list-investigation-groups-next-token-length-bound, step task#2 (and task#3), operation ListInvestigationGroups.
Expected (recorded AWS): HTTP 400, ValidationException, $.message = "Pagination token exception in operation 'ListInvestigationGroups': invalid payload wrapping schema 0"
Actual (emulator):       HTTP 400, ValidationException, $.message = "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: Member must be a pagination token returned by a previous ListInvestigationGroups call"
Status and error code agree; the only diverging key is $.message.
Source of the wrong text: services/service-com-amazonaws-aiops-aiops/src/ops/list_investigation_groups.rs lines 138-139 (NEXT_TOKEN_REQUIREMENT) and 165-183 (decode_page_token -> crate::state::validation_message("nextToken", ...)).

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture aiops-list-investigation-groups-next-token-length-bound, steps task#2 and task#3 (replay_wire_corpus()).
3. Each step issues GET /investigationGroups?nextToken=<token the service never minted> against aiops.
4. Observe the response body: status 400 and code ValidationException match the recording, but $.message is the generic "1 validation error detected: Value at 'nextToken' failed to satisfy constraint: ..." instead of AWS's "Pagination token exception in operation 'ListInvestigationGroups': invalid payload wrapping schema 0".
