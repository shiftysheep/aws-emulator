Issue-Source: trace-sweep-divergence
Issue-Trace: textract-blueprint-create-read-list-delete
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: textract-blueprint-create-read-list-delete
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract|ListBlueprints|2xx->2xx|$.Blueprints[*]
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: d2277af30b5f7b113989212d65a69978ce6f4700

# ListBlueprints reports an account blueprint AWS excluded from the listing

> _Note: this issue was identified against the code base at commit `d2277af30b5f7b113989212d65a69978ce6f4700`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBlueprints

## Description
Cause 1 of 1: ListBlueprints answers the fixture's listing step with one ACCOUNT-owned BlueprintSummary where the recorded AWS response carried an empty `Blueprints` list, so the listing reports a blueprint that is out of scope for that request.

AWS: recorded behavior only for the scoping rule — the recording shows HTTP 200 with `Blueprints` empty (and no `NextToken`) for this request, i.e. no blueprint was in scope. Smithy (services/service-com-amazonaws-textract-textract/smithy-model/com-amazonaws-textract-textract.json) states what the scope is built from: `ListBlueprintsRequest` carries three independent narrowing members — `BlueprintArn` (len 1..128, pattern `^arn:aws(...):textract:...:blueprint/(public-[a-zA-Z0-9-_]{1,30}|[a-zA-Z0-9-]{12,36})$`), `ProjectFilter` (required `ProjectArn`) and `ResourceOwner` (enum `ACCOUNT | SERVICE`, documented as "A filter that limits the results to blueprints owned by your account or to blueprints provided by Amazon Textract") — and `ListBlueprintsResponse$Blueprints` is required, so an out-of-scope listing is a 200 with an EMPTY list, never a 200 that includes the caller's own blueprint. ListBlueprints models no error for this case, so the correct answer is the empty 200, not a `ResourceNotFoundException` and not a populated list.

Emulator: the same step answers HTTP 200 but with one entry at `$.Blueprints[0]`, an ACCOUNT-owned summary of the blueprint created earlier in the same fixture (`BlueprintArn` .../blueprint/<id>, `BlueprintName` <the created name>, `ResourceOwner` "ACCOUNT", `CreationTime` == `LastModifiedTime`). The entry's shape is well-formed; what diverges is that it is present at all. Hypothesis: the request's narrowing is not reaching the selection — in `listed_blueprints` the owner decision is `wants_account = resource_owner != Some("SERVICE")` and `wants_service` is only true for an explicit `SERVICE` (or a public `BlueprintArn`), so an owner filter that never arrives in `input.resource_owner` (or a project/ARN filter that is not applied) collapses to "every ACCOUNT record this store holds" and yields exactly the one extra summary seen here. Only values that identify resources (ARN, name, ids, timestamps) differ per run; the extra-entry behavior does not.

Why: a client that lists blueprints under a narrowing filter — to show only Amazon Textract's published catalogue, only the blueprints a project is associated with, or only one ARN — is handed its own unrelated blueprint instead. Callers that drive a UI, pick a blueprint for a document insights job, or assert "this scope is empty" as a precondition all act on a resource AWS said was not in scope; a create/delete reconciliation loop sees a blueprint it did not expect to be listed and can re-delete or skip a create.

Fix: the ListBlueprints handler and the listing-selection it calls — the handler must carry every request filter through to the selection, and the selection must admit a record only when EVERY supplied filter admits it, returning a 200 with an empty `Blueprints` list when none does. Nothing else in the response (status, pagination token, summary shape) diverges.

Traces: textract-blueprint-create-read-list-delete#task#3 (expected 200 with `Blueprints: []`, got 200 with one ACCOUNT summary at `$.Blueprints[0]`). Three other textract/s3 divergences in this replay are already owned by open issues (s3 GetObject custom_path naming, s3 DeleteBucket 409 on an emptied bucket, textract AnalyzeDocument glyph misrecognition) and are not part of this one.

## Evidence
Fixture textract-blueprint-create-read-list-delete, step task#3, operation ListBlueprints (service textract), verdict mismatch.
Expected: HTTP 200, body with an empty `Blueprints` list (no element at `$.Blueprints[0]`).
Actual:   HTTP 200, `$.Blueprints[0]` present — extra entry: {"BlueprintArn": "arn:aws:textract:us-west-2:000000000000:blueprint/8e800a73baf5ff953d42374168919fc2", "BlueprintName": "sim2real-probe-textract-bp-e68d385c", "ResourceOwner": "ACCOUNT", "CreationTime": 1798138923.022, "LastModifiedTime": 1798138923.022}.
Replay divergence_key: service=textract|ListBlueprints|status=200->200|keys=$.Blueprints[0]
The ARN, name and timestamps above are this run's values and are not requirements; the requirement is that no entry is reported for a request AWS answered with an empty list.
Model references: ListBlueprintsRequest$ResourceOwner ("A filter that limits the results to blueprints owned by your account or to blueprints provided by Amazon Textract", enum ACCOUNT|SERVICE); ListBlueprintsRequest$ProjectFilter; ListBlueprintsRequest$BlueprintArn; ListBlueprintsResponse$Blueprints (required).
Code read while diagnosing: services/service-com-amazonaws-textract-textract/src/ops/list_blueprints.rs lines 195-250 (filters passed to the selection) and services/service-com-amazonaws-textract-textract/src/state/intelligence.rs lines 1326-1369 (`listed_blueprints`, the wants_account/wants_service selection).

## Steps to Reproduce
1. Replay fixture `textract-blueprint-create-read-list-delete` against the emulator (replay_wire_corpus).
2. Let the fixture create its blueprint, then observe step `task#3` (ListBlueprints).
3. Compare the step's response body against the recording: the recorded AWS response is HTTP 200 with an empty `Blueprints` list; the emulator answers HTTP 200 with one ACCOUNT-owned summary at `$.Blueprints[0]` naming the blueprint created earlier in the same fixture.
4. Equivalently, by hand: create a blueprint, then call ListBlueprints narrowed so that blueprint is out of scope (e.g. `ResourceOwner=SERVICE`, or a `ProjectFilter`/`BlueprintArn` that does not name it) and observe the account blueprint still being returned instead of an empty list.
