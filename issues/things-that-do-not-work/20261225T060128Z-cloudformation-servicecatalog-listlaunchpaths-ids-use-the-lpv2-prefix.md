Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__servicecatalog.deploy-servicecatalog-cfn-provisioned-product-launched-under-stack-service-role cloudformation__servicecatalog.deploy-servicecatalog-portfolio-tagoption-and-serviceaction-round-trip-and-delete cloudformation__servicecatalog.deploy-servicecatalog-tagoption-value-over-max-length-rejected
Issue-Key: cloudformation__servicecatalog.deploy-servicecatalog-cfn-provisioned-product-launched-under-stack-service-role|_sc_id#21|AssertionError|assert isinstance(value, str) and re.fullmatch(rf"{prefix}-[a-z0-9]{{13}}", value), (
Issue-Key: cloudformation__servicecatalog.deploy-servicecatalog-portfolio-tagoption-and-serviceaction-round-trip-and-delete|run#34|AssertionError|assert got == want, f"service action reads {got!r}, expected {want!r}"
Issue-Key: cloudformation__servicecatalog.deploy-servicecatalog-tagoption-value-over-max-length-rejected|run#11|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: cd2a0d4fe8efb08e2748c9286afd177c3ce72118

# cloudformation__servicecatalog: ListLaunchPaths ids use the lpv2- prefix, DescribeServiceAction drops the unset AssumeRole entry, and a failed ServiceCatalog::TagOption handler reason omits the SDK error suffix

> _Note: this issue was identified against the code base at commit `cd2a0d4fe8efb08e2748c9286afd177c3ce72118`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLaunchPaths

## Description
Three independent root causes, all reached through CloudFormation-deployed AWS::ServiceCatalog::* resources and all answered by the Service Catalog surface. Each must be closed before this issue is submitted.

Cause 1 of 3: ListLaunchPaths returns launch-path ids with the wrong id prefix.
AWS: Smithy: ListLaunchPaths -> LaunchPathSummaries of LaunchPathSummary; LaunchPathSummary.Id targets Id (@length 1..100, pattern ^[a-zA-Z0-9_\-]*$), so the model does not pin the prefix — recorded behavior only: AWS issues launch-path ids of the form 'lpv3-' followed by 13 lowercase base-36 characters (e.g. the shape 'lpv3-<13 x [a-z0-9]>'), and the same value is what DescribeRecord echoes back as RecordDetail.PathId for a provision made along that path.
Emulator: ListLaunchPaths returns an id whose prefix is 'lpv2-' ('lpv2-vlfbju5wpk3ee' in the replay) — the right shape (13 lowercase alphanumerics) behind the wrong generation prefix.
Why: a client that classifies or validates Service Catalog resource ids by their prefix (the documented 'lpv3-' launch path, as opposed to 'prod-', 'port-', 'pa-', 'pp-') rejects or mis-routes every launch path the emulator hands it, and anything that round-trips the id into ProvisionProduct(PathId=...) or asserts on DescribeRecord.PathId sees an id that cannot exist in AWS.
Fix: the id-minting component of the Service Catalog state/handler that creates launch paths for a portfolio-product association (the prefix constant feeding ListLaunchPaths' LaunchPathSummary.Id and RecordDetail.PathId) — it must mint 'lpv3-'.
Traces: cloudformation__servicecatalog.deploy-servicecatalog-cfn-provisioned-product-launched-under-stack-service-role (fails at the first assertion on the path id, so every later assertion in that check — the provision under the stack service role, DescribeProvisionedProduct, DescribeRecord and its aws:servicecatalog:* record tags — is unverified behind it).

Cause 2 of 3: DescribeServiceAction omits the AssumeRole key from Definition when the service action was created without one.
AWS: Smithy: DescribeServiceAction -> ServiceActionDetail.Definition is a ServiceActionDefinitionMap whose key enum ServiceActionDefinitionKey is exactly [Name, Version, AssumeRole, Parameters]. Recorded behavior only for the default: an SSM_AUTOMATION service action created with only Name and Version reads back with ALL FOUR keys present — Parameters defaulted to the string "[]" and AssumeRole present with a null value — so a reader sees {"AssumeRole": null, "Name": <the automation document name>, "Parameters": "[]", "Version": <the document version>}.
Emulator: the same action reads back with the AssumeRole key absent entirely: {'Name': 'AWS-RestartEC2Instance', 'Parameters': '[]', 'Version': '1'}. The Parameters default IS materialized, so only the AssumeRole entry is missing; the names/versions above are the request's values, not part of the requirement.
Why: a client that reads Definition['AssumeRole'] to decide whether the action runs under a caller-supplied role or the default gets a KeyError/absent-key path instead of an explicit null, and code that diffs a desired definition against the read-back definition sees a spurious removal and re-writes the action on every reconcile.
Fix: the Service Catalog CreateServiceAction/UpdateServiceAction state (the definition-map defaulting that already fills Parameters) and/or the DescribeServiceAction serializer, so the unset AssumeRole entry is emitted with a null value rather than dropped.
Traces: cloudformation__servicecatalog.deploy-servicecatalog-portfolio-tagoption-and-serviceaction-round-trip-and-delete.

Cause 3 of 3: the ResourceStatusReason of a failed AWS::ServiceCatalog::TagOption handler omits the AWS SDK error suffix.
AWS: a CloudFormation registry handler surfaces the downstream service error verbatim, including the suffix the AWS SDK appends to every service exception message. For a TagOption whose Value exceeds TagOptionValue's @length max of 256 (Smithy: TagOptionValue @length 1..256), the stack rolls back to ROLLBACK_COMPLETE and the TagOption resource's failure reason carries HandlerErrorCode 'InvalidRequest' with message text of the form:
  "1 validation error detected: Value '<the rejected value>' at 'value' failed to satisfy constraint: Member must have length less than or equal to 256 (Service: ServiceCatalog, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)"
Fixed text: "1 validation error detected: Value '", "' at 'value' failed to satisfy constraint: Member must have length less than or equal to 256 ", and the parenthesised suffix "(Service: ServiceCatalog, Status Code: 400, Request ID: ...) (SDK Attempt Count: ...)". Variable parts: the rejected value (from the request), the request id and the attempt count (per-run, and the check masks them to <id>/<n>, so they are not what diverges), and the limit 256 (from the member's constraint).
Emulator: the handler reason stops after "...less than or equal to 256" — the HandlerErrorCode ('InvalidRequest'), the status class and the validation sentence are right, but the whole "(Service: ServiceCatalog, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" suffix is absent.
Why: operators and automation parse the service, HTTP status code and request id out of a stack event's ResourceStatusReason to attribute a rollback and to quote a request id to support; against the emulator that parse finds no service, no status code and no request id, and any assertion on the full AWS reason string fails even though the rejection itself was correct.
Fix: the CloudFormation resource-handler error-reason formatter that turns a downstream service error into ResourceStatusReason (it must append the SDK suffix with the downstream service's sdkId, HTTP status and request id), not the Service Catalog validation itself — the validation already fires with the right code and sentence.
Traces: cloudformation__servicecatalog.deploy-servicecatalog-tagoption-value-over-max-length-rejected (its positive control — the 256-character Value deploying, reading back and disappearing with its stack — is unverified behind the failure).

Related but not covering: 20261109T223435Z-cloudformation-servicecatalog-cloudformation-does-not-register-ten-aws.md, 20261207T165920Z-cloudformation-s3-servicecatalog-an-aws-servicecatalog-launchroleconstraint-that.md and 20261214T171936Z-cloudformation-s3-servicecatalog-an-aws-servicecatalog-launchtemplateconstraint-stores.md each own a different failing check in this run; none of them carries any of the three causes above.

## Evidence
Replay of suite simparity-behavioral-aws-v1 (28/35 passed). The three failing checks below are the ones not marked ALREADY FILED or OWNED by.

Cause 1 — check deploy-servicecatalog-cfn-provisioned-product-launched-under-stack-service-role:
  path_id = _sc_id(paths[0][0], "lpv3", "the launch path id")
  AssertionError: the launch path id 'lpv2-vlfbju5wpk3ee' is not a lpv3- id
  expected: ListLaunchPaths' LaunchPathSummary.Id matching lpv3-[a-z0-9]{13}
  actual:   lpv2-[a-z0-9]{13}

Cause 2 — check deploy-servicecatalog-portfolio-tagoption-and-serviceaction-round-trip-and-delete:
  AssertionError: service action reads ('sim2real-behav-scaction-ef6887bd3995', 'SSM_AUTOMATION', {'Name': 'AWS-RestartEC2Instance', 'Parameters': '[]', 'Version': '1'}),
  expected ('sim2real-behav-scaction-ef6887bd3995', 'SSM_AUTOMATION', {'AssumeRole': None, 'Name': 'AWS-RestartEC2Instance', 'Parameters': '[]', 'Version': '1'})
  i.e. DescribeServiceAction(Id=<ref of the AWS::ServiceCatalog::ServiceAction>) returns Definition without the AssumeRole key; the name/version shown are the template's values.

Cause 3 — check deploy-servicecatalog-tagoption-value-over-max-length-rejected (Value = 'x' * 257, masked message compared with ==):
  expected ("1 validation error detected: Value '<257 x's>' at 'value' failed to satisfy constraint: Member must have length less than or equal to 256 (Service: ServiceCatalog, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", 'InvalidRequest')
  actual   ("1 validation error detected: Value '<257 x's>' at 'value' failed to satisfy constraint: Member must have length less than or equal to 256", 'InvalidRequest')
  The only divergence is the missing "(Service: ServiceCatalog, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" suffix; the check masks Request ID and SDK Attempt Count, so per-run values are not in play.

Smithy citations: LaunchPathSummary.Id -> Id @length 1..100 @pattern ^[a-zA-Z0-9_\-]*$ (prefix is recorded behavior); ServiceActionDetail.Definition -> ServiceActionDefinitionMap with key enum ServiceActionDefinitionKey = [Name, Version, AssumeRole, Parameters]; TagOptionValue @length min 1 max 256.

## Steps to Reproduce
Cause 1: CreateStack a template with an AWS::ServiceCatalog::Portfolio, an AWS::ServiceCatalog::CloudFormationProduct and an AWS::ServiceCatalog::PortfolioProductAssociation, grant an end-user principal access to the portfolio, then call servicecatalog ListLaunchPaths(ProductId=<the product's Ref>) as that principal. Inspect LaunchPathSummaries[0].Id: it begins with 'lpv2-' where AWS mints 'lpv3-'. The same id is echoed as RecordDetail.PathId by DescribeRecord for a product provisioned along that path.

Cause 2: CreateStack a template with an AWS::ServiceCatalog::ServiceAction of DefinitionType SSM_AUTOMATION and Definition listing ONLY {Key: Name} and {Key: Version} (no AssumeRole). After CREATE_COMPLETE, call servicecatalog DescribeServiceAction(Id=<the resource's Ref>) and inspect ServiceActionDetail.Definition: the AssumeRole key is absent, where AWS returns it with a null value alongside the defaulted Parameters "[]".

Cause 3: CreateStack a template whose only resource is an AWS::ServiceCatalog::TagOption with a Value 257 characters long (one over TagOptionValue's 256 max) and Active true. The stack reaches ROLLBACK_COMPLETE and no tag option exists under that Key (both correct). Read DescribeStackEvents for the TagOption logical id and inspect ResourceStatusReason: the handler message ends at "...Member must have length less than or equal to 256" and never carries the "(Service: ServiceCatalog, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" suffix AWS's SDK appends.
