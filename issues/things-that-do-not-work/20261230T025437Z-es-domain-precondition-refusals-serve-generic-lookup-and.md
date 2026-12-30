Issue-Source: trace-sweep-divergence
Issue-Trace: es-associate-package-domain-name-length-bounds
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-associate-package-domain-name-length-bounds es-create-domain-cognito-role-arn-length-refusal
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|AssociatePackage|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: es|AssociatePackage|4xx->4xx|status
Issue-Key: es|CreateElasticsearchDomain|4xx->4xx|$.message
Issue-Related: 20261230T025437Z-es-validationexception-messages-are-re-derived-from-the.md
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 6f87acc96f630f0495ebc6f1871e63c549a98526

# es domain precondition refusals serve generic lookup and constraint errors (2 causes)

> _Note: this issue was identified against the code base at commit `6f87acc96f630f0495ebc6f1871e63c549a98526`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
Two `es` write paths refuse a request that AWS also refuses, but with the emulator's own generic error instead of the service's domain-level precondition error: AssociatePackage answers a 404 not-found where AWS answers 400 with a feature-eligibility sentence, and CreateElasticsearchDomain answers the generic framework length-constraint sentence where AWS answers its own 'Invalid Role Arn' refusal. Both are the same root fault — the operation's semantic precondition check is missing, so whatever generic error the lookup or the constraint framework produces first is served instead. 2 causes follow; a fixer must close both before submitting.

Cause 1 of 2 — AssociatePackage answers 404 ResourceNotFoundException instead of AWS's 400 feature-eligibility refusal (fixture `es-associate-package-domain-name-length-bounds`, step `task#7`; the cluster also covers `task#8`).
AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015): AssociatePackage POST /2015-01-01/packages/associate/{PackageID}/{DomainName}, success code 200; modelled errors AccessDeniedException(403), BaseException(httpError defaulted 400), ConflictException(409), InternalException(500), ResourceNotFoundException(409), ValidationException(400). For the recorded request — a syntactically legal domain name (3 characters, matching @length 3..28 and @pattern ^[a-z][a-z0-9\-]+$) that is not an associable domain — the recording answers HTTP 400 with the fixed message "The domain is not on the latest software version. Upgrade the domain to start using this feature. " (note the trailing space; the sentence has NO variable parts — no domain name, no package id, no version is interpolated into it). The recorded x-amzn-errortype is not ResourceNotFoundException. Recorded behavior only for which precondition AWS reports first; the model supplies the status/class bindings.
Emulator: HTTP 404 with x-amzn-errortype 'ResourceNotFoundException' and message 'Domain not found: z1f' — a message whose fixed part ('Domain not found: ') and variable part (the requested domain name) are both emulator-authored. Two divergences compound: the wrong refusal (a bare domain-lookup miss instead of the service's feature/software-version precondition) and a status that matches NO modelled binding for this operation — ResourceNotFoundException is bound to @httpError 409 in this model, never 404.
Why: a client branches on status and error code. Against AWS it sees a 400 telling it the domain must be upgraded before packages can be associated, and its remediation is to upgrade the domain; against the emulator it sees a 404 claiming the domain does not exist, so it creates or re-creates a domain that is already there, or aborts the association as unrecoverable. A client that only handles the modelled 409 ResourceNotFoundException does not recognise the 404 at all and treats it as a transport/routing failure.
Fix: the AssociatePackage handler's precondition checks — the domain-eligibility (software-version) check must run and produce AWS's 400 refusal, and any genuine lookup miss must be refused with the modelled ResourceNotFoundException at its modelled status, not a hand-rolled 404.
Traces: es-associate-package-domain-name-length-bounds#task#7 (cluster also covers task#8).

Cause 2 of 2 — CreateElasticsearchDomain refuses a malformed Cognito role ARN with the generic length-constraint sentence instead of ES's 'Invalid Role Arn' refusal (fixture `es-create-domain-cognito-role-arn-length-refusal`, step `task#1`).
AWS: Smithy: CreateElasticsearchDomain POST /2015-01-01/es/domain; CognitoOptions.RoleArn targets RoleArn with @length min 20 max 2048 and no @pattern; modelled 400 errors are BaseException (httpError defaulted 400) and ValidationException (400). The recording answers 400 with the message "Invalid Role Arn : <roleArn>" — fixed text "Invalid Role Arn : " (with the spaces around the colon as shown) followed by one variable part, the role ARN exactly as it was supplied in the request. That is a semantic ARN-form refusal, not a length-bound report: AWS validates that the value is a well-formed IAM role ARN and names that as the reason.
Emulator: 400 with the generic framework constraint sentence instead: "1 validation error detected: Value 'arn:aws:iam::role/x' at 'cognitoOptions.roleArn' failed to satisfy constraint: Member must have length greater than or equal to 20". The status and the fact of refusal agree; the reason does not — the emulator reports the modelled @length lower bound, which happens to trip for this input, and never performs the ARN-form check at all. An ARN that is 20+ characters but still malformed would therefore be ACCEPTED where AWS refuses it.
Why: the refusal reason is what the client acts on. 'Invalid Role Arn' tells the caller the ARN is not a role ARN and must be corrected in form; 'must have length greater than or equal to 20' tells it to pad the value, which cannot succeed. Worse, because the check is only the length bound, a longer malformed ARN (for example a user ARN, or a role ARN with no account id) passes validation and a domain is created with Cognito options AWS would have rejected, leaving the emulator's state unreachable from the real service's state.
Fix: CreateElasticsearchDomain's CognitoOptions validation — add the role-ARN form check and have it produce AWS's "Invalid Role Arn : <roleArn>" refusal, ahead of (and independent of) the generic modelled length-bound report.
Traces: es-create-domain-cognito-role-arn-length-refusal#task#1.

Related but NOT covering (named for the fixer, not duplicates): the open `es` issue `20261227T111946Z-es-package-catalog-diverges-describepackages-serves-a-truncated.md` describes the package-catalog membership/history faults and also notes a 400-for-missing-id defect on GetPackageVersionHistory; it covers neither cluster here (the replay marks both owned_by []). The companion bundle `es ValidationException messages are re-derived from the model instead of AWS's text` covers message RENDERING where the refusal reason itself is right; these two causes are about the reason/status being wrong.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, /__admin/health answered 200). Both clusters report stub_path "" and owned_by [].

Cause 1 — divergence_key `service=es|AssociatePackage|status=400->404|keys=$.message,$headers.x-amzn-errortype,status`, verdict mismatch, expected_status 400, actual_status 404, fixture_id es-associate-package-domain-name-length-bounds, step_key task#7, affected_count 2 (affected: #task#7, #task#8). detail:
  status: expected 400, got 404
  $.message: value_mismatch (expected 'The domain is not on the latest software version. Upgrade the domain to start using this feature. ', got 'Domain not found: z1f')
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ResourceNotFoundException')
  Model: AssociatePackage errors — BaseException httpError 400 (defaulted), ValidationException 400, ResourceNotFoundException 409, ConflictException 409, AccessDeniedException 403, InternalException 500. No modelled error for this operation binds to 404.

Cause 2 — divergence_key `service=es|CreateElasticsearchDomain|status=400->400|keys=$.message`, verdict mismatch, expected_status 400, actual_status 400, fixture_id es-create-domain-cognito-role-arn-length-refusal, step_key task#1, affected_count 1. detail:
  $.message: value_mismatch (expected 'Invalid Role Arn : arn:aws:iam::role/x', got "1 validation error detected: Value 'arn:aws:iam::role/x' at 'cognitoOptions.roleArn' failed to satisfy constraint: Member must have length greater than or equal to 20")
  Model: CognitoOptions.RoleArn -> RoleArn, @length min 20 max 2048, no @pattern; so the modelled constraints alone cannot express the ARN-form rule AWS applies.

Model consulted: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json — AssociatePackage, CreateElasticsearchDomain, CognitoOptions, RoleArn, DomainName, ResourceNotFoundException.

Note on values: the domain name 'z1f' and the ARN 'arn:aws:iam::role/x' are the recorded corpus' inputs. The requirement is that AssociatePackage answer 400 with the fixed software-version sentence for a domain that is not eligible (and the modelled ResourceNotFoundException, at its modelled status, for an id that truly does not resolve), and that CreateElasticsearchDomain answer 'Invalid Role Arn : <roleArn>' with the ARN as supplied — not that these literal strings be hard-coded.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: fixture `es-associate-package-domain-name-length-bounds`, step `task#7` (and `task#8`) — POST /2015-01-01/packages/associate/{PackageID}/{DomainName} with a legal 3-character domain name that is not an associable domain. The emulator answers 404 + x-amzn-errortype ResourceNotFoundException + 'Domain not found: <name>'; the recording answers 400 with 'The domain is not on the latest software version. Upgrade the domain to start using this feature. ' (trailing space included).
4. Cause 2: fixture `es-create-domain-cognito-role-arn-length-refusal`, step `task#1` — POST /2015-01-01/es/domain with CognitoOptions.RoleArn='arn:aws:iam::role/x'. The emulator answers the generic '1 validation error detected: ... Member must have length greater than or equal to 20'; the recording answers 'Invalid Role Arn : arn:aws:iam::role/x'.
5. Also check the un-recorded direction of cause 2: a malformed role ARN 20 characters or longer is currently accepted, because only the modelled length bound is enforced.
6. Both re-replay green only when AssociatePackage runs its domain-eligibility precondition and returns AWS's 400 sentence (reserving the modelled ResourceNotFoundException, at its modelled status, for ids that do not resolve), and CreateElasticsearchDomain performs the Cognito role-ARN form check and returns 'Invalid Role Arn : <roleArn>'.
