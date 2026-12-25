Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-license-configuration-request-validation
Issue-Step: task#15
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-license-configuration-request-validation
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|ListTagsForResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: 4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0

# license-manager ListTagsForResource refusal message is emulator-authored, not AWS's 'Invalid resource ARN <arn>.'

> _Note: this issue was identified against the code base at commit `4b0bee0e311f30513a8a7fcd88f7e784d2be9ed0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
One net-new wire divergence in the license-manager emulator, on the ListTagsForResource refusal path for a well-formed but non-existent resource ARN. The replay marks this cluster with an empty owned_by, so no open issue covers it. The closest open bundle, '20261215T091432Z-license-manager-license-configuration-reads-omit-consumedlicensesbystoppedinstances-and.md', covers the same FAMILY of defect (its Cause 3 is DeleteLicense answering with the generic 'Invalid value of <member>.' text instead of AWS's wording) but a different operation and a different message template, and it does not carry this step's replay key.

Cause 1 of 1: ListTagsForResource refuses an unknown resource ARN with an emulator-authored message instead of AWS's wording.
AWS: the status and the refusal class are already right - Smithy (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): ListTagsForResource takes ResourceArn as @required String and declares InvalidParameterValueException and ValidationException, both httpError 400, each carrying a single Message member; the replay shows expected and actual status both 400 and no __type divergence. The message itself is recorded behavior only (the model documents no text): the recording shows AWS answering 400 with Message = 'Invalid resource ARN ' + the ResourceArn exactly as the request sent it + '.'. Fixed text: the leading 'Invalid resource ARN ' and the terminating full stop. Variable part: the ResourceArn member, echoed verbatim from the request - in this recording a license-configuration ARN whose lic-... id does not exist, but that literal is an example filling the template, not part of it. AWS does NOT add a separate 'Resource does not exist.' sentence and does not label the identifier with an 'ARN:' prefix.
Emulator: answers 400 with the right class but a three-part, emulator-authored sentence - 'Invalid resource ARN. Resource does not exist. ARN: <the ResourceArn sent>' - which terminates the first clause early, interposes an explanatory sentence AWS never emits, re-labels the identifier, and drops the trailing full stop (replay: "$.Message: value_mismatch (expected 'Invalid resource ARN arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-00000000000000000000000000000000.', got 'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-00000000000000000000000000000000')").
Why: the error message is a requirement, not decoration. A client or conformance test that matches AWS's refusal text, or that parses the offending ARN back out of the message to report which resource has no tags, sees a different prefix, an extra sentence and a differently-delimited identifier, so error handling and log/alert matching that is correct against AWS fails against the emulator. Because the status and error code match, the divergence is invisible until the text is inspected.
Fix: the ListTagsForResource handler's resource-resolution refusal path in the license-manager service crate - its message template must be the single-clause 'Invalid resource ARN <ResourceArn>.' with the request's ResourceArn interpolated, and the emulator's composed 'Resource does not exist. ARN: ...' phrasing must not be used for this refusal. If that phrasing is shared with the other tagging operations (TagResource/UntagResource take the same @required ResourceArn), correct it where it is produced rather than at this one call site.
Traces: license-manager-license-configuration-request-validation#task#15 (the whole cluster; affected_count 1).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, bootstrap_signal=false, 248 steps, 175 passed, 65 mismatched, score 70.6%).

Cause 1 - ListTagsForResource, fixture license-manager-license-configuration-request-validation step task#15: expected status 400, actual status 400 (class matched, no $.__type divergence); verdict mismatch on $.Message only.
  expected: 'Invalid resource ARN arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-00000000000000000000000000000000.'
  actual:   'Invalid resource ARN. Resource does not exist. ARN: arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-00000000000000000000000000000000'
Template decomposition of the expected message: fixed text 'Invalid resource ARN ' + the request's ResourceArn (value from the request; the lic-0...0 id above is one run's filler) + '.'. The actual message's divergences are all structural, not per-run: an early full stop after 'ARN', an added 'Resource does not exist.' sentence, an 'ARN: ' label before the identifier, and no terminating full stop.
Divergence key: service=license-manager|ListTagsForResource|status=400->400|keys=$.Message; owned_by empty, stub_path empty.

Model evidence (services/service-com-amazonaws-licensemanager-awslicensemanager/smithy-model/com-amazonaws-licensemanager-awslicensemanager.json): ListTagsForResource input ResourceArn is @required String; declared errors include InvalidParameterValueException (httpError 400) and ValidationException (httpError 400), each with a single Message member. The model fixes the status and class (both already correct) but not the text, so the wording rests on the recording.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Replay fixture license-manager-license-configuration-request-validation and inspect step task#15 - ListTagsForResource called with a syntactically valid license-configuration ARN whose resource id does not exist in state.
4. Observe the 400 response body: __type matches the recording, but Message is 'Invalid resource ARN. Resource does not exist. ARN: <arn>' instead of 'Invalid resource ARN <arn>.'.
5. After fixing, re-replay that fixture step and confirm the message is the single-clause form with the request's ResourceArn interpolated and a terminating full stop; also exercise TagResource/UntagResource against a non-existent ARN to confirm the shared refusal phrasing was not regressed elsewhere.
