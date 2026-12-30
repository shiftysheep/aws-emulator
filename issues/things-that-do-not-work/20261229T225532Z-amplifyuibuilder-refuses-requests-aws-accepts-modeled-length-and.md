Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced amplifyuibuilder-theme-name-length-bounds amplifyuibuilder-update-theme-name-length-bounds amplifyuibuilder-list-codegen-jobs-max-results-unenforced amplifyuibuilder-tag-resource-value-length-bounds
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.appId
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.bindingProperties
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.componentType
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.createdAt
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.environmentName
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.id
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.name
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.overrides
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.properties
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.schemaVersion
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|$.variants
Issue-Key: amplifyuibuilder|CreateComponent|2xx->4xx|status
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realEmpty11844811"]
Issue-Key: amplifyuibuilder|ListComponents|2xx->2xx|$.entities[name="Sim2realOver455f9902"]
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.appId
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.createdAt
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.environmentName
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.id
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.name
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|$.values
Issue-Key: amplifyuibuilder|CreateTheme|2xx->4xx|status
Issue-Key: amplifyuibuilder|UpdateTheme|2xx->4xx|$.id
Issue-Key: amplifyuibuilder|UpdateTheme|2xx->4xx|$.name
Issue-Key: amplifyuibuilder|UpdateTheme|2xx->4xx|$.tags
Issue-Key: amplifyuibuilder|UpdateTheme|2xx->4xx|$.values
Issue-Key: amplifyuibuilder|UpdateTheme|2xx->4xx|status
Issue-Key: amplifyuibuilder|GetTheme|2xx->2xx|$.name
Issue-Key: amplifyuibuilder|ListCodegenJobs|2xx->4xx|$.entities
Issue-Key: amplifyuibuilder|ListCodegenJobs|2xx->4xx|status
Issue-Key: amplifyuibuilder|TagResource|2xx->4xx|$
Issue-Key: amplifyuibuilder|TagResource|2xx->4xx|status
Issue-Key: amplifyuibuilder|ListTagsForResource|2xx->2xx|$.tags.blank
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# amplifyuibuilder refuses requests AWS accepts: modeled length and range bounds enforced where the recording shows none

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponent

## Description
This issue bundles 8 causes, all of one fault: the service's request-validation layer enforces modeled @length/@range upper and lower bounds on members that the recorded AWS frontend does not enforce, so requests AWS admits are answered 400, and the reads that follow then observe state AWS would have.

Cause 1 of 8 — CreateComponent rejects a componentType one character past the modeled maximum (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#4; cluster also covers task#5).
AWS: CreateComponent binds componentToCreate as the @httpPayload (Smithy: CreateComponent POST /app/{appId}/environment/{environmentName}/components, success 200, errors InvalidParameterException 400 / ResourceConflictException 409 / ServiceQuotaExceededException 402; CreateComponentData.componentType @required -> ComponentType, @length min 1 max 255). Recorded behavior only: the recording shows the fronting layer does NOT reject a componentType longer than that modeled maximum — the step is answered HTTP 200 with the created Component echoing the submitted name, componentType, properties, variants, overrides, bindingProperties and schemaVersion plus the server-assigned id, appId, environmentName and createdAt.
Emulator: HTTP 400; no entity at all (the replay reports status expected 200 / actual 400 and every member of the Component body — name, componentType, properties, variants, overrides, bindingProperties, schemaVersion, id, appId, environmentName, createdAt — missing).
Why: a client that imports components from a design source (Figma) whose type strings run long has the create refused outright where AWS stores it, so the import aborts and no component exists to read, update or export.
Fix: CreateComponent's request-validation step in this service's validation layer (not the handler, not the serializer) — the body-member length check that is applied to componentType must not reject what the recorded frontend admits.

Cause 2 of 8 — ListComponents omits the components whose creates cause 1 refused (fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8).
AWS: ListComponents GET .../components returns @required entities, one ComponentSummary per component in the app/environment, each with id, name, appId, environmentName, createdAt, modifiedAt and componentType.
Emulator: the listing is HTTP 200 but is missing the summary for BOTH components the fixture created — the one with the long componentType and the one with an empty-string componentType — because both creates were refused.
Why: this is the state consequence of cause 1: a caller enumerating its components sees a short listing and concludes the entities do not exist.
Fix: follows from cause 1 (creation state); no separate change in ListComponents is expected once the create is admitted.

Cause 3 of 8 — CreateTheme rejects a theme name one character past the modeled maximum (fixture amplifyuibuilder-theme-name-length-bounds, step task#6).
AWS: CreateThemeData.name @required -> ThemeName, @length min 1 max 255 (Smithy: CreateTheme POST .../themes, success 200). Recorded behavior only: a name past that maximum is accepted, answered HTTP 200 with the Theme echoing name and values and carrying id, appId, environmentName and createdAt.
Emulator: HTTP 400 with no entity (status expected 200 / actual 400; name, values, id, appId, environmentName, createdAt all missing).
Why: theme creation fails for any name the emulator deems too long, so the app has no theme to apply or update.
Fix: CreateTheme's request validation — the ThemeName length check.

Cause 4 of 8 — UpdateTheme rejects the same over-long name (fixture amplifyuibuilder-update-theme-name-length-bounds, step task#5).
AWS: UpdateThemeData.name -> ThemeName, @length min 1 max 255, optional (Smithy: UpdateTheme PATCH .../themes/{id}, success 200, errors InvalidParameterException 400 / ResourceConflictException 409 / InternalServerException 500). Recorded behavior only: the rename past that maximum is accepted and answered HTTP 200 with the updated Theme (id, name, values, tags).
Emulator: HTTP 400; id, name, values and tags all absent.
Why: the rename silently does not happen; the caller's next read still shows the previous name (see cause 5).
Fix: UpdateTheme's request validation — the same ThemeName length check.

Cause 5 of 8 — GetTheme serves the pre-update name because the update in cause 4 was refused (fixture amplifyuibuilder-update-theme-name-length-bounds, steps task#6 and task#8).
AWS: GetTheme GET .../themes/{id} returns the Theme as last written, so after the accepted rename its name is the name the update submitted.
Emulator: HTTP 200, but $.name is the shorter name written by the earlier accepted update, one character short of the name the refused update carried — i.e. the read is consistent with the emulator's own refusal, not with AWS's state.
Why: read-after-write diverges: a caller that renames and then reads back gets the stale name with no error anywhere in the sequence apart from the 400 of cause 4.
Fix: follows from cause 4 (theme state); no separate GetTheme change expected.

Cause 6 of 8 — ListCodegenJobs rejects a maxResults outside the modeled range (fixture amplifyuibuilder-list-codegen-jobs-max-results-unenforced, step task#6; cluster also covers task#7).
AWS: maxResults is bound to the query string and targets ListCodegenJobsLimit, @range min 1 max 100, default 100 (Smithy: ListCodegenJobs GET .../codegen-jobs, @paginated inputToken nextToken / pageSize maxResults / items entities, success 200, errors InvalidParameterException 400 / ThrottlingException 429). Recorded behavior only: a maxResults outside that range is NOT refused — the step is answered HTTP 200 with the @required entities list carrying the app's CodegenJobSummary rows (id, appId, environmentName, createdAt, modifiedAt).
Emulator: HTTP 400 and no entities member at all.
Why: a paginating client that passes a page size the service tolerates gets its listing refused instead of a page, so codegen jobs cannot be enumerated at all.
Fix: the ListCodegenJobs query-parameter validation — the maxResults range check.

Cause 7 of 8 — TagResource rejects an empty tag value that AWS stores (fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#6).
AWS: TagResource POST /tags/{resourceArn} takes @required tags -> Tags, a map whose value targets TagValue @length min 1 max 256. The recorded refusal for an OVER-long value (same fixture, step task#5 — see the companion refusal-wording issue) spells the map-value constraint as "[Member must have length less than or equal to 256, Member must have length greater than or equal to 0]", i.e. the enforced lower bound is 0, not the modeled 1; and the recording for an EMPTY tag value is HTTP 204 with an empty JSON body ({}) — the tag is stored.
Emulator: HTTP 400 with body {"message":"1 validation error detected: Value '' at 'tags.<key>' failed to satisfy constraint: Member must have length greater than or equal to 1"} instead of the 204 and the empty body.
Why: tagging with an empty-string value — which AWS accepts and which automation emits for presence-only tags — fails, and no tag is written.
Fix: the TagResource request validation — drop the TagValue minimum-length refusal so an empty value is admitted and stored (the enforced lower bound is 0).

Cause 8 of 8 — ListTagsForResource does not report the empty-valued tag (fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#7).
AWS: ListTagsForResource GET /tags/{resourceArn} returns @required tags -> Tags containing every stored key, including one whose value is the empty string.
Emulator: HTTP 200 but the key tagged with the empty value is absent from $.tags entirely.
Why: the state consequence of cause 7 — the caller cannot see a tag AWS would have stored.
Fix: follows from cause 7 (tag state).

Related but NOT covering: no open issue carries these replay keys (every cluster reports owned_by [] and stub_path "").

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false, 186/234 steps passed). Eight divergence clusters, all verdict "mismatch", none owned (owned_by []) and none stubbed (stub_path ""):

1. service=amplifyuibuilder|CreateComponent|status=200->400 — fixture amplifyuibuilder-create-component-type-length-unenforced, step task#4 (affected_count 2: task#4, task#5)
   detail: status: expected 200, got 400; $.name missing (expected the submitted component name, got None); $.componentType missing (expected the submitted 256-character type string, got None); $.properties, $.variants, $.overrides, $.bindingProperties, $.schemaVersion, $.id, $.appId, $.environmentName, $.createdAt all missing.

2. service=amplifyuibuilder|ListComponents|status=200->200 — fixture amplifyuibuilder-create-component-type-length-unenforced, step task#8
   detail: $.entities[name="<empty-type component>"] missing (expected a ComponentSummary with id/name/appId/environmentName/createdAt/modifiedAt, got None); $.entities[name="<long-type component>"] missing (expected the same plus componentType, got None).

3. service=amplifyuibuilder|CreateTheme|status=200->400 — fixture amplifyuibuilder-theme-name-length-bounds, step task#6
   detail: status: expected 200, got 400; $.name, $.values, $.id, $.appId, $.environmentName, $.createdAt all missing. Expected $.name is a theme name one character past ThemeName's modeled 255 maximum; expected $.values is the submitted ThemeValuesList.

4. service=amplifyuibuilder|UpdateTheme|status=200->400 — fixture amplifyuibuilder-update-theme-name-length-bounds, step task#5
   detail: status: expected 200, got 400; $.id, $.name, $.values, $.tags all missing.

5. service=amplifyuibuilder|GetTheme|status=200->200 — fixture amplifyuibuilder-update-theme-name-length-bounds, step task#6 (affected_count 2: task#6, task#8)
   detail: $.name: value_mismatch — expected the name submitted by the update of cause 4, got that same name minus its final character (the name written by the earlier, shorter, accepted update).

6. service=amplifyuibuilder|ListCodegenJobs|status=200->400 — fixture amplifyuibuilder-list-codegen-jobs-max-results-unenforced, step task#6 (affected_count 2: task#6, task#7)
   detail: status: expected 200, got 400; $.entities missing (expected a one-row CodegenJobSummaryList with id/appId/environmentName/createdAt/modifiedAt, got None).

7. service=amplifyuibuilder|TagResource|status=204->400 — fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#6
   detail: status: expected 204, got 400; $: value_mismatch (expected {}, got {"message": "1 validation error detected: Value '' at 'tags.blank' failed to satisfy constraint: Member must have length greater than or equal to 1"}).

8. service=amplifyuibuilder|ListTagsForResource|status=200->200 — fixture amplifyuibuilder-tag-resource-value-length-bounds, step task#7
   detail: $.tags.<empty-valued key>: missing (expected '', got None).

Model (smithy_query on services/service-com-amazonaws-amplifyuibuilder-amplifyuibuilder/smithy-model/com-amazonaws-amplifyuibuilder-amplifyuibuilder.json):
  - ComponentType: string, @length min 1 max 255; CreateComponentData.componentType @required -> ComponentType.
  - ThemeName: string, @length min 1 max 255; CreateThemeData.name @required -> ThemeName; UpdateThemeData.name (optional) -> ThemeName.
  - ListCodegenJobs.maxResults -> ListCodegenJobsLimit, @httpQuery maxResults, default 100, @range min 1 max 100.
  - Tags: map<TagKey, TagValue>; TagValue @length min 1 max 256; TagResource.tags @required; TagResource POST /tags/{resourceArn} (modeled success code 200, defaulted — the recording answers 204).
  - CreateComponent/CreateTheme/UpdateTheme/ListCodegenJobs/TagResource all model InvalidParameterException with httpError 400 as their only length-related client error; none of the recorded ACCEPTANCES above is a modeled refusal, so the non-enforcement is recorded behavior only.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Cause 1/2: fixture amplifyuibuilder-create-component-type-length-unenforced, steps task#4, task#5, task#8. By hand: POST /app/<appId>/environment/<env>/components with componentToCreate.componentType one character longer than 255 (all other required members well-formed). Expect HTTP 200 and the created Component; the emulator answers 400. Then GET /app/<appId>/environment/<env>/components and observe the component missing from entities.
3. Cause 3: fixture amplifyuibuilder-theme-name-length-bounds, step task#6. By hand: POST /app/<appId>/environment/<env>/themes with themeToCreate.name one character longer than 255. Expect 200 + Theme; the emulator answers 400.
4. Cause 4/5: fixture amplifyuibuilder-update-theme-name-length-bounds, steps task#5, task#6, task#8. By hand: create a theme, PATCH .../themes/<id> with updatedTheme.name one character longer than 255 (expect 200 + updated Theme; the emulator answers 400), then GET .../themes/<id> and observe the name is the previous, shorter one.
5. Cause 6: fixture amplifyuibuilder-list-codegen-jobs-max-results-unenforced, steps task#6, task#7. By hand: GET /app/<appId>/environment/<env>/codegen-jobs?maxResults=<value outside 1..100>. Expect 200 with entities; the emulator answers 400.
6. Cause 7/8: fixture amplifyuibuilder-tag-resource-value-length-bounds, steps task#6, task#7. By hand: POST /tags/<resourceArn> with tags {"blank": ""}. Expect HTTP 204 with an empty body; the emulator answers 400 with a "Member must have length greater than or equal to 1" validation document. Then GET /tags/<resourceArn> and observe the key absent from tags.
7. All eight steps must pass on re-replay before this issue is closed — the replay keys are amplifyuibuilder-create-component-type-length-unenforced#task#4 (representative) plus the seven listed in Issue-Trace-Ids.
