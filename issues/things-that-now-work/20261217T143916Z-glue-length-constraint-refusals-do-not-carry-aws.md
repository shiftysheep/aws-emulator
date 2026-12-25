Issue-Source: trace-sweep-divergence
Issue-Trace: create-session-id-and-description-length-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-session-id-and-description-length-edges glue-create-crawler-name-and-description-length-edges glue-job-name-and-description-length-edges workflow-description-length-bound glue-resource-policy-arn-length-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|CreateSession|4xx->4xx|$.message
Issue-Key: glue|CreateCrawler|4xx->4xx|$.message
Issue-Key: glue|CreateJob|4xx->4xx|$.message
Issue-Key: glue|CreateWorkflow|4xx->4xx|$.message
Issue-Key: glue|GetResourcePolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 37838d1d7c19bfe5900471b47dd8b6091afd3f83

# Glue length-constraint refusals do not carry AWS's validation-error message

> _Note: this issue was identified against the code base at commit `37838d1d7c19bfe5900471b47dd8b6091afd3f83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateSession

## Description
Five net-new causes, all the same shape: a request that overruns a modelled @length bound is correctly refused with HTTP 400, but the emulator writes its own refusal text into the body instead of the message AWS emits for a constraint violation. AWS's text for this error class is a fixed template -- `<n> validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>` -- whose fixed part is the sentence frame and whose variable parts are the count, the rejected value (taken verbatim from the request), the lowerCamel member name of the offending input member, and the member's modelled maximum. In every cause below the status (400) matches and only the message body diverges, so the whole defect is in how the length check formats its message.

Cause 1 of 5: CreateSession with an over-long Description.
AWS: Smithy -- CreateSession.Description targets DescriptionString with @length min 0 / max 2048; CreateSession models InvalidInputException and ValidationException (both httpError 400). The recording pins HTTP 400 with `$.message` = "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 2048", the value being the request's own Description.
Emulator: replays 400 but `$.message` is a value_mismatch -- the body carries emulator-authored text, not the template above.
Why: a client that parses the validation message to learn which member it must shorten (a very common pattern for the `... at '<member>' failed to satisfy constraint ...` form) cannot find the member name or the limit, and the request looks rejected for an unrelated reason.
Fix: the message formatter behind CreateSession's input validation in the glue service crate -- it must render the AWS template rather than a local sentence.
Traces: create-session-id-and-description-length-edges#task#3.

Cause 2 of 5: CreateCrawler with an over-long Description.
AWS: Smithy -- CreateCrawler.Description targets DescriptionString @length 0..2048; CreateCrawler models InvalidInputException (400). Recording: HTTP 400, `$.message` = "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 2048".
Emulator: 400 with a different `$.message` (value_mismatch).
Why: same as cause 1 -- the member and the limit are unrecoverable from the refusal.
Fix: CreateCrawler's input validation / message formatter.
Traces: glue-create-crawler-name-and-description-length-edges#task#7.

Cause 3 of 5: CreateJob with an over-long Description.
AWS: Smithy -- CreateJob.Description targets DescriptionString @length 0..2048; CreateJob models InvalidInputException (400). Recording: HTTP 400, `$.message` = the same "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 2048" template.
Emulator: 400, `$.message` value_mismatch.
Why: same as cause 1.
Fix: CreateJob's input validation / message formatter.
Traces: glue-job-name-and-description-length-edges#task#6.

Cause 4 of 5: CreateWorkflow with an over-long Description.
AWS: Smithy -- CreateWorkflow.Description targets WorkflowDescriptionString @length min 0 / max 120000 (note the bound differs from the 2048 of the Create* ops above, and the message must quote the member's OWN maximum); CreateWorkflow models InvalidInputException (400). Recording: HTTP 400 with the "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: ..." template.
Emulator: 400, `$.message` value_mismatch.
Why: same as cause 1, and a caller cannot distinguish the 120000-char workflow bound from the 2048-char job/crawler bound.
Fix: CreateWorkflow's input validation / message formatter.
Traces: workflow-description-length-bound#task#3.

Cause 5 of 5: GetResourcePolicy with an over-long ResourceArn.
AWS: Smithy -- GetResourcePolicy.ResourceArn targets GlueResourceArn @length min 1 / max 10240 with @pattern ^arn:aws(-(cn|us-gov|iso(-[bef])?))?:glue:; GetResourcePolicy models InvalidInputException and EntityNotFoundException (both 400). Recording: HTTP 400 with `$.message` = "1 validation error detected: Value '<resourceArn>' at '<member>' failed to satisfy constraint: ...", the value being the ARN sent.
Emulator: 400, `$.message` value_mismatch.
Why: a client cannot tell an ARN that is too long from an ARN that names nothing, because the refusal text is not the constraint message.
Fix: GetResourcePolicy's input validation / message formatter.
Traces: glue-resource-policy-arn-length-edge#task#1.

Related open issue, which does NOT own any of these replay keys: 20261217T130719Z-glue-validation-messages-omit-the-offending-value-and.md ("Glue validation messages omit the offending value and misname members") describes the same family of message defects on other operations; all five clusters here came back with an empty owned_by, so they are filed separately and should be closed together with it.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

- create-session-id-and-description-length-edges#task#3 (CreateSession): expected 400 / actual 400; `$.message` value_mismatch -- expected "1 validation error detected: Value 'Interactive ETL session for ledger rollups. ...' at 'description' failed to satisfy constraint: Member must have length less than or equal to 2048" (the repeated sentence is the request's own Description), emulator body differs.
- glue-create-crawler-name-and-description-length-edges#task#7 (CreateCrawler): expected 400 / actual 400; `$.message` value_mismatch -- expected "1 validation error detected: Value 'Crawler over the run's own bucket. ...' at 'description' failed to satisfy constraint: ...".
- glue-job-name-and-description-length-edges#task#6 (CreateJob): expected 400 / actual 400; `$.message` value_mismatch -- expected "1 validation error detected: Value 'Job description one character past its maximum. ...' at 'description' failed to satisfy constraint: ...".
- workflow-description-length-bound#task#3 (CreateWorkflow): expected 400 / actual 400; `$.message` value_mismatch -- expected "1 validation error detected: Value 'Nightly ledger rollup across regional partitions. ...' at 'description' failed to satisfy constraint: ...".
- glue-resource-policy-arn-length-edge#task#1 (GetResourcePolicy): expected 400 / actual 400; `$.message` value_mismatch -- expected "1 validation error detected: Value 'arn:aws:glue:aaaa...' at ... failed to satisfy constraint: ...".

The quoted values above are this recording's filler text; the requirement is the template, with the value, member name and maximum taken from the request and the model.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call glue CreateSession with a valid Id/Role/Command and a Description longer than 2048 characters.
3. Observe HTTP 400 but a `message` that is not "1 validation error detected: Value '<description>' at 'description' failed to satisfy constraint: Member must have length less than or equal to 2048".
4. Repeat with CreateCrawler (Description > 2048), CreateJob (Description > 2048), CreateWorkflow (Description > 120000) and GetResourcePolicy (ResourceArn > 10240); each returns 400 with a non-AWS message.
5. Equivalent replay: replay_wire_corpus and inspect create-session-id-and-description-length-edges#task#3, glue-create-crawler-name-and-description-length-edges#task#7, glue-job-name-and-description-length-edges#task#6, workflow-description-length-bound#task#3 and glue-resource-policy-arn-length-edge#task#1.
