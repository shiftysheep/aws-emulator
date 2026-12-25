Issue-Source: trace-sweep-divergence
Issue-Trace: connectcases-case-field-values-round-trip-and-update
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connectcases-case-field-values-round-trip-and-update connectcases-template-and-case-lifecycle connectcases-template-lifecycle
Issue-Shape-Id: com.amazonaws.connectcases#AmazonConnectCases
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[id="12d7fad1-80bd-4b3f-8f2c-78279beb758a"].name
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[id="3f0c09b5-9117-46eb-8269-270a310f73a2"].name
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[id="e7c4ce90-2d91-4b9c-b146-c0ad36897de6"].name
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[id="title"].name
Issue-Key: connectcases|GetCase|2xx->2xx|$.fields[id="448e08ec-c964-488f-b493-80edfa1eeb80"].name
Issue-Key: connectcases|GetTemplate|2xx->2xx|$.defaultValues
Issue-Finder-Service: com.amazonaws.connectcases#AmazonConnectCases
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases
Issue-Commit: 5bc67fd9ecf25f33e156697ce783b78cfcdf5c84

# connectcases: GetCase and GetTemplate response bodies carry the wrong member set (extra fields[].name, missing defaultValues)

> _Note: this issue was identified against the code base at commit `5bc67fd9ecf25f33e156697ce783b78cfcdf5c84`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCase

## Description
Three causes, all in connectcases, all the same fault: the member set the emulator serializes for a successful read of a case or a template is not the member set AWS puts on the wire. The emulator adds a member AWS does not return on GetCase, and omits one AWS always returns on GetTemplate. Every cause below must be closed before this issue is submitted.

Cause 1 of 3: GetCase returns a `name` member on every entry of `fields` that AWS does not return.
AWS: recorded behavior only. The Smithy model does declare FieldValue.name (`smithy_query(query="shape",shape="FieldValue")`, member `name`: "In `GetCase` and `SearchCases` responses, this is the name of the field"), but the recorded GetCase responses — HTTP 200, POST /domains/{domainId}/cases/{caseId} — carry each field as `{"id": ..., "value": {...}}` with NO `name` key at all, for system fields and for customer-created fields alike. The recording is the wire contract here: AWS does not populate `name` on a GetCase response whose request addressed its fields by id (Hypothesis: the member is echoed only for the request form that named fields by name). The requirement is the member set, not any one field's name string.
Emulator: emits `name` for every reported field, read off the domain's field record — the replayed step shows `$.fields[id="title"].name` type_mismatch (expected None, got 'Title') and the same for each probe field id (`...got 'sim2real-probe-connectcases-text-...'`, `...-bool-...`, `...-number-...`). Status 200 matched; only the extra member diverged.
Why: a client that round-trips a GetCase response back into an UpdateCase/CreateCase body resends `fields[].name` alongside `fields[].id`. AWS documents id and name as mutually exclusive in a request ("In a request, provide `id` or `name`, not both"), so the echo the emulator teaches a client to perform is refused by real AWS — the emulator makes a client that works against it fail against AWS.
Fix: the GetCase handler's response construction (it is the component that fills `name` from the domain record).
Traces: connectcases-case-field-values-round-trip-and-update#task#8 (also task#10).

Cause 2 of 3: the same extra `name` member on GetCase in the template/case lifecycle flow, i.e. it is not specific to one field type or one fixture.
AWS: recorded behavior only — same as Cause 1; the recorded 200 response lists each field with `id` and `value` only.
Emulator: `$.fields[id="title"].name` type_mismatch (expected None, got 'Title') and `$.fields[id="448e08ec-..."].name` type_mismatch (expected None, got the required-probe field's name).
Why: same as Cause 1 — the response shape differs from AWS for every case read, including a case created from a template with required fields.
Fix: same component as Cause 1; this cause is listed separately only so its fixture is re-replayed.
Traces: connectcases-template-and-case-lifecycle#task#6 (also task#8).

Cause 3 of 3: GetTemplate omits the top-level `defaultValues` member AWS always returns.
AWS: recorded behavior only — the on-disk Smithy model's GetTemplateResponse (`smithy_query(query="shape",shape="GetTemplateResponse")`) declares no `defaultValues` member, so the model says nothing; the recorded GetTemplate response (HTTP 200, POST /domains/{domainId}/templates/{templateId}) carries a top-level `defaultValues` array, present as the EMPTY array for a template that defines no field default values. AWS reports the member on every read of a template, the way it reports `rules` and `tagPropagationConfigurations`.
Emulator: the member is absent from the body — `$.defaultValues: missing (expected [], got None)`. Status 200 matched. GetTemplateOutput has no such member to serialize.
Why: a client that iterates `template.defaultValues` to seed a create-case form gets null instead of an empty list and either throws or silently treats "no defaults" as "unknown"; it cannot distinguish an empty list from an absent one, which is exactly what AWS's always-present member exists to avoid.
Fix: the GetTemplate output shape and its serializer, plus the template record in state that must hold the list (the same place `rules` and `tagPropagationConfigurations` are already reported from as `[]`).
Traces: connectcases-template-lifecycle#task#5 (also task#8).

No open connectcases issue owns these steps (the replay reports owned_by empty for all three clusters); the open connectcases issues cover TagResource/SearchRelatedItems/UpdateField stubs, CloudFormation resource types and the case event stream, none of which touch these response bodies.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (13 fixtures, 182 steps, 172 passed):

1) GetCase, fixture connectcases-case-field-values-round-trip-and-update step task#8 (cluster also covers task#10): expected HTTP 200, actual HTTP 200, body diverges —
   $.fields[id="title"].name: type_mismatch (expected None, got 'Title')
   $.fields[id="12d7fad1-80bd-4b3f-8f2c-78279beb758a"].name: type_mismatch (expected None, got 'sim2real-probe-connectcases-text-3f4fe2d2')
   $.fields[id="3f0c09b5-9117-46eb-8269-270a310f73a2"].name: type_mismatch (expected None, got 'sim2real-probe-connectcases-bool-36e4781b')
   $.fields[id="e7c4ce90-2d91-4b9c-b146-c0ad36897de6"].name: type_mismatch (expected None, got 'sim2real-probe-connectcases-number-83f3f65b')
   (the quoted ids/names are this recording's generated values, not part of the requirement; the requirement is that no `name` key appears)

2) GetCase, fixture connectcases-template-and-case-lifecycle step task#6 (cluster also covers task#8): expected 200, actual 200 —
   $.fields[id="title"].name: type_mismatch (expected None, got 'Title')
   $.fields[id="448e08ec-c964-488f-b493-80edfa1eeb80"].name: type_mismatch (expected None, got 'sim2real-probe-connectcases-required-field-b7fecae3')

3) GetTemplate, fixture connectcases-template-lifecycle step task#5 (cluster also covers task#8): expected 200, actual 200 —
   $.defaultValues: missing (expected [], got None)

Source of the first two: services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/get_case.rs:264-277 builds each FieldValue with `name: domain.field_name(requested)`.
Source of the third: services/service-com-amazonaws-connectcases-amazonconnectcases/src/ops/get_template.rs:225-255 constructs GetTemplateOutput with no defaultValues member.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay connectcases-case-field-values-round-trip-and-update, step task#8 — create a domain, create text/boolean/number fields and a template, create a case writing values for them, then call GetCase for the case with no `fields` list. Compare the response `fields` entries against the recorded ones: the emulator adds a `name` key to each.
3. Cause 2: replay connectcases-template-and-case-lifecycle, step task#6 — same GetCase comparison after creating a case from a template with a required field.
4. Cause 3: replay connectcases-template-lifecycle, step task#5 — create a template and call GetTemplate; the recorded body has a top-level "defaultValues": [], the emulator's body has no such key.
