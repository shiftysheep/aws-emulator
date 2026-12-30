Issue-Source: trace-sweep-divergence
Issue-Trace: dataset-type-length-bound
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dataset-type-length-bound
Issue-Shape-Id: com.amazonaws.personalize#AmazonPersonalize
Issue-Key: personalize|CreateDataset|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: 918961e45631164b986ea6a843a7df679d8b8224

# Personalize CreateDataset rejects an unknown datasetType with a constraint-violation message

> _Note: this issue was identified against the code base at commit `918961e45631164b986ea6a843a7df679d8b8224`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDataset

## Description
Cause 1 of 1: CreateDataset answers an unrecognized `datasetType` with the wrong error message text.

AWS: `CreateDataset.datasetType` targets `com.amazonaws.personalize#DatasetType`, which is a PLAIN STRING shape — @length min 0 max 256, @pattern ^[A-Za-z_]+$ — and NOT an enum (Smithy: CreateDataset input member `datasetType` -> DatasetType; the modelled doc says "The type of dataset. One of the following (case insensitive) values: Interactions Items Users Actions Action_Interactions"). Because the member is not an enum, the permitted-set check is a handler check, not a boundary constraint check, and AWS reports it as the modelled `InvalidInputException` (HTTP 400, Smithy: CreateDataset errors -> InvalidInputException, httpError 400) whose message reads `<datasetType> is not a valid dataset type`. In that message the fixed text is " is not a valid dataset type" and the single variable part is the `datasetType` value echoed verbatim from the request (recorded response confirms: status 400, message `<the submitted datasetType value> is not a valid dataset type`). The recorded step submits a value that SATISFIES both modelled constraints (letters only, within the 256-char length bound) yet is not one of the five documented types, so the length/pattern boundary is not what rejects it.

Emulator: the step is answered 400 as well, but the message body is the generic boundary constraint-violation template `Value '<datasetType>' at 'datasetType' failed to satisfy constraint: Member must be one of [Interactions, Items, Users, Actions, Action_Interactions]` — i.e. it words a non-enum, handler-level rejection as if the member were a modelled enum whose constraint the value violated, quoting the value and enumerating the permitted set.

Why: a client that matches or surfaces Personalize error text — an SDK retry/branch predicate, a validation test, or a UI echoing the service's wording — sees a constraint-violation sentence AWS never emits for this member. The permitted-set enumeration also mis-describes the API: `datasetType` is a free string whose unknown values are a semantic rejection, so clients are taught a constraint that is not in the model and will not see the sentence AWS actually returns.

Fix: the `CreateDataset` handler's own permitted-set rejection — `services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset.rs`, the `canonical_dataset_type` guard that calls the local `invalid_input(...)` helper. The error class, variant and HTTP status are already right; only the message template is wrong: it must be the submitted value followed by the fixed text " is not a valid dataset type", with no `Value '...' at '...' failed to satisfy constraint` framing and no permitted-value list.

Traces: fixture `dataset-type-length-bound`, steps `task#4` and `task#5` (one cluster, 2 affected steps), operation CreateDataset, expected 400 vs actual 400 with `$.message` value_mismatch.

## Evidence
Replay cluster `service=personalize|CreateDataset|status=400->400|keys=$.message` (fixture `dataset-type-length-bound`, step `task#4`, also affecting `dataset-type-length-bound#task#5`), verdict=mismatch, expected_status=400, actual_status=400.

Expected (recorded AWS response body $.message):
  "AAAA…A is not a valid dataset type"
  — fixed text: " is not a valid dataset type"; variable: the datasetType value from the request.

Actual (emulator $.message):
  "Value 'AAAA…A' at 'datasetType' failed to satisfy constraint: Member must be one of [Interactions, Items, Users, Actions, Action_Interactions]"

Source of the wrong text: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_dataset.rs — the `Some(dataset_type) = canonical_dataset_type(&input.dataset_type)` guard formats `"Value '{}' at 'datasetType' failed to satisfy constraint: Member must be one of [{}]"` from `DATASET_TYPE_VALUES`.

Model evidence: smithy_query(query="shape", shape="DatasetType") -> {"type": "string", "length": {"min": 0, "max": 256}, "pattern": "^[A-Za-z_]+$"} — no enum values; smithy_query(query="operation", operation="CreateDataset") -> errors include InvalidInputException (client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture `dataset-type-length-bound`, step `task#4` (and `task#5`): create a dataset group and schema, then call personalize CreateDataset with a valid name/schemaArn/datasetGroupArn and a `datasetType` that matches ^[A-Za-z_]+$ and is within the 256-character length bound but is not one of Interactions/Items/Users/Actions/Action_Interactions.
3. Observe HTTP 400 InvalidInputException whose $.message is "Value '<value>' at 'datasetType' failed to satisfy constraint: Member must be one of [Interactions, Items, Users, Actions, Action_Interactions]".
4. AWS (and the recorded fixture) return HTTP 400 InvalidInputException with $.message "<value> is not a valid dataset type".
