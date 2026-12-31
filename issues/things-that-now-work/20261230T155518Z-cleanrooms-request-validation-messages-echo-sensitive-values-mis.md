Issue-Source: trace-sweep-divergence
Issue-Trace: analysis-template-parameter-name-length-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: analysis-template-parameter-name-length-bound batch-get-schema-alias-length-bound batch-get-schema-alias-pattern cleanrooms-batch-schema-analysis-rule-request-count-bound cleanrooms-configured-table-snowflake-table-name-length intermediate-table-template-arn-pattern
Issue-Shape-Id: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Key: cleanrooms|CreateAnalysisTemplate|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|CreateAnalysisTemplate|4xx->4xx|$.message
Issue-Key: cleanrooms|BatchGetSchema|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|BatchGetSchema|4xx->4xx|$.message
Issue-Key: cleanrooms|BatchGetSchemaAnalysisRule|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|BatchGetSchemaAnalysisRule|4xx->4xx|$.message
Issue-Key: cleanrooms|CreateConfiguredTable|4xx->4xx|$.message
Issue-Key: cleanrooms|CreateConfiguredTable|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|CreateIntermediateTable|4xx->4xx|$.fieldList[*].message
Issue-Key: cleanrooms|CreateIntermediateTable|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Trace-Services: com.amazonaws.cleanrooms#AWSBastionControlPlaneServiceLambda
Issue-Commit: 9ff057a74ae3658fca18c5526f1f4ccf51654ae2

# cleanrooms request-validation messages echo sensitive values, mis-aggregate multiple violations and misorder fieldList

> _Note: this issue was identified against the code base at commit `9ff057a74ae3658fca18c5526f1f4ccf51654ae2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAnalysisTemplate

## Description
The cleanrooms ValidationException renderer diverges from AWS in four independent ways: it echoes the offending value for members AWS redacts, it uses the singular/semicolon aggregation form where AWS uses the plural/bracketed form, it renders a constrained list's violation at the element path instead of at the list path with the combined constraint set, and it emits the per-member fieldList entries in the wrong order. Status (400) and error code (ValidationException, x-amzn-errortype ValidationException) are correct in every case; only the `message` and `fieldList[].message` text diverge. There are SEVEN causes in this bundle and all seven must be closed.

Cause 1 of 7 — CreateAnalysisTemplate, value echoed for a sensitive member (max length).
AWS: Smithy: CreateAnalysisTemplate.analysisParameters -> AnalysisParameterList of AnalysisParameter, which carries @sensitive; AnalysisParameter.name -> ParameterName @length(min 1, max 100) @pattern ^[0-9a-zA-Z_]+$; error ValidationException (httpError 400). Because the member is sensitive, AWS omits the value from the constraint message and words it with the fixed text `Value at '<path>' failed to satisfy constraint: Member must have length less than or equal to <max>`, where `<path>` (`analysisParameters.1.member.name`) and `<max>` (100) are the only variable parts, taken from the request path and the model's constraint. The envelope is `The following request parameter is invalid: <fieldList message>.`
Emulator: emits `Value '<the submitted parameter name>' at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 100` in both `$.fieldList[0].message` and `$.message`, i.e. it interpolates the value AWS suppresses.
Why: a client that logs or surfaces the ValidationException now leaks the sensitive analysis-parameter value, and any client matching AWS's exact message text fails to match.
Fix: the shared request-validation message formatter for cleanrooms — it must suppress the `Value '<x>' ` prefix when the member (or an enclosing shape) is @sensitive.
Traces: analysis-template-parameter-name-length-bound#task#3.

Cause 2 of 7 — CreateAnalysisTemplate, multiple violations on one sensitive member are aggregated in the wrong form.
AWS: same model facts as Cause 1 (min 1 and pattern ^[0-9a-zA-Z_]+$ both violated by an empty name). When more than one field violation is present AWS switches the envelope to the plural, bracketed, comma-joined form: `The following request parameters are invalid: [<msg1>, <msg2>].` and each `fieldList[].message` again omits the value: `Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1` and `... Member must satisfy regular expression pattern: [0-9a-zA-Z_]+`. Fixed text: `The following request parameters are invalid: [`, `, `, `].`; variable parts: the member paths, the limits and the pattern, all from the request and the model.
Emulator: keeps the singular envelope and joins with `; ` — `The following request parameter is invalid: Value '' at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at ... pattern: [0-9a-zA-Z_]+.` — and still echoes the value.
Why: clients that split the envelope on AWS's bracketed list to recover the individual violations get one opaque string instead of a list.
Fix: the same validation message formatter — pluralise the envelope and use the `[a, b]` join whenever fieldList has more than one entry.
Traces: analysis-template-parameter-name-length-bound#task#5.

Cause 3 of 7 — BatchGetSchema, a list-member constraint is reported at the element path instead of the list path.
AWS: Smithy: BatchGetSchema.names -> TableAliasList @length(min 1, max 25), member TableAlias @length(max 128) @pattern ^[a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?$; error ValidationException (400). A member-level violation inside the list is reported ONCE at the LIST path with the whole list as the value and the member's entire constraint set collapsed into one bracketed clause: `Value '[<element>, ...]' at 'names' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: <pattern>, Member must not be null]`, with `fieldList[0].name` = `names`. Fixed text is everything but the rendered list value and the pattern.
Emulator: reports `Value '<element>' at 'names.1.member' failed to satisfy constraint: Member must have length less than or equal to 128` — element path, single constraint, scalar value — and the envelope repeats that text.
Why: a client reading `fieldList[].name` to highlight the offending input parameter is pointed at a synthetic `names.1.member` path that is not an API input parameter, and never learns the full constraint set AWS reports.
Fix: the list-constraint branch of the request validator/serializer for cleanrooms list inputs.
Traces: batch-get-schema-alias-length-bound#task#4 (cluster also covers batch-get-schema-alias-pattern#task#3 and #task#5).

Cause 4 of 7 — BatchGetSchemaAnalysisRule, a too-long list renders as an item count instead of its elements.
AWS: Smithy: BatchGetSchemaAnalysisRule.schemaAnalysisRuleRequests -> SchemaAnalysisRuleRequestList @length(min 1, max 25); error ValidationException (400). When the list exceeds 25, AWS renders the value as the list's element-by-element string form — `[SchemaAnalysisRuleRequest(name=<name>, type=<type>), ...]` for every submitted element, in request order — then `at 'schemaAnalysisRuleRequests' failed to satisfy constraint: Member must have length less than or equal to 25`. Fixed text: the structure name, the `name=`/`type=` labels and the constraint clause; the names, types and element count come from the request.
Emulator: renders the value as `'26 items'`, i.e. a count placeholder, in both `$.fieldList[0].message` and `$.message`.
Why: the message no longer tells the caller which elements it sent, which is the whole content of this message on AWS.
Fix: the value-rendering helper used by the validation message formatter for list-typed inputs.
Traces: cleanrooms-batch-schema-analysis-rule-request-count-bound#task#4.

Cause 5 of 7 — CreateConfiguredTable, two violations aggregated in the singular form.
AWS: Smithy: CreateConfiguredTable.tableReference -> SnowflakeTableReference.secretArn @pattern ^arn:aws:secretsmanager:[a-z]{2}-[a-z]+-[0-9]:\d{12}:secret:.*$ and .tableName -> SnowflakeTableName @length(min 1, max 256) @pattern ^[\p{L}\p{M}\p{N}\p{Pc}\p{Pd}\p{Zs}]+$; error ValidationException (400). Two violations therefore take the plural bracketed envelope `The following request parameters are invalid: [<msg1>, <msg2>].` (same fixed text as Cause 2).
Emulator: `The following request parameter is invalid: <msg1>; <msg2>.` — singular envelope, `; ` join. The individual fieldList messages match here; only the envelope diverges.
Why: same as Cause 2 — the envelope is not parseable as AWS's list.
Fix: the validation message formatter's envelope selection.
Traces: cleanrooms-configured-table-snowflake-table-name-length#task#2.

Cause 6 of 7 — CreateConfiguredTable, fieldList entries for one member emitted in the wrong order.
AWS: for the same member (`tableReference.snowflake.tableName`) violating both its @pattern and its @length(min 1), AWS emits the PATTERN violation before the minimum-length violation, and the plural envelope lists them in that same order.
Emulator: emits the minimum-length violation first and the pattern violation second ($.fieldList[1] and $.fieldList[2] are swapped relative to the recording), and the envelope repeats the swapped order on top of the singular-form defect of Cause 5.
Why: a client that reads `fieldList[0]`/`fieldList[1]` positionally, or diffs the envelope string, sees a different primary violation than AWS reports.
Fix: the ordering of emitted constraint violations in the request validator (pattern before length-min for a single member).
Traces: cleanrooms-configured-table-snowflake-table-name-length#task#3.

Cause 7 of 7 — CreateIntermediateTable, value echoed for a sensitive ARN member.
AWS: the analysis-template ARN is validated against @pattern arn:aws[-a-z]*:cleanrooms:[\w]{2}-[\w]{4,9}-[\d]:[\d]{12}:membership/[\d\w-]+/analysistemplate/[\d\w-]+; the member sits under sqlParameters, which cleanrooms marks @sensitive (cf. StartProtectedQuery.sqlParameters @sensitive in the model), so AWS omits the value: `Value at 'populationAnalysisConfiguration.sqlParameters.analysisTemplateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>`, with the singular envelope `The following request parameter is invalid: <msg>.` Variable parts: the member path and the pattern.
Emulator: interpolates the submitted ARN — `Value '<arn>' at 'populationAnalysisConfiguration.sqlParameters.analysisTemplateArn' failed to satisfy constraint: ...` — in both `$.fieldList[0].message` and `$.message`.
Why: same leak as Cause 1, on a member carrying account id and membership id.
Fix: the sensitive-member suppression in the validation message formatter, applied to nested members under a sensitive parent shape.
Traces: intermediate-table-template-arn-pattern#task#4.

Related but NOT covering these: the open issue 20261230T032905Z-cleanroomsml-resource-resolution-refusals-are-preempted-by-input.md reports a similar member-path rendering defect for cleanroomsml; it carries no cleanrooms replay key and does not cover these steps.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (60 fixtures, 919 steps, 42 mismatched).

Cause 1 — analysis-template-parameter-name-length-bound#task#3, CreateAnalysisTemplate, 400 vs 400:
  $.fieldList[0].message expected "Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 100"
  got "Value 'threshold_vvvv…(101 chars)' at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 100"
  $.message expected "The following request parameter is invalid: Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 100."

Cause 2 — analysis-template-parameter-name-length-bound#task#5, 400 vs 400:
  $.message expected "The following request parameters are invalid: [Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1, Value at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-zA-Z_]+]."
  got "The following request parameter is invalid: Value '' at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'analysisParameters.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-zA-Z_]+."

Cause 3 — batch-get-schema-alias-length-bound#task#4, BatchGetSchema, 400 vs 400:
  $.fieldList[0].message expected "Value '[sss…(129 chars)]' at 'names' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [a-zA-Z0-9_](([a-zA-Z0-9_ ]+-)*([a-zA-Z0-9_ ]+))?, Member must not be null]"
  got "Value 'sss…(129 chars)' at 'names.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"
  (same divergence_key also produced by batch-get-schema-alias-pattern#task#3 and #task#5)

Cause 4 — cleanrooms-batch-schema-analysis-rule-request-count-bound#task#4, 400 vs 400:
  $.fieldList[0].message expected "Value '[SchemaAnalysisRuleRequest(name=absent_alias_01, type=AGGREGATION), … (26 elements)]' at 'schemaAnalysisRuleRequests' failed to satisfy constraint: Member must have length less than or equal to 25"
  got "Value '26 items' at 'schemaAnalysisRuleRequests' failed to satisfy constraint: Member must have length less than or equal to 25"

Cause 5 — cleanrooms-configured-table-snowflake-table-name-length#task#2, 400 vs 400:
  $.message expected "The following request parameters are invalid: [<secretArn pattern msg>, <tableName max-length msg>]."
  got "The following request parameter is invalid: <secretArn pattern msg>; <tableName max-length msg>."

Cause 6 — cleanrooms-configured-table-snowflake-table-name-length#task#3, 400 vs 400:
  $.fieldList[1].message expected the tableName @pattern violation, got the tableName min-length violation
  $.fieldList[2].message expected the tableName min-length violation, got the tableName @pattern violation
  $.message expected the plural bracketed envelope in pattern-then-min order

Cause 7 — intermediate-table-template-arn-pattern#task#4, CreateIntermediateTable, 400 vs 400:
  $.fieldList[0].message expected "Value at 'populationAnalysisConfiguration.sqlParameters.analysisTemplateArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z]*:cleanrooms:…"
  got the same text with "Value '<submitted membership/template ARN>' at …" prefixed.

## Steps to Reproduce
Replay fixture analysis-template-parameter-name-length-bound step task#3 against the emulator (the representative). For the other six causes replay, in order: analysis-template-parameter-name-length-bound#task#5; batch-get-schema-alias-length-bound#task#4; cleanrooms-batch-schema-analysis-rule-request-count-bound#task#4; cleanrooms-configured-table-snowflake-table-name-length#task#2; cleanrooms-configured-table-snowflake-table-name-length#task#3; intermediate-table-template-arn-pattern#task#4. Each step sends the recorded request to the cleanrooms endpoint and compares the 400 ValidationException body; compare $.message, $.fieldList[*].name and $.fieldList[*].message (including entry order) against the recording.
