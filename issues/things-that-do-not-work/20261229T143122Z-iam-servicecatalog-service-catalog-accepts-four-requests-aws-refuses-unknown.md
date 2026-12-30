Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__servicecatalog.associate-iam-principal-before-role-exists-rejected iam__servicecatalog.launch-constraint-naming-absent-local-role-rejected iam__servicecatalog.provision-rejected-when-only-launch-role-grants-provision iam__servicecatalog.user-level-policy-refuses-account-access-level-filter
Issue-Key: iam__servicecatalog.associate-iam-principal-before-role-exists-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: iam__servicecatalog.launch-constraint-naming-absent-local-role-rejected|_refusal#23|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: iam__servicecatalog.provision-rejected-when-only-launch-role-grants-provision|_refusal#41|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: iam__servicecatalog.user-level-policy-refuses-account-access-level-filter|_denial#24|AssertionError|raise AssertionError(f"expected the read to be refused, it returned {sorted(answer)!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# Service Catalog accepts four requests AWS refuses: unknown principal, absent launch role, launch-role-only provision, and an account-level access filter

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePrincipalWithPortfolio, CreateConstraint, ProvisionProduct, ListRecordHistory

## Description
Cause 1 of 4: AssociatePrincipalWithPortfolio accepts a PrincipalARN for a role that does not exist.
AWS: recorded behavior only. The principal ARN must resolve in IAM; an association naming a role that was never created is refused and no association is made.
Emulator: the call answers 200 with an empty body and the association is recorded.
Why: portfolios end up associated with principals that cannot exist, so access reviews and the later failure are both misleading.
Fix: AssociatePrincipalWithPortfolio's principal resolution.
Traces: iam__servicecatalog.associate-iam-principal-before-role-exists-rejected.

Cause 2 of 4: a LAUNCH constraint naming a local role that does not exist is accepted.
AWS: recorded behavior only. CreateConstraint with Parameters {"LocalRoleName": "<name>"} validates that the role exists in the account; otherwise the constraint is refused and not created.
Emulator: the call answers 200 with a ConstraintDetail (Type LAUNCH, Status CREATING) for a role name that does not resolve.
Why: the product provisions later with an unusable launch role, turning a deploy-time refusal into a run-time failure.
Fix: CreateConstraint's LocalRoleName validation.
Traces: iam__servicecatalog.launch-constraint-naming-absent-local-role-rejected.

Cause 3 of 4: ProvisionProduct is accepted when only the launch role — not the calling principal — holds the provisioning permission.
AWS: recorded behavior only. The caller must itself be authorized for servicecatalog:ProvisionProduct; a launch constraint's role grants the provisioning actions used to build the product, it does not authorize the caller. Without the caller's own grant the request is refused with AccessDeniedException and no record is created.
Emulator: the call answers 200 with a RecordDetail (Status CREATED, a ProvisionedProductId and RecordId).
Why: the launch role becomes a confused deputy — anyone able to reach Service Catalog provisions through it.
Fix: the ProvisionProduct handler's authorization of the calling principal, distinct from the launch-role evaluation.
Traces: iam__servicecatalog.provision-rejected-when-only-launch-role-grants-provision.

Cause 4 of 4: a user-level policy does not refuse a read requesting the Account access-level filter.
AWS: recorded behavior only. With a policy that grants only the user access level, a ListRecordHistory (or SearchProvisionedProducts) carrying AccessLevelFilter {Key: Account} is refused; only the user-level view is served.
Emulator: the read is served, returning RecordDetails.
Why: a user scoped to their own provisioned products reads the whole account's.
Fix: the AccessLevelFilter handling in the Service Catalog read handlers' authorization.
Traces: iam__servicecatalog.user-level-policy-refuses-account-access-level-filter.

## Evidence
Cause 1: "expected a refusal, the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200 ...}}".
Cause 2: "the call was expected to be refused but returned {'ConstraintDetail': {'ConstraintId': ..., 'Type': 'LAUNCH', ...}, 'ConstraintParameters': '{\"LocalRoleName\": \"<role>\"}', 'Status': 'CREATING'}".
Cause 3: "expected a refusal, the call succeeded: {'RecordDetail': {'RecordId': ..., 'Status': 'CREATED', 'ProvisionedProductId': ..., 'RecordType': 'PROVISION_PRODUCT'}}".
Cause 4: "expected the read to be refused, it returned ['RecordDetails', 'ResponseMetadata']".

## Steps to Reproduce
Cause 1: AssociatePrincipalWithPortfolio with a role ARN that has not been created.
Cause 2: CreateConstraint Type=LAUNCH with Parameters {"LocalRoleName": "<nonexistent>"}.
Cause 3: as a principal without servicecatalog:ProvisionProduct, provision a product whose launch constraint role holds the provisioning permissions.
Cause 4: with a user-access-level policy, call ListRecordHistory with AccessLevelFilter {Key: 'Account', Value: 'self'}.
