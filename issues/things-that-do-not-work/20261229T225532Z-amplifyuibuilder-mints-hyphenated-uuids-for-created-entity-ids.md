Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-start-and-read
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-start-and-read amplifyuibuilder-component-list-membership amplifyuibuilder-component-update-then-export amplifyuibuilder-create-component-type-length-unenforced amplifyuibuilder-get-codegen-job-under-other-environment-rejected amplifyuibuilder-list-codegen-jobs-max-results-unenforced amplifyuibuilder-start-codegen-job-react-target-values amplifyuibuilder-form-create-list-export amplifyuibuilder-tag-resource-value-length-bounds amplifyuibuilder-update-theme-name-length-bounds
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|StartCodegenJob|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|CreateForm|2xx->2xx|$.id
Issue-Key: amplifyuibuilder|CreateTheme|2xx->2xx|$.id
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# amplifyuibuilder mints hyphenated UUIDs for created entity ids where the recording carries a different id shape

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue bundles 4 causes of one fault: the id the emulator assigns to a newly created amplifyuibuilder entity is a lowercase hyphenated UUIDv4, and the replay's shape assertion on the recorded $.id fails for every create operation. The recorded id values are redacted ('<shaped-not-asserted>'), so what the corpus asserts is the id's SHAPE class and the emulator's does not match it — recorded behavior only; the model constrains these ids no further than naming the Uuid shape for the path label that reads them back.

Cause 1 of 4: CreateComponent (fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2; cluster affected_count 8 — the same create in amplifyuibuilder-component-list-membership, amplifyuibuilder-component-update-then-export, amplifyuibuilder-create-component-type-length-unenforced, amplifyuibuilder-get-codegen-job-under-other-environment-rejected, amplifyuibuilder-list-codegen-jobs-max-results-unenforced and amplifyuibuilder-start-codegen-job-react-target-values).
AWS: CreateComponent POST /app/{appId}/environment/{environmentName}/components answers 200 with the Component as the payload; its id is the entity id the service mints and is the value GetComponent/UpdateComponent/DeleteComponent take as the {id} label. Recorded behavior only: the recording's id has a shape class the replay asserts and the emulator's value does not satisfy.
Emulator: a lowercase hyphenated UUIDv4 (8-4-4-4-12), e.g. of the form '104da659-eb51-4274-a0e3-f7d19e1ed4fb'.
Why: callers persist, log, pattern-match and round-trip these ids; an id of the wrong shape passes against the emulator and is refused (or fails validation) in production, and anything that derives an id-shaped key from it diverges.
Fix: the id-minting component of this service's state layer for component entities (not the serializer) — mint the id shape the recording carries and keep it stable across the entity's reads.

Cause 2 of 4: StartCodegenJob (fixture amplifyuibuilder-codegen-job-start-and-read, step task#3; cluster affected_count 4 — also amplifyuibuilder-get-codegen-job-under-other-environment-rejected#setup#3, amplifyuibuilder-list-codegen-jobs-max-results-unenforced#setup#3, amplifyuibuilder-start-codegen-job-react-target-values#task#5).
AWS: StartCodegenJob POST .../codegen-jobs answers 200 with the CodegenJob payload whose id GetCodegenJob reads back as its {id} label (modeled target Uuid). Recorded behavior only: the replay's shape assertion on the recorded id fails against the emulator's value.
Emulator: a lowercase hyphenated UUIDv4, e.g. 'c7229939-347e-4a98-b1e5-e65abeab6ac3'.
Why: as cause 1, for codegen jobs. NOTE for the fixer: other steps of this same corpus carry literal hyphenated-UUID codegen job ids in their expectations (e.g. the ListCodegenJobs entity id '4e731425-4402-4a83-94f1-13a97da86025'), so re-check the recorded id's exact shape for THIS operation before changing the generator — the divergence is reported on the shape assertion, and only the recording settles which part of the shape differs.
Fix: the id-minting component for codegen job entities in the state layer.

Cause 3 of 4: CreateForm (fixture amplifyuibuilder-form-create-list-export, step task#2).
AWS: CreateForm POST .../forms answers 200 with the Form payload whose id GetForm/UpdateForm/DeleteForm take as the {id} label. Recorded behavior only: the recorded id's shape class is asserted and not satisfied.
Emulator: a lowercase hyphenated UUIDv4, e.g. '94d70ae0-bac9-4e4f-aa5b-2384719f8ebe'.
Why: as cause 1, for forms.
Fix: the id-minting component for form entities in the state layer.

Cause 4 of 4: CreateTheme (fixture amplifyuibuilder-tag-resource-value-length-bounds, step setup#2; cluster affected_count 2 — also amplifyuibuilder-update-theme-name-length-bounds#setup#2).
AWS: CreateTheme POST .../themes answers 200 with the Theme payload whose id GetTheme/UpdateTheme take as the {id} label. Recorded behavior only, as above.
Emulator: a lowercase hyphenated UUIDv4, e.g. 'cb409576-efac-47fe-89f9-60e367d9ae50'.
Why: as cause 1, for themes.
Fix: the id-minting component for theme entities in the state layer.

The quoted UUIDs are the values of one replay run and are not part of any requirement — the requirement is the id's shape, which is what the corpus asserts.

Related but NOT covering: open issue 20261229T151314Z-amplifyuibuilder-cloudformation-component-form-and-theme-ids-are.md makes the same finding for component, form and theme ids from a different corpus. It does not carry these replay keys (all four clusters report owned_by [] and stub_path ""), and it does not cover the StartCodegenJob id at all, so these wire steps stay unexercised unless they are closed with this issue.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false). Four clusters, verdict "mismatch", expected_status 200 / actual_status 200 (only the id key diverges), all owned_by [] and stub_path "":

1. service=amplifyuibuilder|CreateComponent|status=200->200|keys=$.id — fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2, affected_count 8
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got '104da659-eb51-4274-a0e3-f7d19e1ed4fb')
   affected: amplifyuibuilder-codegen-job-start-and-read#setup#2, amplifyuibuilder-component-list-membership#setup#2, amplifyuibuilder-component-list-membership#setup#3, amplifyuibuilder-component-update-then-export#setup#2, amplifyuibuilder-create-component-type-length-unenforced#task#2, amplifyuibuilder-get-codegen-job-under-other-environment-rejected#setup#2, amplifyuibuilder-list-codegen-jobs-max-results-unenforced#setup#2, amplifyuibuilder-start-codegen-job-react-target-values#setup#2

2. service=amplifyuibuilder|StartCodegenJob|status=200->200|keys=$.id — fixture amplifyuibuilder-codegen-job-start-and-read, step task#3, affected_count 4
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got 'c7229939-347e-4a98-b1e5-e65abeab6ac3')

3. service=amplifyuibuilder|CreateForm|status=200->200|keys=$.id — fixture amplifyuibuilder-form-create-list-export, step task#2, affected_count 1
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got '94d70ae0-bac9-4e4f-aa5b-2384719f8ebe')

4. service=amplifyuibuilder|CreateTheme|status=200->200|keys=$.id — fixture amplifyuibuilder-tag-resource-value-length-bounds, step setup#2, affected_count 2
   detail: $.id: value_mismatch (expected '<shaped-not-asserted>', got 'cb409576-efac-47fe-89f9-60e367d9ae50')

In each cluster the status and every other asserted member of the same payload agree — including the shaped createdAt/modifiedAt timestamps of the same responses, which are asserted the same way and are NOT reported — so the comparison is a shape comparison that passes for other generated members and fails only on id.

Model (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json): CreateComponent -> Component (@httpPayload, 200); StartCodegenJob -> CodegenJob (@httpPayload, 200); CreateForm -> Form (@httpPayload, 200); CreateTheme -> Theme (@httpPayload, 200). The read/update paths take the id as an @httpLabel targeting Uuid (e.g. GetTheme GET /app/{appId}/environment/{environmentName}/themes/{id}, UpdateTheme PATCH same path). The model places no @pattern or @length on the minted entity id itself, so the id's concrete shape is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1: fixture amplifyuibuilder-codegen-job-start-and-read, step setup#2. By hand: POST /app/<appId>/environment/<env>/components with a well-formed componentToCreate and read $.id of the 200 response — the emulator returns a lowercase hyphenated UUIDv4.
3. Cause 2: same fixture, step task#3 — POST .../codegen-jobs and read $.id of the CodegenJob.
4. Cause 3: fixture amplifyuibuilder-form-create-list-export, step task#2 — POST .../forms and read $.id of the Form.
5. Cause 4: fixture amplifyuibuilder-tag-resource-value-length-bounds, step setup#2 — POST .../themes and read $.id of the Theme.
6. In each case compare the id's shape with the recorded one the fixture asserts (the recorded value is redacted, so the assertion is on shape). Changing the generator must keep the id stable across the entity's subsequent reads, listings and {id}-label round-trips: the same fixtures bind the created id into later steps.
7. Re-replay all four keys (amplifyuibuilder-codegen-job-start-and-read#setup#2 plus the three in Issue-Trace-Ids) before closing.
