Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied
Issue-Key: bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected|run#19|AssertionError|assert (code, shown) == (
Issue-Key: bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected|run#9|AssertionError|assert (code, shown) == (
Issue-Key: bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected|run#19|AssertionError|assert got == (
Issue-Key: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied|run#37|AssertionError|assert envelope == (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# bedrock-agentcore: S3-sourced browser assets are refused with generic messages instead of AWS's wording (4 causes)

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
Four net-new root causes in how bedrock-agentcore reports refusals for assets it fetches from Amazon S3. All four are message-text/shape divergences on refusals the emulator otherwise classifies correctly (ValidationException / runtimeClientError), so a client that matches on AWS's documented wording never recognises them.

Cause 1 of 4: StartBrowserSession extension the caller may not read — refusal message is truncated.
AWS: StartBrowserSession fetches each `extensions[].location.s3` zip with the CALLER's credentials; when a bucket policy denies that caller s3:GetObject on the zip, the call is refused with the modeled `ValidationException` (Smithy: StartBrowserSession errors include ValidationException, httpError 400) and the message "Access denied to S3 object - bucket: <bucket>, key: <key>. Verify that the caller has permission to access this bucket and is the bucket owner." Fixed text: "Access denied to S3 object - bucket: ", ", key: ", ". Verify that the caller has permission to access this bucket and is the bucket owner."; variable parts: the bucket and key named by the request.
Emulator: same code `ValidationException`, but the message stops at "Access denied to S3 object - bucket: <bucket>, key: <key>" — the trailing sentence (and the separating period) is absent.
Why: a caller that distinguishes an authorization failure from other validation failures by AWS's sentence sees only the first clause and cannot tell the operator to fix bucket ownership/permissions.
Fix: the StartBrowserSession handler's extension-fetch refusal path (the message it builds for a denied S3 read).
Traces: bedrock-agentcore__s3.browser-extension-read-as-caller-bucket-deny-rejected.

Cause 2 of 4: StartBrowserSession extension zip past the 10 MB limit — wrong message entirely.
AWS: an extension zip one byte past the documented per-extension limit is refused with `ValidationException` and the message "File size exceeds 10 MB limit for bucket: <bucket>, key: <key>. Current size: <N> bytes", where <N> is the object's byte count rendered with thousands separators. Fixed text: "File size exceeds 10 MB limit for bucket: ", ", key: ", ". Current size: ", " bytes"; variable parts: bucket, key and the object's actual size.
Emulator: `ValidationException` with "S3 object too large - bucket: <bucket>, key: <key>" — neither the limit, nor the observed size, nor AWS's phrasing.
Why: the client is told the object is "too large" without the limit or the measured size, so it cannot report which limit was crossed or by how much.
Fix: the StartBrowserSession handler's extension size validation (its refusal message).
Traces: bedrock-agentcore__s3.browser-extension-zip-over-ten-mib-rejected.

Cause 3 of 4: StartBrowserSession enterprise policy file past the 5MB limit — wrong message entirely.
AWS: an `enterprisePolicies[].location.s3` object one byte past the documented 5 MB policy-file limit is refused with `ValidationException` and the message "Policy file size exceeds 5MB limit for bucket: <bucket>, key: <key>. Current size: <N> bytes" (<N> with thousands separators). Fixed text: "Policy file size exceeds 5MB limit for bucket: ", ", key: ", ". Current size: ", " bytes".
Emulator: `ValidationException` with the same generic "S3 object too large - bucket: <bucket>, key: <key>" it uses for extensions, so the two distinct limits are indistinguishable on the wire.
Why: a caller cannot tell a policy-file limit from an extension limit, and gets neither the limit nor the size.
Fix: the StartBrowserSession handler's enterprise-policy size validation (its refusal message); it must not share the extension message.
Traces: bedrock-agentcore__s3.browser-session-policy-file-over-five-mib-rejected.

Cause 4 of 4: InvokeAgentRuntime skill fetch denied to the EXECUTION role does not relay S3's own denial.
AWS: when the agent runtime fetches an S3-hosted skill with its execution role and that role lacks s3:ListBucket, the stream carries the modeled `RuntimeClientError` (Smithy: InvokeAgentRuntime errors include RuntimeClientError, httpError 424; wire code `runtimeClientError`) whose message WRAPS S3's own denial: it begins "An error occurred (AccessDenied) when calling the ListObjectsV2 operation: " and continues with S3's text naming the assumed-role principal (arn:aws:sts::<account>:assumed-role/<execution-role>/...), the action s3:ListBucket and the resource "arn:aws:s3:::<bucket>". Fixed text: the "An error occurred (AccessDenied) when calling the ListObjectsV2 operation" envelope and S3's standard not-authorized sentence; variable parts: account id, role name, bucket.
Emulator: `runtimeClientError` with "Access denied to S3 object - bucket: <bucket>, key: <key>" — it reports its own sentence, names no principal, no action and no ListObjectsV2 call, and attributes the failure to the object rather than to the bucket listing the execution role was refused.
Why: a client debugging an agent runtime cannot see WHICH principal was refused WHICH action on WHICH resource, which is the whole content of an IAM failure.
Fix: the InvokeAgentRuntime handler's skill-fetch path — it must relay the S3 error it received (operation name, code and S3's message) rather than substituting a local sentence.
Traces: bedrock-agentcore__s3.invoke-harness-s3-skill-fetched-with-execution-role-denied.

## Evidence
Cause 1 — expected ('ValidationException', 'Access denied to S3 object - bucket: <bucket>, key: <key>. Verify that the caller has permission to access this bucket and is the bucket owner.'); actual ('ValidationException', 'Access denied to S3 object - bucket: <bucket>, key: <key>'). Assertion: "an extension the caller may not read was answered ('ValidationException', 'Access denied to S3 object - bucket: ..., key: addons/guarded/extension.zip')".

Cause 2 — expected ('ValidationException', 'File size exceeds 10 MB limit for bucket: <bucket>, key: addons/over-limit.zip. Current size: 10,485,761 bytes'); actual ('ValidationException', 'S3 object too large - bucket: <bucket>, key: addons/over-limit.zip'). Assertion: "a 10485761-byte extension was answered (...)".

Cause 3 — expected ('ValidationException', 'Policy file size exceeds 5MB limit for bucket: <bucket>, key: <key>. Current size: 5,242,881 bytes'); actual ('ValidationException', 'S3 object too large - bucket: <bucket>, key: policies/over-limit/recommended.json'). Assertion: "a 5242881-byte policy file was answered (...)".

Cause 4 — expected ('runtimeClientError', 'An error occurred (AccessDenied) when calling the ListObjectsV2 operation' + ': User: arn:aws:sts::<account>:assumed-role/<role>/... is not authorized to perform: s3:ListBucket on resource: "arn:aws:s3:::<bucket>"'); actual ('runtimeClientError', 'Access denied to S3 object - bucket: <bucket>, key: skills/harbor-lookout/SKILL.md'). Assertion: "denied skill fetch answered (...)".

## Steps to Reproduce
1. Cause 1: put a zip at s3://<bucket>/addons/guarded/extension.zip, attach a bucket policy denying the calling principal s3:GetObject on that key, then StartBrowserSession(browserIdentifier="aws.browser.v1", extensions=[{location:{s3:{bucket,prefix}}}]) and read the error message.
2. Cause 2: upload a 10,485,761-byte zip and StartBrowserSession naming it as an extension; read the error message.
3. Cause 3: upload a 5,242,881-byte JSON policy and StartBrowserSession with enterprisePolicies=[{type:RECOMMENDED, location:{s3:{bucket,prefix}}}]; read the error message.
4. Cause 4: create an agent runtime whose execution role lacks s3:ListBucket on the skill bucket, InvokeAgentRuntime pointing at an S3 skill URI, and read the runtimeClientError message from the stream.
