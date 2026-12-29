Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__glue.deploy-glue-catalog-s3tables-federation-round-trip-update-and-delete cloudformation__glue.deploy-glue-catalog-uppercase-name-rejected cloudformation__glue.deploy-glue-catalog-without-federation-rejected cloudformation__glue.deploy-glue-session-glue-version-two-rejected cloudformation__glue.deploy-glue-session-round-trip-tag-update-and-delete cloudformation__glue.deploy-glue-usage-profile-default-above-maximum-rejected cloudformation__glue.deploy-glue-usage-profile-round-trip-in-place-update-and-stack-delete
Issue-Key: cloudformation__glue|CreateStack|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.glue#AWSGlue
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# cloudformation__glue: three AWS::Glue::* resource types are unregistered, so CreateStack refuses every template that declares Catalog, Session or UsageProfile (3 causes)

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Three net-new causes, one per Glue resource type CloudFormation's type registry does not carry. In each case CreateStack never even starts a stack: it is refused up front with ValidationError / 'Template format error: Unrecognized resource types: [<type>]', so none of the deploy, read-back, update or refusal behaviour behind the type can be exercised. A resolved issue (20261109T223435Z-cloudformation-glue-4-net-new-causes-eight-aws.md) covered an earlier set of eight unregistered AWS::Glue::* types; these three types are still unregistered and are reported here as separate causes.

Cause 1 of 3: AWS::Glue::Catalog is not a registered resource type.
AWS: a template declaring AWS::Glue::Catalog is accepted and provisioned through Glue CreateCatalog. Smithy (glue): CreateCatalog(Name: CatalogNameString, required, @length 1..64, @pattern ^(?!(.*[.\/\\]|aws:)).*$; CatalogInput required; Tags @length 0..50), errors AlreadyExistsException / InvalidInputException / FederatedResourceAlreadyExistsException / FederationSourceException / EntityNotFoundException — so a name outside the pattern and a federated-catalog declaration are both refusals the Glue handler makes after the stack starts, not template-format errors.
Emulator: CreateStack returns HTTP 400 ValidationError with message 'Template format error: Unrecognized resource types: [AWS::Glue::Catalog]' and no stack is created.
Why: every client that models a Glue catalog in CloudFormation (including the S3 Tables federation path) cannot deploy at all, and the uppercase-name and missing-federation refusals AWS makes per-resource are replaced by one blanket template rejection.
Fix: CloudFormation's resource type registry (register AWS::Glue::Catalog) plus the resource handler that creates/reads/updates/deletes it against Glue.
Traces: cloudformation__glue.deploy-glue-catalog-s3tables-federation-round-trip-update-and-delete, cloudformation__glue.deploy-glue-catalog-uppercase-name-rejected, cloudformation__glue.deploy-glue-catalog-without-federation-rejected

Cause 2 of 3: AWS::Glue::Session is not a registered resource type.
AWS: a template declaring AWS::Glue::Session is accepted and provisioned through Glue CreateSession. Smithy (glue): CreateSession(Id required @length 1..255, Role required @pattern ^arn:aws[^:]*:iam::[0-9]*:role/.+$, Command required, GlueVersion @pattern ^((\w+\.)+\w+|auto)$, Tags @length 0..50), errors AlreadyExistsException / InvalidInputException / ValidationException / OperationNotSupportedException — so an unsupported GlueVersion is a handler-time refusal that fails the resource and rolls the stack back, and a valid session round-trips and accepts a tag update.
Emulator: CreateStack returns HTTP 400 ValidationError with message 'Template format error: Unrecognized resource types: [AWS::Glue::Session]' and no stack is created.
Why: interactive-session infrastructure cannot be declared in CloudFormation, and the GlueVersion refusal cannot be observed.
Fix: CloudFormation's resource type registry (register AWS::Glue::Session) plus its resource handler.
Traces: cloudformation__glue.deploy-glue-session-glue-version-two-rejected, cloudformation__glue.deploy-glue-session-round-trip-tag-update-and-delete

Cause 3 of 3: AWS::Glue::UsageProfile is not a registered resource type.
AWS: a template declaring AWS::Glue::UsageProfile is accepted and provisioned through Glue CreateUsageProfile. Smithy (glue): CreateUsageProfile(Name required @length 1..255, Configuration: ProfileConfiguration required, Tags @length 0..50), errors AlreadyExistsException / InvalidInputException / OperationNotSupportedException / ResourceNumberLimitExceededException — a configuration default above the member's maximum is refused by the handler (resource CREATE_FAILED, stack ROLLBACK_COMPLETE), and a valid profile round-trips and updates in place.
Emulator: CreateStack returns HTTP 400 ValidationError with message 'Template format error: Unrecognized resource types: [AWS::Glue::UsageProfile]' and no stack is created.
Why: usage profiles cannot be managed as infrastructure, and the out-of-range refusal is reported as a template-format error instead.
Fix: CloudFormation's resource type registry (register AWS::Glue::UsageProfile) plus its resource handler.
Traces: cloudformation__glue.deploy-glue-usage-profile-default-above-maximum-rejected, cloudformation__glue.deploy-glue-usage-profile-round-trip-in-place-update-and-stack-delete

## Evidence
All seven checks fail identically at the first call:
botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Glue::Catalog]
botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Glue::Session]
botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Glue::UsageProfile]

Expected: CreateStack returns 200 with a StackId; the stack then reaches CREATE_COMPLETE for the valid templates and ROLLBACK_COMPLETE with a resource-handler failure reason for the refusal templates (uppercase catalog name, catalog without federation, GlueVersion 2.0 session, usage-profile default above maximum).

## Steps to Reproduce
1. CreateStack with a template whose only resource is AWS::Glue::Catalog (with and without a FederatedCatalog block, and with an uppercase Name) — the call is refused ValidationError 'Unrecognized resource types: [AWS::Glue::Catalog]'.
2. CreateStack with a template declaring AWS::Glue::Session (Role, Command, GlueVersion) — refused 'Unrecognized resource types: [AWS::Glue::Session]'.
3. CreateStack with a template declaring AWS::Glue::UsageProfile (Configuration with a SessionConfiguration default) — refused 'Unrecognized resource types: [AWS::Glue::UsageProfile]'.
