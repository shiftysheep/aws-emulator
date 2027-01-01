Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__license-manager.deploy-license-manager-grant-to-own-account-rejected
Issue-Key: cloudformation__license-manager.deploy-license-manager-grant-to-own-account-rejected|run#10|AssertionError|assert status == "ROLLBACK_COMPLETE", f"self-grant stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: ee9277d7b01888a1e409aed5bc80b83243d07b45

# CreateGrant accepts a grant whose principal is the grantor's own account, so the stack reaches CREATE_COMPLETE instead of rolling back

> _Note: this issue was identified against the code base at commit `ee9277d7b01888a1e409aed5bc80b83243d07b45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGrant

## Description
Cause 1 of 1: License Manager does not refuse a self-directed grant. CreateGrant accepts a grant whose Principals name the grantor's own account, so an AWS::LicenseManager::Grant that AWS rejects is provisioned and the stack settles CREATE_COMPLETE.

AWS: a grantor cannot distribute a grant to itself. CreateGrant with Principals = [arn:<partition>:iam::<account>:root] where <account> is the caller/issuer's own account is refused with HTTP 400 (Smithy: licensemanager CreateGrant -> ValidationException / InvalidParameterValueException class, all served as 400; the self-grant rule itself is not stated in the model, so its wording below is recorded behavior). Through CloudFormation the AWS::LicenseManager::Grant provider surfaces that refusal as a CREATE_FAILED row with HandlerErrorCode InvalidRequest and ResourceStatusReason `Invalid request provided: Couldn't create AWS::LicenseManager::Grant due to error: Grantor cannot distribute grant to itself. (Service: LicenseManager, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)`. Fixed text: "Invalid request provided: Couldn't create ", the resource type name, " due to error: ", the service message "Grantor cannot distribute grant to itself.", then the "(Service: LicenseManager, Status Code: 400, ...)" suffix; the only variable parts are the resource type, the per-run request id and attempt count. The stack then rolls back: resource rows in order Product CREATE_COMPLETE, SelfGrant CREATE_FAILED, Product DELETE_COMPLETE; the license ends Status DELETED; ListDistributedGrants and ListReceivedGrants filtered on the licence ARN are both empty.

Emulator: CreateGrant succeeds for the self-grant, so the stack reaches CREATE_COMPLETE — no CREATE_FAILED row for the grant, no rollback of the licence created earlier in the same template, and the refusal above is never served at all.

Why: a client that relies on AWS refusing a self-grant gets the opposite outcome — the emulator reports a successfully deployed stack for a template AWS rolls back, and leaves behind a grant (visible to ListDistributedGrants/ListReceivedGrants) and a live licence that cannot exist in AWS. Anything that tests its error path, or that treats CREATE_COMPLETE as proof the template is valid, is misled in the unsafe direction.

Fix: the license-manager CreateGrant handler's principal validation (reject a principal resolving to the grantor's own account with the 400 above), and the AWS::LicenseManager::Grant CloudFormation resource provider that must map that refusal to a CREATE_FAILED row with HandlerErrorCode InvalidRequest and drive the stack to ROLLBACK_COMPLETE.

Traces: cloudformation__license-manager.deploy-license-manager-grant-to-own-account-rejected (mismatch). Note: the sibling check deploy-license-manager-license-round-trip-checkout-then-stack-delete in the same service is blocked by the unimplemented ListLicenses operation and is already filed for that; it is not part of this issue.

## Evidence
Check cloudformation__license-manager.deploy-license-manager-grant-to-own-account-rejected, AssertionError at its line 287:
  self-grant stack ended 'CREATE_COMPLETE'

Expected (AWS): the stack settles ROLLBACK_COMPLETE with no early-validation rows; DescribeStackEvents carries the subsequence [('Product','CREATE_COMPLETE'), ('SelfGrant','CREATE_FAILED'), ('Product','DELETE_COMPLETE')]; the SelfGrant failure reason is 'Invalid request provided: Couldn\'t create AWS::LicenseManager::Grant due to error: Grantor cannot distribute grant to itself. (Service: LicenseManager, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode InvalidRequest; GetLicense on the created licence reports Status DELETED; ListDistributedGrants and ListReceivedGrants on that licence ARN are empty.
Actual (emulator): the stack settles CREATE_COMPLETE — the grant was created, nothing failed and nothing rolled back, so none of the above refusal evidence exists.

## Steps to Reproduce
1. CreateStack with a template containing:
   - Product: AWS::LicenseManager::License (LicenseName/ProductName/ProductSKU/Issuer unique, HomeRegion = AWS::Region, Beneficiary = AWS::AccountId, one entitlement, ConsumptionConfiguration RenewType None, Validity spanning now..+1 day);
   - SelfGrant: AWS::LicenseManager::Grant with LicenseArn = !GetAtt Product.LicenseArn, HomeRegion = AWS::Region, Principals = [!Sub 'arn:${AWS::Partition}:iam::${AWS::AccountId}:root'] (the issuer's own account), AllowedOperations [CheckoutLicense, CheckInLicense].
2. Wait for the stack to settle.
3. AWS: status ROLLBACK_COMPLETE, SelfGrant CREATE_FAILED with the 'Grantor cannot distribute grant to itself.' handler reason, the licence deleted and no distributed/received grant.
   Emulator: status CREATE_COMPLETE — the self-grant was accepted.
