Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-tag-lifecycle
Issue-Step: task#14
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-tag-lifecycle
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: license-manager|TagResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 3ae700f186fd891b703f5cf2cde43ea081c681f1

# license-manager tagging refusals reword the not-found message for a license ARN

> _Note: this issue was identified against the code base at commit `3ae700f186fd891b703f5cf2cde43ea081c681f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Two net-new wire divergences in the license-manager emulator, both on the shared tag-plane refusal path for a well-formed license ARN (arn:<partition>:license-manager::<account>:license:l-<id>) that resolves to no license in state. The status (400) and the error class are already correct in both; only the Message text diverges, and it diverges the SAME way on both operations, so this is one shared message template emitted from one place and exercised twice. Both causes must be closed.

NOTE ON A RESOLVED ISSUE THAT DOES NOT COVER THIS: the resolved issue '20261217T022435Z-license-manager-listtagsforresource-refusal-message-is-emulator-authored.md' asserted the single-clause form 'Invalid resource ARN <arn>.' for ListTagsForResource against a non-existent license-CONFIGURATION ARN (arn:aws:license-manager:us-west-2:...:license-configuration:lic-...). That form has evidently been applied to the whole tagging refusal path, which is what these two steps now diverge on: for a license ARN the recording shows the two-sentence form instead. A resolved issue never covers a live failure, and the open license-manager issue '20261220T123229Z-license-manager-listresourceinventory-omits-nexttoken-and-authors-its.md' is the same family of emulator-authored refusal text but for ListResourceInventory and carries neither of these replay keys.

Cause 1 of 2: ListTagsForResource on a non-existent license ARN emits the license-configuration wording (fixture license-manager-license-tag-lifecycle, step task#14).
AWS: the status and class are fixed by the model and already match - Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): ListTagsForResource input {ResourceArn: String @required}, output {Tags: TagList}, declared errors AccessDeniedException (401), AuthorizationException (403), InvalidParameterValueException (400), RateLimitExceededException (429), ServerInternalException (500), ValidationException (400); each 400-class error carries a single Message member. The message text is recorded behavior only (the model documents no text). The recording shows AWS refusing a syntactically valid license ARN that names no existing license with HTTP 400 and Message = 'Invalid resource ARN. Resource does not exist. ARN: ' + the ResourceArn echoed verbatim from the request. Reading that as a template: the fixed text is the two sentences 'Invalid resource ARN. Resource does not exist. ARN: ', with no terminating full stop after the identifier; the only variable part is the ResourceArn copied from the request - in this recording 'arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32', which is one run's filler and is NOT part of the requirement.
Emulator: answers HTTP 400 with the right class but the single-clause sentence 'Invalid resource ARN ' + the ResourceArn + '.' (replay detail: "$.Message: value_mismatch (expected 'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32', got 'Invalid resource ARN arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32.')"). It collapses AWS's two sentences into one, drops the 'Resource does not exist.' sentence and the 'ARN: ' label, and appends a full stop AWS does not emit here.
Why: the error message is a requirement of the error class, not decoration. A client that matches AWS's refusal text, or that parses the offending ARN back out of the message by splitting on the 'ARN: ' label, sees different fixed text and a differently delimited identifier, so error handling, log search and conformance assertions that are correct against AWS fail against the emulator. Because the status and the error code match, nothing surfaces the divergence until the text itself is inspected.
Fix: the license-manager tag-plane refusal path - the place that words the 'resource ARN does not resolve' refusal shared by ListTagsForResource/TagResource/UntagResource. Its template for a license ARN must be the two-sentence fixed text 'Invalid resource ARN. Resource does not exist. ARN: ' followed by the request's ResourceArn with no trailing full stop. If the license-configuration refusal genuinely uses the other single-clause wording (see the resolved issue above), the two forms must be selected per refusal rather than one wording being applied to the whole path.
Traces: license-manager-license-tag-lifecycle#task#14 (whole cluster; affected_count 1).

Cause 2 of 2: TagResource on the same non-existent license ARN emits the same wrong wording (fixture license-manager-license-tag-lifecycle, step task#15).
AWS: Smithy: TagResource input {ResourceArn: String @required, Tags: TagList @required}, empty output, same declared error set (InvalidParameterValueException 400, ValidationException 400, each with a single Message). Message text is recorded behavior only; the recording shows the identical refusal for a license ARN that names no existing license: HTTP 400 with Message = fixed text 'Invalid resource ARN. Resource does not exist. ARN: ' + the request's ResourceArn, no terminating full stop. The write operation refuses exactly as the read does.
Emulator: HTTP 400 with the right class and the single-clause 'Invalid resource ARN <ResourceArn>.' form (replay detail: "$.Message: value_mismatch (expected 'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32', got 'Invalid resource ARN arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32.')").
Why: a caller tagging a license that was deleted or mistyped gets a refusal whose text no AWS runbook, alarm pattern or SDK-level error matcher recognises; retry/remediation logic keyed on AWS's wording does not fire. It also means the read and the write refuse with the same wrong text, so a client cannot distinguish by text either.
Fix: the same shared tag-plane refusal wording as Cause 1 - correct it where the message is produced, not at each of the two call sites, and confirm UntagResource (same @required ResourceArn) answers the corrected text too.
Traces: license-manager-license-tag-lifecycle#task#15 (whole cluster; affected_count 1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, /__admin/health 200 and the data listener accepting; 248 steps total, 204 passed, 36 mismatched, 8 blocked, score 82.3%). Both clusters report stub_path empty and owned_by empty, so neither is covered by an unimplemented-operation issue or by an open issue carrying its replay key.

Cause 1 - divergence_key service=license-manager|ListTagsForResource|status=400->400|keys=$.Message
  fixture_id: license-manager-license-tag-lifecycle, step_key: task#14
  verdict: mismatch; expected_status 400, actual_status 400 (class matched, no $.__type divergence); affected_count 1
  detail: $.Message: value_mismatch (expected 'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32', got 'Invalid resource ARN arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32.')

Cause 2 - divergence_key service=license-manager|TagResource|status=400->400|keys=$.Message
  fixture_id: license-manager-license-tag-lifecycle, step_key: task#15
  verdict: mismatch; expected_status 400, actual_status 400; affected_count 1
  detail: $.Message: value_mismatch (expected 'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32', got 'Invalid resource ARN arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32.')

Template decomposition (identical for both causes):
  Required (AWS): fixed text 'Invalid resource ARN. Resource does not exist. ARN: ' + the request's ResourceArn, verbatim, with NO trailing full stop.
  Served (emulator): fixed text 'Invalid resource ARN ' + the request's ResourceArn + '.'.
  The ARN literal above (arn:aws:license-manager::000000000000:license:l-45f59376529693d1588b10ee4b409e32) is this run's request value filling the variable slot - the account id and the l-<hex> license id are per-run and are not part of the requirement. Every other difference (the missing second sentence, the missing 'ARN: ' label, the added full stop) is structural fixed text.

Model evidence (smithy_query, services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json):
  ListTagsForResource: input {ResourceArn: String @required} -> output {Tags: TagList}; errors AccessDeniedException(401), AuthorizationException(403), InvalidParameterValueException(400), RateLimitExceededException(429), ServerInternalException(500), ValidationException(400).
  TagResource: input {ResourceArn: String @required, Tags: TagList @required} -> empty output; same error set.
  The model fixes the 400 status and the client error class (both already correct on the wire) but documents no message text, so the wording rests on the recording.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout; confirm /__admin/health answers 200.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus) and replay fixture license-manager-license-tag-lifecycle.
3. Cause 1 - at step task#14, call license-manager ListTagsForResource with ResourceArn set to a syntactically valid license ARN (arn:<partition>:license-manager::<account>:license:l-<hex>) for a license that does not exist in state. Observe HTTP 400 with the correct error class but Message 'Invalid resource ARN <arn>.' instead of AWS's 'Invalid resource ARN. Resource does not exist. ARN: <arn>'.
4. Cause 2 - at step task#15, call TagResource with the same non-existent license ARN and any Tags list. Observe the identical wrong Message on the write path.
5. Both steps report verdict=mismatch on $.Message only, with expected_status == actual_status == 400.
6. After fixing, re-replay license-manager-license-tag-lifecycle#task#14 and #task#15 and confirm the Message is the two-sentence form with the request's ResourceArn interpolated after 'ARN: ' and no trailing full stop; also re-replay license-manager-license-configuration-request-validation to confirm the license-configuration refusal wording covered by the resolved issue 20261217T022435Z was not regressed, and exercise UntagResource against a non-existent license ARN to confirm the shared wording is corrected where it is produced.
