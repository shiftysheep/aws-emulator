Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr.create-studio-with-six-subnets-rejected emr.update-studio-sixth-subnet-rejected emr.update-studio-empty-subnet-list-keeps-the-subnets
Issue-Shape-Id: com.amazonaws.emr#ElasticMapReduce
Issue-Key: emr.create-studio-with-six-subnets-rejected|run#13|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: emr.update-studio-sixth-subnet-rejected|run#12|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Key: emr|UpdateStudio|InvalidRequestException
Issue-Finder-Service: com.amazonaws.emr#ElasticMapReduce
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce
Issue-Commit: 4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82

# emr: 3 net-new causes — Create/UpdateStudio's at-most-5-subnets refusal is emulator-worded instead of AWS's AWSEditors sentence, and UpdateStudio refuses an empty SubnetIds list AWS accepts as a no-op

> _Note: this issue was identified against the code base at commit `4d7b05a9a2fcf301bb9c1f581f4011ac600c6c82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStudio

## Description
THREE net-new root causes on the EMR Studio subnet surface (service heading `### emr` of behavioral suite simparity-behavioral-aws-v1). Two are refusal-wording faults on the five-subnet cap; the third is a refusal of a request AWS accepts. None of the three failing checks is marked ALREADY FILED or OWNED in the replay report.

Smithy (com.amazonaws.emr#ElasticMapReduce): CreateStudio(Name, AuthMode, VpcId, SubnetIds, ServiceRole, WorkspaceSecurityGroupId, EngineSecurityGroupId, DefaultS3Location required) and UpdateStudio(StudioId required; Name, Description, SubnetIds, DefaultS3Location, EncryptionKeyArn optional), both modelling only InternalServerException (500) and InvalidRequestException (400). SubnetIds targets com.amazonaws.emr#SubnetIdList, a plain list of String with NO length constraint in the model, so both the five-subnet cap and the empty-list semantics are recorded behavior only. In each cause the FIXED sentence text is the requirement; subnet ids, studio ids and request ids in the evidence are per-run values.

Cause 1 of 3: CreateStudio's six-subnet refusal carries an emulator-authored sentence. Failing check: emr.create-studio-with-six-subnets-rejected.
AWS:      recorded behavior only — CreateStudio with six subnets is refused with HTTP 400, Error.Code `InvalidRequestException` and Message `At most 5 subnets can be associated with an EMR studio. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <request-id>; Proxy: null)`. The sentence `At most 5 subnets can be associated with an EMR studio.` is wholly fixed text — it names neither the count sent nor the member — and the Studio backend's `(Service: AWSEditors; …)` envelope follows it, whose only variable part is the per-run request id. Nothing is created: ListStudios never names the refused studio, and the same request with five subnets is accepted and DescribeStudio reports all five.
Emulator: HTTP 400 with the right status and error code but Message `SubnetIds carries 6 subnets; a Studio has 1 to 5 subnets` — an emulator-authored sentence that interpolates the request's subnet count and member name, states the rule as a range, has no trailing period and omits the AWSEditors envelope entirely.
Why:      InvalidRequestException is shared by every Studio input fault, so the message is the only discriminator a client, CLI wrapper or runbook has; a caller matching AWS's sentence (or parsing the AWSEditors envelope for the service/request id, as Studio clients do) does not recognise this refusal at all.
Fix:      the SubnetIds validation branch of CreateStudio in the EMR service crate and the Studio refusal serializer — emit AWS's fixed sentence inside the AWSEditors envelope with the response's own request id.
Traces:   emr.create-studio-with-six-subnets-rejected.

Cause 2 of 3: UpdateStudio's six-subnet refusal carries the same emulator-authored sentence. Failing check: emr.update-studio-sixth-subnet-rejected.
AWS:      recorded behavior only — adding a sixth subnet through UpdateStudio is refused with the identical HTTP 400 / `InvalidRequestException` / `At most 5 subnets can be associated with an EMR studio. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <request-id>; Proxy: null)`, and the studio keeps the subnets it had.
Emulator: HTTP 400 with Message `SubnetIds carries 6 subnets; a Studio has 1 to 5 subnets` — same divergence as Cause 1 on the update path. It is a separate cause because it is a separate handler branch: fixing CreateStudio's wording does not touch UpdateStudio's.
Why:      same as Cause 1, on the mutation path a client is most likely to retry-and-classify.
Fix:      the SubnetIds validation branch of UpdateStudio in the EMR crate, sharing the Studio refusal serializer with Cause 1.
Traces:   emr.update-studio-sixth-subnet-rejected.

Cause 3 of 3: UpdateStudio refuses an EMPTY SubnetIds list that AWS accepts as "no subnet change". Failing check: emr.update-studio-empty-subnet-list-keeps-the-subnets.
AWS:      Smithy makes UpdateStudio.SubnetIds optional with no @length; recorded behavior: `UpdateStudio(StudioId=<id>, SubnetIds=[], Name=<new name>)` is ACCEPTED (HTTP 200, empty body) and an empty list is treated exactly as if the member were absent — the studio keeps every subnet it had, while the Name sent beside it IS applied. A following `UpdateStudio(StudioId=<id>, SubnetIds=[<one subnet>])` still applies normally, so the empty list is a no-op and not a poisoned state.
Emulator: HTTP 400 `InvalidRequestException` with Message `SubnetIds carries 0 subnets; a Studio has 1 to 5 subnets` — the whole request is refused, so the Name change sent in the same call is lost too.
Why:      a client that builds an UpdateStudio request from a partially populated model (a common IaC/SDK pattern: an empty collection means "leave alone") has its rename rejected outright and is told a studio needs at least one subnet, which the studio already has; AWS applies the rename. The emulator also treats the empty list as a rule violation rather than as absence, so any caller that defaults the member to `[]` can never update a studio at all.
Fix:      UpdateStudio's SubnetIds handling in the EMR crate's handler — treat an empty list as the member being absent (no subnet change), and apply the request's other members; keep the at-most-5 check for non-empty lists (Cause 2).
Traces:   emr.update-studio-empty-subnet-list-keeps-the-subnets.

Related but NOT covering: open issue 20261119T140639Z-elasticmapreduce-emr-400-refusal-messages-name-the-wrong-member.md (wire corpus, service token `elasticmapreduce`) asks for the AWSEditors trailer to be REMOVED from CreateStudio's invalid-VpcId `Message`. That is a different refusal branch and carries no replay key for any check here; the recordings behind Causes 1 and 2 show the trailer present on the subnet-cap refusal, so the two requirements are per-branch and must both be met as recorded. Open issues 20261229T145018Z-emr-s3-… and 20261229T160451Z-emr-kms-… cover Studio DefaultS3Location and EncryptionKeyArn validation respectively — neither carries a subnet replay key.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the booted emulator: 315/364 passed (86.5%), 46 mismatched, 3 errored, bootstrap_signal false. Service heading `### emr`: 247/270 (91%), 23 failed; the three below are net-new (not ALREADY FILED, not OWNED).

Cause 1 — emr.create-studio-with-six-subnets-rejected [mismatch]. Six subnets (10.75.1.0/24 … 10.75.6.0/24) in one VPC, a studio service role with bucket access, then create_studio(... SubnetIds=<all six>). The check asserts code == 'InvalidRequestException' (which matched) and then the message, rebuilt around whatever request id the actual message carries (`<none>` when it carries none). Replay: `AssertionError: expected message 'At most 5 subnets can be associated with an EMR studio. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <none>; Proxy: null)', got 'SubnetIds carries 6 subnets; a Studio has 1 to 5 subnets'`. The `<none>` placeholder is an artifact of the emulator's message carrying no request id — the requirement is the fixed sentence plus the envelope with the response's own request id, not that literal.

Cause 2 — emr.update-studio-sixth-subnet-rejected [mismatch]. Replay: `AssertionError: expected message 'At most 5 subnets can be associated with an EMR studio. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <none>; Proxy: null)', got 'SubnetIds carries 6 subnets; a Studio has 1 to 5 subnets'`.

Cause 3 — emr.update-studio-empty-subnet-list-keeps-the-subnets [error]. A two-subnet studio is created, then `update_studio(StudioId=<id>, SubnetIds=[], Name=<renamed>)`; AWS answers 200, DescribeStudio shows the new Name and both original subnets, and a following `update_studio(StudioId=<id>, SubnetIds=[<second subnet>])` narrows it to one. Replay: `botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the UpdateStudio operation: SubnetIds carries 0 subnets; a Studio has 1 to 5 subnets` — the check never gets past the first update, so neither the rename nor the one-subnet arm is observable.

## Steps to Reproduce
Boot the emulator and replay the three checks named in trace_ids from behavioral suite simparity-behavioral-aws-v1 (service heading `### emr`). All three must pass. By hand:

1. Cause 1: create a VPC with six subnets, two security groups and a studio service role with access to an S3 bucket; call create_studio(Name=N, AuthMode='SSO'|'IAM', VpcId=<vpc>, SubnetIds=<all six>, ServiceRole=<role arn>, WorkspaceSecurityGroupId=<sg1>, EngineSecurityGroupId=<sg2>, DefaultS3Location='s3://<bucket>/'). Assert HTTP 400, Error.Code `InvalidRequestException`, and Message = `At most 5 subnets can be associated with an EMR studio.` followed by ` (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <this response's request id>; Proxy: null)`; assert list_studios never names N. The same request with any five of the subnets must be accepted and describe_studio must report all five.
2. Cause 2: on a studio holding five subnets, call update_studio(StudioId=<id>, SubnetIds=<those five plus a sixth>). Assert the identical HTTP 400 / `InvalidRequestException` / `At most 5 subnets can be associated with an EMR studio. (Service: AWSEditors; …)` message and that describe_studio still reports the original five.
3. Cause 3: on a studio holding two subnets, call update_studio(StudioId=<id>, SubnetIds=[], Name=<a new name>). Assert HTTP 200 with an empty body, then describe_studio must report the NEW name and BOTH original subnets. Then call update_studio(StudioId=<id>, SubnetIds=[<one of them>]) and assert describe_studio reports exactly that one subnet.
