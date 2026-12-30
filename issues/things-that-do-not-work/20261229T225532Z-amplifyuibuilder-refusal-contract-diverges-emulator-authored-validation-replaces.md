Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-codegen-job-app-id-pattern
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-codegen-job-app-id-pattern amplifyuibuilder-tag-resource-value-length-bounds amplifyuibuilder-untag-resource-tag-key-count-bound amplifyuibuilder-theme-name-length-bounds amplifyuibuilder-update-theme-name-length-bounds amplifyuibuilder-form-cta-position-create-enum amplifyuibuilder-form-label-decorator-update-enum amplifyuibuilder-start-codegen-job-react-target-values
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|GetCodegenJob|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|GetCodegenJob|4xx->4xx|status
Issue-Key: amplifyuibuilder|TagResource|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|TagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: amplifyuibuilder|UntagResource|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: amplifyuibuilder|CreateTheme|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|UpdateTheme|4xx->4xx|$.message
Issue-Key: amplifyuibuilder|CreateForm|4xx->4xx|$.errors.fields.formToCreate.cta.position
Issue-Key: amplifyuibuilder|UpdateForm|4xx->4xx|$.errors.fields.formToUpdate.labelDecorator
Issue-Key: amplifyuibuilder|StartCodegenJob|4xx->4xx|$.errors.fields.codegenJobToCreate.message
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# amplifyuibuilder refusal contract diverges: emulator-authored validation replaces AWS's status, parameter names and message text

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCodegenJob

## Description
This issue bundles 8 causes of one fault: when amplifyuibuilder refuses a request, the emulator authors its own refusal — wrong HTTP status in one case, and otherwise a message whose parameter name, value rendering, constraint sentence or per-member field differs from the refusal AWS words for that error class. All eight are 4xx-shaped refusals; the status, error code and message text of a refusal are requirements.

Cause 1 of 8 — GetCodegenJob answers a 400 pattern-validation refusal where AWS answers 404 'Invalid app ID' (fixture amplifyuibuilder-codegen-job-app-id-pattern, step task#2; cluster also covers task#3).
AWS: GetCodegenJob GET /app/{appId}/environment/{environmentName}/codegen-jobs/{id} models appId -> AppId with @length min 1 max 20 and @pattern ^d[a-z0-9]+$, and errors InvalidParameterException (400), ResourceNotFoundException (404), ThrottlingException (429), InternalServerException (500). Recorded behavior: AWS does NOT answer an appId that fails that pattern with the 400 validation refusal — it treats it as a lookup miss and answers HTTP 404 whose message is exactly the fixed text 'Invalid app ID' (no variable parts: the offending appId is not echoed).
Emulator: HTTP 400 with message "1 validation error detected: Value '<appId>' at 'appId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^d[a-z0-9]+$".
Why: a client distinguishes 'does not exist' (404, retry pointless, often a normal branch) from 'malformed request' (400) by status; SDK retry/error-mapping classifies these differently, so code that catches ResourceNotFoundException for an unknown app sees an InvalidParameterException instead and fails hard.
Fix: GetCodegenJob's handler/lookup path — the appId label must not be pattern-validated ahead of the lookup; an appId that resolves to no app yields the 404 'Invalid app ID' refusal.

Cause 2 of 8 — TagResource's over-long-tag-value refusal names the wrong parameter, renders the wrong value and states the wrong constraint (fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#5).
AWS: TagResource POST /tags/{resourceArn}, @required tags -> Tags, value TagValue @length min 1 max 256. Recorded behavior for a value past 256: HTTP 400 whose message is "1 validation error detected: Value '<rendered map>' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]". Fixed text: the "1 validation error detected: Value '" prefix, "' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: " and the bracketed two-bound list verbatim (note the lower bound is 0, not the modeled 1). Variable: the rendering of the submitted MAP in {key=value} form, cut to the recording's fixed budget — never the bare value, and never with a byte-count suffix. The parameter is named 'addedTags' (the service's own parameter name for this input), not the modeled member 'tags' and not a per-key path.
Emulator: HTTP 400 with "1 validation error detected: Value '<bare value, truncated>... [257 bytes]' at 'tags.<key>' failed to satisfy constraint: Member must have length less than or equal to 256" — wrong parameter name, a per-key path, the value rendered alone with an invented '... [N bytes]' suffix, and a single-bound constraint sentence. The replay additionally reports $headers.x-amzn-errortype shape_mismatch: the emulator sends 'InvalidParameterException'. Hypothesis: these '1 validation error detected' constraint refusals are the unmodeled frontend validation type, not the modeled InvalidParameterException (the recorded header value is redacted, so only its shape class is asserted).
Why: a client that parses the validation message to learn which parameter it got wrong is told 'tags.<key>', a parameter name AWS never emits, and the quoted limits read as a single bound; an error-type-dispatching client branches on a type AWS does not use for this refusal.
Fix: the service's request-validation wording layer (the renderer shared by these refusals) plus the error type it answers them with.

Cause 3 of 8 — UntagResource's tag-key-count refusal names the wrong parameter and elides the value (fixture amplifyuibuilder-untag-resource-tag-key-count-bound, step task#3).
AWS: UntagResource DELETE /tags/{resourceArn}, @required tagKeys -> TagKeyList bound to @httpQuery tagKeys, @length min 0 max 200. Recorded behavior past 200 keys: HTTP 400 with "1 validation error detected: Value '[<key>, <key>, ...]' at 'removedTagKeys' failed to satisfy constraint: Member must have length less than or equal to 200". Fixed text: the prefix, "' at 'removedTagKeys' failed to satisfy constraint: Member must have length less than or equal to 200". Variable: the submitted keys themselves, rendered in brackets and joined with ', ' — the whole list, not a count. Parameter name is 'removedTagKeys', not the modeled 'tagKeys'.
Emulator: "1 validation error detected: Value '<N> items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200" — a count placeholder instead of the rendered list, and the modeled member name. Same x-amzn-errortype shape_mismatch ('InvalidParameterException') as cause 2.
Why: the caller cannot see WHICH keys it submitted from the refusal, and matches on a parameter name AWS never emits.
Fix: same wording layer as cause 2 — render list values as the bracketed element list and use the service's parameter name.

Cause 4 of 8 — CreateTheme answers an empty theme name with a frontend constraint message instead of AWS's 'Entity name cannot be empty' (fixture amplifyuibuilder-theme-name-length-bounds, step task#2).
AWS: CreateThemeData.name @required -> ThemeName @length min 1 max 255. Recorded behavior: an empty name is refused HTTP 400 with the message exactly 'Entity name cannot be empty' — fixed text in full, no variable parts, and not the '1 validation error detected' form.
Emulator: HTTP 400 with "1 validation error detected: Value '' at 'themeToCreate.name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: the empty-name rule is a service-level business refusal with its own sentence; a client asserting or displaying it gets an unrelated constraint document.
Fix: CreateTheme's handler-level name check must emit the recorded sentence, and the generic minimum-length validation must not pre-empt it.

Cause 5 of 8 — UpdateTheme answers an empty name the same wrong way (fixture amplifyuibuilder-update-theme-name-length-bounds, step task#7).
AWS: UpdateThemeData.name -> ThemeName @length min 1 max 255. Recorded behavior: HTTP 400, message exactly 'Entity name cannot be empty'.
Emulator: "1 validation error detected: Value '' at 'updatedTheme.name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Why: as cause 4, on the update path.
Fix: UpdateTheme's handler-level name check, shared with cause 4.

Cause 6 of 8 — CreateForm's body-rejection document carries no field for a NESTED out-of-enum member (fixture amplifyuibuilder-form-cta-position-create-enum, step task#2).
AWS: CreateForm's @httpPayload member is formToCreate -> CreateFormData; CreateFormData.cta -> FormCTA, whose position targets the enum FormButtonsPosition with values exactly [top, bottom, top_and_bottom]. Recorded behavior only (the document is unmodeled): the HTTP 400 body hangs rejected members under errors.fields keyed by the member's FULL dotted path from the body parameter — here the single key 'formToCreate.cta.position' — carrying that member's message and the value sent.
Emulator: answers 400, but emits no field at that path at all (the replay reports $.errors.fields.formToCreate.cta.position missing); it keys only direct members of the body's own shape, so a member one level deeper gets no field.
Why: Amplify Studio and SDK clients read errors.fields to learn which input member was rejected; for any nested member the emulator's document names nothing, so the caller cannot locate the offending field.
Fix: the body-rejection document builder in the request-validation layer — emit a dotted-path field for nested members, not only direct ones.

Cause 7 of 8 — UpdateForm keys its rejected member by the modeled member name instead of the service's parameter name (fixture amplifyuibuilder-form-label-decorator-update-enum, step task#3).
AWS: UpdateForm PATCH .../forms/{id} models its payload member as updatedForm -> UpdateFormData, whose labelDecorator targets the enum LabelDecorator with values exactly [required, optional, none]. Recorded behavior only: the 400 body's field for that member is keyed 'formToUpdate.labelDecorator' — the service's own parameter name for the payload ('formToUpdate'), NOT the modeled member name 'updatedForm'.
Emulator: no field at that path (the replay reports $.errors.fields.formToUpdate.labelDecorator missing); it keys the field by the modeled member name.
Why: a client matching the field key for the payload member finds nothing under the key AWS emits; the same substitution applies wherever a payload parameter's service name differs from its modeled member name.
Fix: the body-rejection document builder — key body fields by the recorded parameter name per operation.

Cause 8 of 8 — StartCodegenJob's out-of-enum refusal collapses AWS's nested union issue list into one flat admitted-value list (fixture amplifyuibuilder-start-codegen-job-react-target-values, step task#3).
AWS: StartCodegenJob's payload codegenJobToCreate -> StartCodegenJobData, whose renderConfig is the union CodegenJobRenderConfig { react: ReactStartCodegenJobData }; ReactStartCodegenJobData.target targets the enum JSTarget with values exactly [es2015, es2020]. Recorded behavior only: the 400 document's message for codegenJobToCreate is the intersection form — "Could not match the intersection against every type. Issues: [{\"codegenJobToCreate.renderConfig.react.target\":{\"message\":\"Could not match the union against any of the items. Issues: [ ...one branch per admitted value, each a nested issue whose message is the one-of sentence over a SINGLE-value list ('es2015', then 'es2020') and whose value echoes what was sent... ]\",\"value\":\"<sent value>\"}}]". Fixed text: the two sentence prefixes and the nested Issues:[...] structure; variable: the enum's values in model order and the value the request sent.
Emulator: the single flat form "Could not match the intersection against every type. Issues: [{\"codegenJobToCreate.renderConfig.react.target\":{\"message\":\"should be one of the following; ['es2015', 'es2020']\",\"value\":\"<sent value>\"}}]" — no union level, no per-branch issues.
Why: a client parsing the refusal to learn what a union-typed member admits gets a structure AWS never emits; tests pinned to AWS's document fail.
Fix: the body-rejection document builder's union/intersection rendering in the request-validation layer.

Related but NOT covering: open issue 20261213T022536Z-amplifyuibuilder-createform-body-rejection-document-words-the-admitted-enum.md owns the separator used inside the admitted-value list for CreateForm formActionType (fixture amplifyuibuilder-form-create-list-export#task#6, reported owned_by in this replay and excluded here). It carries only that replay key, and none of the eight causes above — each of which reports owned_by [] and stub_path "" — is covered by it; cause 8 in particular is about the missing union level, not the separator.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false). Eight clusters, all verdict "mismatch", all owned_by [] and stub_path "":

1. service=amplifyuibuilder|GetCodegenJob|status=404->400|keys=$.message,status — fixture amplifyuibuilder-codegen-job-app-id-pattern, step task#2 (affected_count 2: task#2, task#3)
   detail: status: expected 404, got 400; $.message: value_mismatch (expected 'Invalid app ID', got "1 validation error detected: Value 'qd34s1vsnvtocqb' at 'appId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^d[a-z0-9]+$"). The quoted appId is that one recording's value, filling the emulator's template; the requirement is the 404 and the fixed sentence 'Invalid app ID'.

2. service=amplifyuibuilder|TagResource|status=400->400|keys=$.message,$headers.x-amzn-errortype — fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#5
   detail: $.message: value_mismatch — expected "1 validation error detected: Value '{overflow=longvalue-...longval}' at 'addedTags' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0]"; got "1 validation error detected: Value 'longvalue-...longva... [257 bytes]' at 'tags.overflow' failed to satisfy constraint: Member must have length less than or equal to 256". Also $headers.x-amzn-errortype: shape_mismatch (expected redacted shape, got 'InvalidParameterException').

3. service=amplifyuibuilder|UntagResource|status=400->400|keys=$.message,$headers.x-amzn-errortype — fixture amplifyuibuilder-untag-resource-tag-key-count-bound, step task#3
   detail: $.message: value_mismatch — expected "1 validation error detected: Value '[north, south, padaa, padab, ... padhq]' at 'removedTagKeys' failed to satisfy constraint: Member must have length less than or equal to 200" (the full bracketed, ', '-joined list of the submitted keys); got "1 validation error detected: Value '201 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 200". Also $headers.x-amzn-errortype: shape_mismatch (got 'InvalidParameterException').

4. service=amplifyuibuilder|CreateTheme|status=400->400|keys=$.message — fixture amplifyuibuilder-theme-name-length-bounds, step task#2
   detail: $.message: value_mismatch (expected 'Entity name cannot be empty', got "1 validation error detected: Value '' at 'themeToCreate.name' failed to satisfy constraint: Member must have length greater than or equal to 1").

5. service=amplifyuibuilder|UpdateTheme|status=400->400|keys=$.message — fixture amplifyuibuilder-update-theme-name-length-bounds, step task#7
   detail: $.message: value_mismatch (expected 'Entity name cannot be empty', got "1 validation error detected: Value '' at 'updatedTheme.name' failed to satisfy constraint: Member must have length greater than or equal to 1").

6. service=amplifyuibuilder|CreateForm|status=400->400|keys=$.errors.fields.formToCreate.cta.position — fixture amplifyuibuilder-form-cta-position-create-enum, step task#2
   detail: $.errors.fields.formToCreate.cta.position: missing (rendered 'expected None, got None' because the harness resolves the dotted key as path steps; the key is absent from the emulator's document).

7. service=amplifyuibuilder|UpdateForm|status=400->400|keys=$.errors.fields.formToUpdate.labelDecorator — fixture amplifyuibuilder-form-label-decorator-update-enum, step task#3
   detail: $.errors.fields.formToUpdate.labelDecorator: missing. Note the recorded key uses 'formToUpdate' while the model names UpdateForm's payload member 'updatedForm'.

8. service=amplifyuibuilder|StartCodegenJob|status=400->400|keys=$.errors.fields.codegenJobToCreate.message — fixture amplifyuibuilder-start-codegen-job-react-target-values, step task#3
   detail: $.errors.fields.codegenJobToCreate.message: value_mismatch — expected the nested form 'Could not match the intersection against every type. Issues: [{"codegenJobToCreate.renderConfig.react.target":{"message":"Could not match the union against any of the items. Issues: [{..."should be one of the following; [''es2015'']"...},{..."should be one of the following; [''es2020'']"...}]","value":"<sent>"}}]'; got the flat form with a single "should be one of the following; ['es2015', 'es2020']" message and no union level.

Model (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - GetCodegenJob: GET /app/{appId}/environment/{environmentName}/codegen-jobs/{id}; appId -> AppId @length 1..20 @pattern ^d[a-z0-9]+$; errors InvalidParameterException 400, ResourceNotFoundException 404, ThrottlingException 429, InternalServerException 500.
  - TagResource: POST /tags/{resourceArn}; tags @required -> Tags (map TagKey->TagValue, TagValue @length 1..256); errors include InvalidParameterException 400, ResourceNotFoundException 404, UnauthorizedException 401, ThrottlingException 429.
  - UntagResource: DELETE /tags/{resourceArn}; tagKeys @required @httpQuery tagKeys -> TagKeyList @length 0..200 (member TagKey @length 1..128, pattern ^(?!aws:)[a-zA-Z+-=._:/]+$).
  - CreateThemeData.name @required -> ThemeName @length 1..255; UpdateThemeData.name -> ThemeName @length 1..255.
  - CreateForm.formToCreate @httpPayload -> CreateFormData; CreateFormData.cta -> FormCTA; FormCTA.position -> enum FormButtonsPosition values [top, bottom, top_and_bottom].
  - UpdateForm.updatedForm @httpPayload -> UpdateFormData; UpdateFormData.labelDecorator -> LabelDecorator values [required, optional, none].
  - StartCodegenJob.codegenJobToCreate @httpPayload -> StartCodegenJobData; CodegenJobRenderConfig is a union { react: ReactStartCodegenJobData }; ReactStartCodegenJobData.target -> enum JSTarget values [es2015, es2020].
  - No ValidationException shape is bound to these operations, so the '1 validation error detected' document and the errors.fields document are both unmodeled: recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1: fixture amplifyuibuilder-codegen-job-app-id-pattern, steps task#2/task#3. By hand: GET /app/<appId not matching ^d[a-z0-9]+$>/environment/<env>/codegen-jobs/<uuid>. Expect HTTP 404 with message 'Invalid app ID'; the emulator answers 400 with a pattern-validation document.
3. Cause 2: fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#5. By hand: POST /tags/<resourceArn> with a tag whose value exceeds 256 characters. Compare the message's parameter name ('addedTags' vs 'tags.<key>'), its value rendering (the whole map in {key=value} form vs the bare value plus '... [N bytes]') and the constraint sentence (the two-bound bracketed list with lower bound 0 vs a single bound), and the x-amzn-errortype header.
4. Cause 3: fixture amplifyuibuilder-untag-resource-tag-key-count-bound, step task#3. By hand: DELETE /tags/<resourceArn>?tagKeys=... with more than 200 keys. Expect the keys rendered as a bracketed ', '-joined list at parameter 'removedTagKeys'; the emulator emits '<N> items' at 'tagKeys'.
5. Causes 4/5: fixtures amplifyuibuilder-theme-name-length-bounds#task#2 and amplifyuibuilder-update-theme-name-length-bounds#task#7. By hand: POST .../themes with themeToCreate.name = "", and PATCH .../themes/<id> with updatedTheme.name = "". Expect HTTP 400 with message exactly 'Entity name cannot be empty'.
6. Cause 6: fixture amplifyuibuilder-form-cta-position-create-enum, step task#2. By hand: POST .../forms with formToCreate.cta.position set to a value outside [top, bottom, top_and_bottom]. Expect a 400 whose errors.fields contains the single key 'formToCreate.cta.position' (one JSON key containing dots); the emulator emits no such key.
7. Cause 7: fixture amplifyuibuilder-form-label-decorator-update-enum, step task#3. By hand: PATCH .../forms/<id> with labelDecorator outside [required, optional, none]. Expect errors.fields key 'formToUpdate.labelDecorator' (service parameter name), not 'updatedForm.labelDecorator'.
8. Cause 8: fixture amplifyuibuilder-start-codegen-job-react-target-values, step task#3. By hand: POST .../codegen-jobs with codegenJobToCreate.renderConfig.react.target = 'es2017'. Expect the nested intersection->union issue list with one branch per admitted JSTarget value; the emulator emits one flat admitted-value list.
9. All eight replay keys (amplifyuibuilder-codegen-job-app-id-pattern#task#2 plus the seven in Issue-Trace-Ids) must pass before this issue is closed.
