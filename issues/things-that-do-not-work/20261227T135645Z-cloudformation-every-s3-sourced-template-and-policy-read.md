Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-eescfn-validate-expansion-by-s3-url
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-eescfn-validate-expansion-by-s3-url cloudformation-template-url-versus-body-size-limit validate-template-url-length-bound cloudformation-changeset-template-url-create-execute cloudformation-changeset-template-url-endpoint-forms cloudformation-changeset-template-url-update-diff cloudformation-changeset-template-url-version-id cloudformation-cfns3cnt-deleted-bucket-stack-handles cloudformation-cfns3cnt-reference-list-then-classify-variants cloudformation-cfns3cnt-template-summary-and-describe-route cloudformation-create-stack-policy-url-length-bound
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ValidateTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ValidateTemplate|2xx->4xx|$.ValidateTemplateResponse
Issue-Key: cloudformation|ValidateTemplate|2xx->4xx|status
Issue-Key: cloudformation|GetTemplateSummary|2xx->4xx|$.GetTemplateSummaryResponse
Issue-Key: cloudformation|GetTemplateSummary|2xx->4xx|status
Issue-Key: cloudformation|CreateChangeSet|2xx->4xx|$.CreateChangeSetResponse
Issue-Key: cloudformation|CreateChangeSet|2xx->4xx|status
Issue-Key: cloudformation|CreateStack|2xx->4xx|$.CreateStackResponse
Issue-Key: cloudformation|CreateStack|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e3d9ba165e983690bbb5ad1dea3690973f5802a9

# cloudformation: every S3-sourced template and policy read is refused with AuthorizationHeaderMalformed

> _Note: this issue was identified against the code base at commit `e3d9ba165e983690bbb5ad1dea3690973f5802a9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateTemplate

## Description
6 causes. Every CloudFormation operation that takes an S3 URL instead of an inline body (TemplateURL, StackPolicyURL) fails, because the emulator's own internal S3 GET for that object is signed for the caller's Region while the emulator's S3 front end only accepts us-east-1. The S3 refusal is then surfaced verbatim as a CloudFormation ValidationError, so no S3-sourced template is ever read. This is the CloudFormation-side face of the same SigV4 Region gate already named in open issues 20261227T092406Z-cloudformation-iam-s3-createchangeset-with-a-templateurl-in.md and 20261227T121157Z-cloudformation-s3-every-s3-call-the-emulator-makes.md; neither carries these replay keys, so each cause below is filed here.

Cause 1 of 6: ValidateTemplate with a TemplateURL naming an object that does not exist.
AWS: Smithy: ValidateTemplate.TemplateURL @length min 1 max 5120; the operation declares no modeled errors, so the refusal is the service-common ValidationError (Type Sender, HTTP 400). Recorded behavior: AWS answers 400 ValidationError with the message 'S3 object does not exist. Bucket: <bucket>, Key: <key>. Error: NoSuchKey'. Fixed text: 'S3 object does not exist. Bucket: ', ', Key: ', '. Error: NoSuchKey'. Variable parts: the bucket and key parsed out of the submitted TemplateURL.
Emulator: status 400 and Code ValidationError are right, but the message is "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html" — the emulator's own S3 rejected CloudFormation's signed GET before object existence was ever evaluated.
Why: a client cannot tell a missing template object from a malformed request; retry/fix logic keyed on 'NoSuchKey' never fires, and the message leaks an internal S3 signing failure to the caller.
Fix: the ValidateTemplate handler's template-fetch path — the internal S3 client must sign for the bucket's own Region (or the request Region) rather than a fixed us-east-1, and a 404/NoSuchKey from that fetch must be mapped to the AWS-worded 'S3 object does not exist...' ValidationError.
Traces: cloudformation-eescfn-validate-expansion-by-s3-url#task#5.

Cause 2 of 6: ValidateTemplate with a TemplateURL naming an object that DOES exist returns 400 instead of the parsed summary.
AWS: Smithy: ValidateTemplate output carries Parameters (TemplateParameters), Description (@length 1..1024), Capabilities, CapabilitiesReason, DeclaredTransforms; AWS answers 200 with the template's Description and one ParameterKey/DefaultValue/NoEcho entry per declared parameter.
Emulator: status 400, the whole ValidateTemplateResponse is absent.
Why: template validation against an uploaded template — the normal path for templates over the inline body limit — is unusable.
Fix: same template-fetch path in the ValidateTemplate handler.
Traces: cloudformation-eescfn-validate-expansion-by-s3-url#task#7; also cloudformation-template-url-versus-body-size-limit#task#3 and validate-template-url-length-bound#task#4 in the same cluster.

Cause 3 of 6: GetTemplateSummary with a TemplateURL returns 400 instead of the summary.
AWS: Smithy: GetTemplateSummary.TemplateURL @length 1..5120; output carries Parameters (ParameterDeclarations with ParameterType/ParameterConstraints/NoEcho/DefaultValue/ParameterKey), Description, ResourceTypes, Version, DeclaredTransforms. The only modeled error is StackSetNotFoundException (404). AWS answers 200 with Version '2010-09-09', the ResourceTypes actually declared, and ParameterConstraints.AllowedValues for parameters that declare them.
Emulator: status 400, GetTemplateSummaryResponse absent.
Why: console/CLI flows that summarise an uploaded template before deploying it cannot run.
Fix: the GetTemplateSummary handler's template-fetch path.
Traces: cloudformation-eescfn-validate-expansion-by-s3-url#task#8; also cloudformation-template-url-versus-body-size-limit#task#4.

Cause 4 of 6: CreateChangeSet with a TemplateURL returns 400 instead of creating the change set.
AWS: Smithy: CreateChangeSet.TemplateURL @length 1..5120; modeled errors are AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException (all 400) — none applies here. AWS answers 200 with CreateChangeSetResult carrying StackId (a stack ARN) and Id (a changeSet ARN matching ^arn:[-a-zA-Z0-9:/]*$).
Emulator: status 400, CreateChangeSetResponse absent.
Why: this is the single operation every `aws cloudformation deploy` and every CDK deploy uses, so no S3-staged deployment can start.
Fix: the CreateChangeSet handler's template-fetch path.
Traces: cloudformation-changeset-template-url-create-execute#task#3; also cloudformation-changeset-template-url-endpoint-forms#task#3..#5, cloudformation-changeset-template-url-update-diff#task#8, cloudformation-changeset-template-url-version-id#task#5.

Cause 5 of 6: CreateChangeSet is refused during scenario setup for the same reason, so the fixtures that depend on it cannot even begin.
AWS: as Cause 4 — 200 with StackId and Id.
Emulator: status 400.
Why: the change-set-backed setup of unrelated scenarios is lost, which is why the failure fans out across fixtures.
Fix: as Cause 4.
Traces: cloudformation-cfns3cnt-deleted-bucket-stack-handles#setup#5; also cloudformation-cfns3cnt-reference-list-then-classify-variants#setup#4, cloudformation-cfns3cnt-template-summary-and-describe-route#setup#3, cloudformation-changeset-template-url-update-diff#setup#4.

Cause 6 of 6: CreateStack with a StackPolicyURL returns 400 instead of creating the stack.
AWS: recorded behavior: AWS answers 200 with CreateStackResult carrying StackId (a stack ARN) and OperationId; the stack policy object is fetched from S3 as part of the create.
Emulator: status 400, CreateStackResponse absent.
Why: stacks protected by an S3-hosted stack policy cannot be created at all.
Fix: the CreateStack handler's stack-policy fetch path, which uses the same mis-Regioned internal S3 client.
Traces: cloudformation-create-stack-policy-url-length-bound#task#6.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator.

Cause 1 — ValidateTemplate, expected 400 / got 400 but $.ErrorResponse.Error.Message:
  expected: 'S3 object does not exist. Bucket: sim2real-probe-eescfn-url-2f0b0a4b, Key: elasticsearch-template-multi.yml. Error: NoSuchKey'
  actual:   "S3 error: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'\nFor more information check http://docs.aws.amazon.com/AmazonS3/latest/API/ErrorResponses.html"

Cause 2 — ValidateTemplate: status expected 200, got 400; $.ValidateTemplateResponse missing (expected ValidateTemplateResult with Description 'Elasticsearch with Kibana and SAML Federation - Multi-region and multi-stage' and 4 Parameters members).

Cause 3 — GetTemplateSummary: status expected 200, got 400; $.GetTemplateSummaryResponse missing (expected ResourceTypes member 'AWS::Elasticsearch::Domain', Version '2010-09-09', 4 ParameterDeclarations including Stage with AllowedValues alpha/beta/gamma).

Cause 4 — CreateChangeSet: status expected 200, got 400; $.CreateChangeSetResponse missing (expected CreateChangeSetResult.StackId = a stack ARN and .Id = a changeSet ARN). 6 steps in cluster.

Cause 5 — CreateChangeSet in setup: status expected 200, got 400. 4 steps in cluster.

Cause 6 — CreateStack: status expected 200, got 400; $.CreateStackResponse missing (expected CreateStackResult.StackId + OperationId).

## Steps to Reproduce
1. Put a CloudFormation template object into an S3 bucket in the caller's Region (here us-west-2).
2. Call ValidateTemplate / GetTemplateSummary / CreateChangeSet with TemplateURL set to that object, or CreateStack with StackPolicyURL set to a policy object.
3. Observe 400 ValidationError whose message is the emulator's own S3 AuthorizationHeaderMalformed text instead of the operation's result.
4. Repeat with a TemplateURL naming a key that does not exist and observe the same signing message instead of 'S3 object does not exist. Bucket: <bucket>, Key: <key>. Error: NoSuchKey'.
5. Replay fixture cloudformation-eescfn-validate-expansion-by-s3-url step task#5 plus the fixture#step bindings in trace_ids.
