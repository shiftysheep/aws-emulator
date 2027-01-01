Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id
Issue-Key: cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected|run#24|AssertionError|assert final == "ROLLBACK_COMPLETE", f"the stack writing the ARN ended {final!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn|run#27|AssertionError|assert bad["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Key: cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected|run#19|AssertionError|assert status == "ROLLBACK_COMPLETE", f"the stack writing the id ended {status!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id|run#18|AssertionError|assert claim["StackStatus"] == "ROLLBACK_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 9a9161d54a1899b22a6341a3be0ae31eaf734c63

# cloudformation__lambda: AWS::Lambda::CodeSigningConfig accepts its read-only CodeSigningConfigArn and CodeSigningConfigId properties — the stack reaches CREATE_COMPLETE where AWS fails the resource with InvalidRequest and rolls back (2 causes)

> _Note: this issue was identified against the code base at commit `9a9161d54a1899b22a6341a3be0ae31eaf734c63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes in CloudFormation's AWS::Lambda::CodeSigningConfig resource handler. The resource's two identifier properties are read-only attributes, and a template that writes either of them must fail that resource at provisioning time. Each cause is numbered with its own failing check ids.

Note: the open issue 20261209T095639Z-cloudformation-lambda-resources-5-net-new-causes-eventinvokeconfig.md carries these same four check ids under its Cause 4, but that cause is about the SHAPE of the identifiers the handler mints (csc-<17 lowercase alphanumerics> and the matching code-signing-config ARN). That part now behaves: in every one of these four checks the positive control stack reaches CREATE_COMPLETE, Ref/GetAtt agree, GetCodeSigningConfig accepts the minted ARN and the bound function invokes. What is left — and what this issue is about — is a different defect in the same handler: the read-only properties are not rejected at all. It is not covered by that issue's description and must be closed on its own.

Cause 1 of 2: a template that writes the read-only CodeSigningConfigArn is provisioned instead of refused.
AWS: CodeSigningConfigArn is a read-only attribute of AWS::Lambda::CodeSigningConfig (CloudFormation resource reference for aws-resource-lambda-codesigningconfig; Smithy: lambda CreateCodeSigningConfig takes AllowedPublishers/CodeSigningPolicies/Description only and the service assigns the ARN). A change set that carries it still plans cleanly — Status CREATE_COMPLETE, ExecutionStatus AVAILABLE, no validation findings — and the refusal happens when the resource is provisioned: the config's logical resource goes CREATE_FAILED with a reason carrying `HandlerErrorCode: InvalidRequest`, it is the only resource that fails, the stack settles ROLLBACK_COMPLETE, no code-signing config exists under that Description, and the function that depended on the config is never created (lambda GetFunction answers ResourceNotFoundException with 'Function not found: arn:...:function:<name>', and GetCodeSigningConfig on the ARN the template wrote answers 'The Lambda code signing configuration arn:...:code-signing-config:<written-id> can not be found.'). The fixed text here is `HandlerErrorCode: InvalidRequest` in the CREATE_FAILED reason and the stack status ROLLBACK_COMPLETE; the ARN, description and function name in the messages come from the request.
Emulator: the stack that also writes CodeSigningConfigArn reaches CREATE_COMPLETE — through CreateStack and, separately, through ExecuteChangeSet — so the read-only property is silently swallowed, no resource fails and nothing rolls back.
Why: a template AWS refuses is deployed, so the emulator's stack shape diverges from what the identical template produces on AWS. A client that round-trips a template (generated templates, iac-generator output, drift round-trips all carry read-only attributes) gets a stack that exists only here; worse, the caller is never told that the ARN it wrote was ignored, so anything downstream that assumes the config lives at the written ARN silently talks to a different config.
Fix: the AWS::Lambda::CodeSigningConfig handler's property validation in the CloudFormation resource provider — reject a template-supplied read-only CodeSigningConfigArn at provisioning with HandlerErrorCode InvalidRequest (not at change-set validation, which AWS leaves clean) and let the stack roll back without creating the config or its dependents.
Traces: cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected, cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn

Cause 2 of 2: a template that writes the read-only CodeSigningConfigId is provisioned instead of refused.
AWS: CodeSigningConfigId is likewise a read-only attribute of AWS::Lambda::CodeSigningConfig; the service mints it. A stack whose template presets it fails exactly that resource — CREATE_FAILED whose reason carries `HandlerErrorCode: InvalidRequest`, the only failed logical resource — and settles ROLLBACK_COMPLETE, leaving no config under the refused stack's Description. The control template that omits the property deploys and GetAtt CodeSigningConfigId returns the id Lambda assigned, with the config ARN ending in `:code-signing-config:<that id>`.
Emulator: the stack writing CodeSigningConfigId reaches CREATE_COMPLETE, so the preset id is accepted (and the resource is created) where AWS creates nothing.
Why: same divergence as Cause 1 for the other identifier — a refused template deploys, and a client is left believing the id it supplied is the config's id, which it is not; any later call keyed on that id fails against a service that never heard of it.
Fix: the same handler's read-only property check must cover CodeSigningConfigId as well as CodeSigningConfigArn.
Traces: cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected, cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id

## Evidence
Cause 1:
- AssertionError: the stack writing the ARN ended 'CREATE_COMPLETE' (expected 'ROLLBACK_COMPLETE', with the 'Signer' resource the only CREATE_FAILED and its reason containing 'HandlerErrorCode: InvalidRequest'). [cloudformation__lambda.deploy-lambda-code-signing-config-arn-set-in-template-rejected]
- AssertionError: executing the change set writing the ARN ended 'CREATE_COMPLETE' (expected 'ROLLBACK_COMPLETE' with exactly one 'Signing' CREATE_FAILED event and no event at all for the dependent 'Worker' function). [cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-arn-rejected-at-execution-twin-attaches-minted-arn]

Cause 2:
- AssertionError: the stack writing the id ended 'CREATE_COMPLETE' (expected 'ROLLBACK_COMPLETE', with 'Signing' the only failed resource and 'HandlerErrorCode: InvalidRequest' in its reason). [cloudformation__lambda.deploy-lambda-code-signing-config-id-set-in-template-rejected]
- AssertionError: a template writing CodeSigningConfigId ended 'CREATE_COMPLETE' (expected 'ROLLBACK_COMPLETE'). [cloudformation__lambda.deploy-lambda-codesigningconfig-template-written-id-rejected-twin-getatt-reports-minted-id]

In all four checks the positive control — the same template with the read-only property omitted — reached CREATE_COMPLETE and its GetAtt/Ref values and Lambda bindings verified, so the divergence is confined to the acceptance of the read-only property.

## Steps to Reproduce
Cause 1 (CreateStack path): CreateStack with an AWS::Lambda::CodeSigningConfig (AllowedPublishers.SigningProfileVersionArns = one signer profile version ARN, CodeSigningPolicies.UntrustedArtifactOnDeployment = 'Warn', a Description) that ALSO sets the read-only CodeSigningConfigArn property, plus an AWS::Lambda::Function whose CodeSigningConfigArn is !GetAtt Csc.CodeSigningConfigArn; wait for the stack to settle. Expected ROLLBACK_COMPLETE with the config resource CREATE_FAILED ('HandlerErrorCode: InvalidRequest') and no function; observed CREATE_COMPLETE.
Cause 1 (change-set path): CreateChangeSet for the same template, confirm the change set is CREATE_COMPLETE/AVAILABLE with no validation findings, then ExecuteChangeSet and wait. Expected ROLLBACK_COMPLETE with one CREATE_FAILED event for the config and none for the dependent function; observed CREATE_COMPLETE.
Cause 2: CreateStack with an AWS::Lambda::CodeSigningConfig whose template presets the read-only CodeSigningConfigId (e.g. a well-formed csc-<17 chars> value) and wait for the stack to settle. Expected ROLLBACK_COMPLETE with the config resource CREATE_FAILED ('HandlerErrorCode: InvalidRequest') and no config under that Description; observed CREATE_COMPLETE. Repeat through CreateChangeSet + ExecuteChangeSet for the same result.
