Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.register-type-invalid-schema-rejected cloudformation.register-type-module-keeps-schema-but-drops-role-and-logging-settings cloudformation.register-type-reserved-namespace-rejected cloudformation.register-type-without-register-permission-denied cloudformation.deregister-aws-owned-type-rejected cloudformation.deregister-in-use-type-version-rejected cloudformation.deregister-inuse-type-rejected cloudformation.sole-module-version-deregister-by-version-id-rejected cloudformation.deploy-hook-default-version-moves-the-registry-default-by-version-id-then-by-arn cloudformation.deploy-hook-default-version-naming-an-unregistered-version-rejected cloudformation.deploy-hook-default-version-owned-by-a-live-stack-rejected-for-a-second-stack cloudformation.deploy-resource-default-version-moves-the-registry-default-and-an-update-moves-it-back cloudformation.deploy-resource-default-version-naming-an-unregistered-version-rejected cloudformation.list-type-registrations-chronological-ordering cloudformation.list-type-registrations-filters-by-status cloudformation.list-type-registrations-pagination-stable-under-concurrent-registration cloudformation.list-types-filters-by-visibility-and-category cloudformation.list-types-summary-agrees-with-describe-type-for-a-private-module cloudformation.type-configuration-roundtrip cloudformation.type-publishing-lifecycle cloudformation.type-registration-full-lifecycle cloudformation.type-registration-in-progress-timeout-transitions-failed cloudformation.type-registration-lifecycle cloudformation.type-registry-full-lifecycle cloudformation.type-version-publish-before-test-rejected cloudformation.describe-nonexistent-stack-error cloudformation.e2e-multi-resource-interaction cloudformation.ec2mr-cfnres-nested-stack-is-one-resource-not-its-children cloudformation.nested-stack-parentage-and-cascade-delete cloudformation.nested-change-set-without-iam-capability-execute-rejected cloudformation.execute-changeset-missing-capabilities-rejected cloudformation.force-delete-stack-rejected-unless-delete-failed cloudformation.create-stack-s3-bucket-name-conflict-rolls-back cloudformation.delete-stack-retain-resources-leaves-the-retained-bucket-intact cloudformation.op-contract-createStack cloudformation.op-contract-describeEvents cloudformation.op-contract-describeStackEvents cloudformation.op-contract-describeStacks cloudformation.op-contract-setStackPolicy cloudformation.op-contract-updateTerminationProtection cloudformation.deep-cloudformation-1-cfn-enforce-fail-hook-blocks-unencrypted-queue-create cloudformation.deep-cloudformation-1-cfn-enforce-force-delete-stack-orphans-functional-bucket cloudformation.deep-cloudformation-1-cfn-enforce-warn-hook-flags-but-allows-unencrypted-queue-create cloudformation.cdk-nested-stack-is-tracked-and-cascades-on-delete cloudformation.cdk-s3-auto-delete-objects-empties-past-destroy-manual-bucket-blocks-on-bucketnotempty cloudformation.delete-stack-retain-resources-invalid-list-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|RegisterType|CFNRegistryException
Issue-Key: cloudformation.describe-nonexistent-stack-error|run#6|AssertionError|assert created["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.e2e-multi-resource-interaction|_create_and_wait#5|AssertionError|raise AssertionError(f"Stack {name} ended in {status}, expected CREATE_COMPLETE")
Issue-Key: cloudformation.ec2mr-cfnres-nested-stack-is-one-resource-not-its-children|run#15|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack!r} reached {status!r}, not CREATE_COMPLETE"
Issue-Key: cloudformation.nested-stack-parentage-and-cascade-delete|run#15|AssertionError|assert parent_obj["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.nested-change-set-without-iam-capability-execute-rejected|run#20|AssertionError|assert _settled_stack(cfn, control) == "CREATE_COMPLETE", "control stack did not reach CREATE_COMPLETE"
Issue-Key: cloudformation.execute-changeset-missing-capabilities-rejected|run#17|AssertionError|assert control_final_status == "CREATE_COMPLETE", (
Issue-Key: cloudformation.force-delete-stack-rejected-unless-delete-failed|run#8|AssertionError|assert created == "CREATE_COMPLETE", f"stack create: expected CREATE_COMPLETE, got {created!r}"
Issue-Key: cloudformation.create-stack-s3-bucket-name-conflict-rolls-back|run#13|AssertionError|assert any("Validation failed" in r for r in reasons), (
Issue-Key: cloudformation.delete-stack-retain-resources-leaves-the-retained-bucket-intact|run#13|AssertionError|assert created == "CREATE_COMPLETE", f"stack {stack!r}: expected CREATE_COMPLETE, got {created!r}"
Issue-Key: cloudformation.op-contract-createStack|run#8|AssertionError|assert status == "CREATE_COMPLETE", f"unexpected terminal status {status}"
Issue-Key: cloudformation.op-contract-describeEvents|run#12|AssertionError|assert bucket_statuses == ["CREATE_COMPLETE", "CREATE_IN_PROGRESS", "CREATE_IN_PROGRESS"], (
Issue-Key: cloudformation.op-contract-describeStackEvents|run#11|AssertionError|assert events[0]["ResourceStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.op-contract-describeStacks|run#8|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", f"expected CREATE_COMPLETE, got {stack['StackStatus']}"
Issue-Key: cloudformation|UpdateStack|ValidationError
Issue-Key: cloudformation.op-contract-updateTerminationProtection|run#15|AssertionError|assert still_there["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.deep-cloudformation-1-cfn-enforce-fail-hook-blocks-unencrypted-queue-create|run#16|AssertionError|assert good["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.deep-cloudformation-1-cfn-enforce-force-delete-stack-orphans-functional-bucket|run#10|AssertionError|assert st["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation.deep-cloudformation-1-cfn-enforce-warn-hook-flags-but-allows-unencrypted-queue-create|run#20|AssertionError|assert len(hook_events) == 1, (
Issue-Key: cloudformation.cdk-nested-stack-is-tracked-and-cascades-on-delete|_bootstrap#13|AssertionError|assert result.returncode == 0, (
Issue-Key: cloudformation.cdk-s3-auto-delete-objects-empties-past-destroy-manual-bucket-blocks-on-bucketnotempty|_cdk#12|AssertionError|assert result.returncode == expect_rc, (
Issue-Key: cloudformation.delete-stack-retain-resources-invalid-list-rejected|_wait_stack_status#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation: RegisterType refuses every SchemaHandlerPackage, every stack holding an AWS::S3::Bucket rolls back, and one retain-resources refusal never answers (3 causes)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterType

## Description
3 net-new root causes in this service, grounded in 46 failing checks.

Cause 1 of 3: RegisterType cannot read any SchemaHandlerPackage, so the whole private type registry is unreachable.
AWS: RegisterType takes SchemaHandlerPackage as an s3:// URL and fetches the zip with the service's own credentials; for an object that exists it returns a RegistrationToken and the registration settles COMPLETE. Smithy: cloudformation RegisterType → error CFNRegistryException; AWS words the refusal "SchemaHandlerPackage must reference a valid S3 object to which you have access." only when the object truly cannot be fetched.
Emulator: RegisterType always answers CFNRegistryException "SchemaHandlerPackage must reference a valid S3 object to which you have access." even for a zip the caller has just PutObject'd, because CloudFormation's own S3 GetObject is refused 400 AuthorizationHeaderMalformed ("The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'" — the same Region gate that refuses every other S3 call in this suite). Every registry operation that needs a registered type is therefore blocked: RegisterType, DeregisterType, ListTypeRegistrations, ListTypes, SetTypeDefaultVersion, SetTypeConfiguration, PublishType, TestType and the module lifecycle.
Why: no client can register a private resource type, hook or module against the emulator, so the entire extension registry — including the hook and module behaviour the rest of the suite depends on — is unusable, and the refusal blames the caller's object rather than the signing failure.
Fix: the S3 service's SigV4 credential-scope / bucket-Region comparison, and the S3 client the RegisterType handler uses to fetch SchemaHandlerPackage.
Traces: cloudformation.register-type-invalid-schema-rejected, cloudformation.register-type-module-keeps-schema-but-drops-role-and-logging-settings, cloudformation.register-type-reserved-namespace-rejected, cloudformation.register-type-without-register-permission-denied, cloudformation.deregister-aws-owned-type-rejected, cloudformation.deregister-in-use-type-version-rejected, cloudformation.deregister-inuse-type-rejected, cloudformation.sole-module-version-deregister-by-version-id-rejected, cloudformation.deploy-hook-default-version-moves-the-registry-default-by-version-id-then-by-arn, cloudformation.deploy-hook-default-version-naming-an-unregistered-version-rejected, cloudformation.deploy-hook-default-version-owned-by-a-live-stack-rejected-for-a-second-stack, cloudformation.deploy-resource-default-version-moves-the-registry-default-and-an-update-moves-it-back, cloudformation.deploy-resource-default-version-naming-an-unregistered-version-rejected, cloudformation.list-type-registrations-chronological-ordering, cloudformation.list-type-registrations-filters-by-status, cloudformation.list-type-registrations-pagination-stable-under-concurrent-registration, cloudformation.list-types-filters-by-visibility-and-category, cloudformation.list-types-summary-agrees-with-describe-type-for-a-private-module, cloudformation.type-configuration-roundtrip, cloudformation.type-publishing-lifecycle, cloudformation.type-registration-full-lifecycle, cloudformation.type-registration-in-progress-timeout-transitions-failed, cloudformation.type-registration-lifecycle, cloudformation.type-registry-full-lifecycle, cloudformation.type-version-publish-before-test-rejected

Cause 2 of 3: every stack that declares an AWS::S3::Bucket (directly, through a nested child, or through `cdk bootstrap`/`cdk deploy`) reaches ROLLBACK_COMPLETE.
AWS: an AWS::S3::Bucket with no BucketName, or with a generated name, is created in the stack's Region and reaches CREATE_COMPLETE; the stack reaches CREATE_COMPLETE. `AuthorizationHeaderMalformed` (HTTP 400, "The authorization header is malformed; the region '<signed-region>' is wrong; expecting '<bucket-region>'") is AWS's answer only when the signed Region differs from the bucket's Region.
Emulator: the Bucket row is CREATE_FAILED with handler message "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, ...); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: ..." and HandlerErrorCode InvalidRequest, and the stack rolls back. Downstream the checks see 'positive control: expected the setup stack to reach CREATE_COMPLETE, got ROLLBACK_COMPLETE', 'unexpected terminal status ROLLBACK_COMPLETE', 'the parent stack must reach CREATE_COMPLETE, got ROLLBACK_COMPLETE', and SetStackPolicy/UpdateTerminationProtection then answer "Stack:<arn> is in ROLLBACK_COMPLETE state and can not be updated.". `cdk bootstrap` exits 1 with deploymentErrorCode 'S3Bucket:InvalidRequest'.
Why: no CloudFormation user can deploy a bucket-bearing template, run `cdk bootstrap`/`cdk deploy`, or exercise DescribeStacks/DescribeStackEvents/DescribeEvents/SetStackPolicy/UpdateTerminationProtection/DeleteStack semantics over a settled stack, because no such stack ever settles successfully outside us-east-1.
Fix: the same S3 Region gate, reached through the AWS::S3::Bucket resource handler, plus CloudFormation's own S3 client for nested TemplateURL fetches.
Traces: cloudformation.describe-nonexistent-stack-error, cloudformation.e2e-multi-resource-interaction, cloudformation.ec2mr-cfnres-nested-stack-is-one-resource-not-its-children, cloudformation.nested-stack-parentage-and-cascade-delete, cloudformation.nested-change-set-without-iam-capability-execute-rejected, cloudformation.execute-changeset-missing-capabilities-rejected, cloudformation.force-delete-stack-rejected-unless-delete-failed, cloudformation.create-stack-s3-bucket-name-conflict-rolls-back, cloudformation.delete-stack-retain-resources-leaves-the-retained-bucket-intact, cloudformation.op-contract-createStack, cloudformation.op-contract-describeEvents, cloudformation.op-contract-describeStackEvents, cloudformation.op-contract-describeStacks, cloudformation.op-contract-setStackPolicy, cloudformation.op-contract-updateTerminationProtection, cloudformation.deep-cloudformation-1-cfn-enforce-fail-hook-blocks-unencrypted-queue-create, cloudformation.deep-cloudformation-1-cfn-enforce-force-delete-stack-orphans-functional-bucket, cloudformation.deep-cloudformation-1-cfn-enforce-warn-hook-flags-but-allows-unencrypted-queue-create, cloudformation.cdk-nested-stack-is-tracked-and-cascades-on-delete, cloudformation.cdk-s3-auto-delete-objects-empties-past-destroy-manual-bucket-blocks-on-bucketnotempty

Cause 3 of 3: DeleteStack with a malformed RetainResources list never answers.
AWS: DeleteStack validates RetainResources against the stack's logical ids before doing any work and refuses immediately with ValidationError; it never hangs.
Emulator: the call does not return within the suite's 60-second budget (recorded behavior only — the replay records a timeout, not a response), so the refusal is never produced.
Why: a client passing a bad RetainResources list blocks instead of getting a prompt ValidationError.
Fix: the DeleteStack handler's RetainResources validation, which must run and answer before any delete work begins.
Traces: cloudformation.delete-stack-retain-resources-invalid-list-rejected

## Evidence
register-type-invalid-schema-rejected (and 24 sibling registry checks):
  expected: RegisterType returns a RegistrationToken for a zip the caller uploaded
  actual:   botocore.errorfactory.CFNRegistryException: An error occurred (CFNRegistryException) when calling the RegisterType operation: SchemaHandlerPackage must reference a valid S3 object to which you have access.

describe-nonexistent-stack-error:
  expected: the setup stack reaches CREATE_COMPLETE
  actual:   AssertionError: positive control: expected the setup stack to reach CREATE_COMPLETE, got ROLLBACK_COMPLETE

op-contract-describeEvents:
  expected: the Bucket's create events are CREATE_IN_PROGRESS then CREATE_COMPLETE
  actual:   AssertionError: the Bucket's create events carry statuses ['CREATE_FAILED', 'CREATE_IN_PROGRESS', 'DELETE_COMPLETE']

op-contract-setStackPolicy:
  expected: SetStackPolicy/UpdateStack on a settled stack succeeds
  actual:   botocore.exceptions.ClientError: (ValidationError) when calling UpdateStack: Stack:arn:aws:cloudformation:us-west-2:000000000000:stack/<name>/<id> is in ROLLBACK_COMPLETE state and can not be updated.

cdk-nested-stack-is-tracked-and-cascades-on-delete:
  expected: `cdk bootstrap` exits 0
  actual:   exits 1; StagingBucket (AWS::S3::Bucket) CREATE_FAILED — 'The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400)' (HandlerErrorCode: InvalidRequest)

delete-stack-retain-resources-invalid-list-rejected:
  expected: DeleteStack answers ValidationError naming the unknown logical id
  actual:   Error: Check timed out after 60.0s

## Steps to Reproduce
Cause 1: with region us-west-2, CreateBucket and PutObject a resource-provider zip; call RegisterType(TypeName='Acme::Demo::Thing', SchemaHandlerPackage='s3://<bucket>/<key>'). It answers CFNRegistryException 'SchemaHandlerPackage must reference a valid S3 object to which you have access.' instead of a RegistrationToken.
Cause 2: CreateStack on any template containing an AWS::S3::Bucket; the stack ends ROLLBACK_COMPLETE with the Bucket CREATE_FAILED and the S3 400 'authorization header is malformed ... expecting us-east-1' message. Then SetStackPolicy/UpdateTerminationProtection on it answer 'is in ROLLBACK_COMPLETE state and can not be updated'.
Cause 3: CreateStack a two-resource stack, then DeleteStack(StackName=<name>, RetainResources=['NoSuchLogicalId']); the call does not return.
