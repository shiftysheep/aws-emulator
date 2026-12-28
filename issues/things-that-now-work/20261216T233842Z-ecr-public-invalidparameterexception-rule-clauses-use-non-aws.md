Issue-Source: trace-sweep-divergence
Issue-Trace: associate-repositories-source-name-length-bounds
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: associate-repositories-source-name-length-bounds ecr-public-associate-repositories-registry-id-pattern ecr-public-associate-repositories-target-name-doubled-period delete-premium-repository-registry-id-digit-count ecr-public-batch-delete-image-registry-id-length-bounds ecr-public-delete-repository-policy-pattern-mismatch-refused ecr-public-disassociate-repositories-associated-name-length-bound ecr-public-disassociate-repositories-associated-name-pattern ecr-public-entitled-image-tags-registry-alias-grammar ecr-public-get-repository-policy-pattern-mismatch-refused ecr-public-premium-repositories-name-length-bounds ecr-public-premium-repository-names-list-size-bounds ecr-public-publisher-report-download-url-unknown-report
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|AssociateRepositories|4xx->4xx|$.message
Issue-Key: ecr-public|DeletePremiumRepository|4xx->4xx|$.message
Issue-Key: ecr-public|BatchDeleteImage|4xx->4xx|$.message
Issue-Key: ecr-public|DeleteRepositoryPolicy|4xx->4xx|$.message
Issue-Key: ecr-public|DisassociateRepositories|4xx->4xx|$.message
Issue-Key: ecr-public|DescribeEntitledImageTags|4xx->4xx|$.message
Issue-Key: ecr-public|GetRepositoryPolicy|4xx->4xx|$.message
Issue-Key: ecr-public|DescribePremiumRepositories|4xx->4xx|$.message
Issue-Key: ecr-public|GetDownloadUrlForPublisherReport|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ECR Public InvalidParameterException rule clauses use non-AWS constraint wording

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociateRepositories

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (73 fixtures, 425 steps, 286 passed, score 67.3%; emulator_up=true, bootstrap_signal=false, ecr-public IS bootstrapped as service-com-amazonaws-ecrpublic-spencerfrontendservice, so this is not a bootstrap gap). This issue bundles NINE net-new causes that share ONE fault: for a scalar input member that violates a modelled @length or @pattern constraint, the emulator returns the right HTTP status (400) and the right error code (InvalidParameterException) but renders the rule clause of the message with wording AWS does not use. A fixer MUST close all NINE causes below before submitting.

The general shape of the AWS message is "Invalid parameter at '<member>' failed to satisfy constraint: '<rule clause>'": its FIXED text is "Invalid parameter at '", "' failed to satisfy constraint: '" and the closing "'"; its VARIABLE parts are <member> (the member name AWS attributes the failure to, taken from the request) and the numeric bound / pattern body, which come from the member's modelled constraint. Recorded values of repository names, registry ids and report ids merely fill that template and are not part of it. The emulator already gets the envelope and the member/bound substitution right in most of these; what diverges is the rule clause itself.

=== Cause 1 of 9: AssociateRepositories @length floor clause carries a spurious "Member " qualifier (fixture associate-repositories-source-name-length-bounds, step task#4) ===
AWS: Smithy AssociateRepositories input member repositoryName -> com.amazonaws.ecrpublic#RepositoryName, required, @length min 2 max 205; the operation models InvalidParameterException (client, httpError 400, "The specified parameter is invalid. Review the available parameters for the API request."). A name shorter than the floor is refused 400 InvalidParameterException with rule clause "must have length greater than or equal to <min>" — fixed text "must have length greater than or equal to ", variable part the modelled minimum (2).
Emulator: status 400 and code InvalidParameterException are correct; the clause is "Member must have length greater than or equal to 2", i.e. it prefixes AWS's clause with "Member ".
Why: a client or conformance suite that matches AWS's clause to tell a malformed-name refusal from any other 400 extracts nothing.
Fix: the shared @length -> InvalidParameterException renderer in the ecr-public input-validation layer (the layer in front of the operation handlers) must not prefix the scalar-member clause with "Member ".
Traces: associate-repositories-source-name-length-bounds#task#4, ecr-public-associate-repositories-registry-id-pattern#task#2, ecr-public-associate-repositories-target-name-doubled-period#task#2.

=== Cause 2 of 9: DeletePremiumRepository registryId @pattern clause quotes the pattern (fixture delete-premium-repository-registry-id-digit-count, step task#1) ===
AWS: Smithy DeletePremiumRepository input member registryId -> RegistryId, @pattern "^[0-9]{12}$"; errors include InvalidParameterException (client, 400). A registryId that is not twelve digits is refused 400 InvalidParameterException with rule clause "must satisfy regular expression <pattern>" where <pattern> is the modelled pattern with the ^ and $ anchors stripped and NO surrounding quotes: "must satisfy regular expression [0-9]{12}".
Emulator: status and code correct; the clause wraps the pattern in single quotes — "must satisfy regular expression '[0-9]{12}'" — producing a quoted body AWS does not emit (and, where the clause is already quoted by the envelope, a doubled trailing quote).
Why: a consumer that unquotes the constraint clause to recover the regex gets a mis-delimited value, and the clause does not match AWS's text at all.
Fix: the shared @pattern -> InvalidParameterException renderer must emit the unanchored pattern bare after "regular expression " for this member.
Traces: delete-premium-repository-registry-id-digit-count#task#1.

=== Cause 3 of 9: BatchDeleteImage registryId length clause drops AWS's "a length" wording (fixture ecr-public-batch-delete-image-registry-id-length-bounds, step task#2) ===
AWS: Smithy BatchDeleteImage input member registryId -> RegistryIdOrAlias, @length min 2 max 50 (no pattern); errors include InvalidParameterException (client, 400). A registryId below the floor is refused 400 InvalidParameterException with rule clause "must have a length greater than or equal to <min>" — note the indefinite article "a length", which is AWS's wording for this member.
Emulator: status and code correct; the clause is "Member must have length greater than or equal to 2" — it adds "Member " and drops "a".
Why: same matching failure as cause 1; the variable bound (2) is right but the fixed text is not.
Fix: same validation renderer; this member's clause template must be reproduced verbatim.
Traces: ecr-public-batch-delete-image-registry-id-length-bounds#task#2, ecr-public-batch-delete-image-registry-id-length-bounds#task#5.

=== Cause 4 of 9: DeleteRepositoryPolicy registryId @pattern clause quotes the pattern (fixture ecr-public-delete-repository-policy-pattern-mismatch-refused, step task#3) ===
AWS: Smithy DeleteRepositoryPolicy input member registryId -> RegistryId, @pattern "^[0-9]{12}$"; InvalidParameterException (client, 400). Expected clause "must satisfy regular expression [0-9]{12}", bare and unanchored.
Emulator: "must satisfy regular expression '[0-9]{12}'".
Why / Fix: as cause 2 — the same renderer, reached from this operation's registryId validation.
Traces: ecr-public-delete-repository-policy-pattern-mismatch-refused#task#3.

=== Cause 5 of 9: DisassociateRepositories attributes the failure to the wrong member name (fixture ecr-public-disassociate-repositories-associated-name-length-bound, step task#5) ===
AWS: Smithy DisassociateRepositories input members repositoryName and associatedRepositoryName both target RepositoryName (@length 2..205, @pattern); InvalidParameterException (client, 400). Recorded behaviour: when the associatedRepositoryName value breaks the floor, AWS attributes the refusal to the SHAPE-level member name 'repositoryName', not to the input member it arrived on: "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'" (recorded behavior only — the model does not state which name is reported).
Emulator: names the input member — "Invalid parameter at 'associatedRepositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'" — so BOTH the member path and the "Member " qualifier diverge.
Why: the message is the only statement of which parameter was refused; a client keyed on AWS's attribution sees an unknown member name.
Fix: the member attribution used by the ecr-public validation renderer for members targeting RepositoryName, plus the cause-1 qualifier fix.
Traces: ecr-public-disassociate-repositories-associated-name-length-bound#task#5, ecr-public-disassociate-repositories-associated-name-pattern#task#2, ecr-public-disassociate-repositories-associated-name-pattern#task#3.

=== Cause 6 of 9: DescribeEntitledImageTags registryAlias @pattern clause omits AWS's "Member must satisfy regular expression pattern:" form (fixture ecr-public-entitled-image-tags-registry-alias-grammar, step task#2) ===
AWS: Smithy DescribeEntitledImageTags input member registryAlias -> RegistryAliasName, required, @length 2..50, @pattern "^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$"; InvalidParameterException (client, 400). For THIS member the recorded clause is "Member must satisfy regular expression pattern: <unanchored pattern>" — the qualifier "Member ", the word "pattern:" and then the bare pattern, i.e. "Member must satisfy regular expression pattern: [a-z][a-z0-9]+(?:[._-][a-z0-9]+)*".
Emulator: "must satisfy regular expression '[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*'" — no "Member ", no "pattern:", and the pattern quoted.
Why: as cause 2. Note this clause is NOT interchangeable with the registryId form in causes 2/4: AWS's @pattern clause differs per member, so a single global template cannot satisfy both — the renderer must reproduce each member's recorded clause.
Fix: the @pattern branch of the ecr-public validation renderer. Related but DISTINCT: open issue 20261029T173115Z-ecr-public-the-pattern-constraint-invalidparameterexception-message-omits.md reports the same wording defect for CompleteLayerUpload.uploadId; it does not carry this fixture/step, so this cause must be closed and re-replayed on its own key.
Traces: ecr-public-entitled-image-tags-registry-alias-grammar#task#2.

=== Cause 7 of 9: GetRepositoryPolicy registryId @pattern clause quotes the pattern (fixture ecr-public-get-repository-policy-pattern-mismatch-refused, step task#4) ===
AWS: Smithy GetRepositoryPolicy input member registryId -> RegistryId, @pattern "^[0-9]{12}$"; InvalidParameterException (client, 400). Expected clause "must satisfy regular expression [0-9]{12}".
Emulator: "must satisfy regular expression '[0-9]{12}'".
Why / Fix: as cause 2.
Traces: ecr-public-get-repository-policy-pattern-mismatch-refused#task#4.

=== Cause 8 of 9: DescribePremiumRepositories repository-name clause carries the spurious "Member " qualifier (fixture ecr-public-premium-repositories-name-length-bounds, step task#1) ===
AWS: Smithy DescribePremiumRepositories input member repositoryNames -> RepositoryNameList (@length 1..100) whose member targets RepositoryName (@length 2..205, @pattern); InvalidParameterException (client, 400). An element below the floor is refused 400 with "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'" — AWS names the element shape member 'repositoryName'.
Emulator: names 'repositoryName' correctly but emits "Member must have length greater than or equal to 2".
Why / Fix: as cause 1.
Traces: ecr-public-premium-repositories-name-length-bounds#task#1, ecr-public-premium-repositories-name-length-bounds#task#4, ecr-public-premium-repository-names-list-size-bounds#task#1, ecr-public-premium-repository-names-list-size-bounds#task#3.

=== Cause 9 of 9: GetDownloadUrlForPublisherReport reportId @pattern clause omits AWS's "Member must satisfy regular expression pattern:" form (fixture ecr-public-publisher-report-download-url-unknown-report, step task#2) ===
AWS: Smithy GetDownloadUrlForPublisherReport input member reportId -> PublisherReportId, required, @length 1..64, @pattern "^[a-z0-9]+$"; errors InvalidParameterException (client, 400) and PublisherReportNotFoundException. A reportId breaking the pattern is refused by validation BEFORE the report lookup, with clause "Member must satisfy regular expression pattern: [a-z0-9]+".
Emulator: "must satisfy regular expression '[a-z0-9]+'".
Why: a client cannot tell "malformed report id, fix the caller" from "unknown report" if the refusal body does not match; also note the PublisherReportNotFoundException leg for a well-formed unknown reportId is not exercised by this step and stays unverified until this clause is fixed.
Fix: the @pattern branch of the ecr-public validation renderer.
Traces: ecr-public-publisher-report-download-url-unknown-report#task#2.

## Evidence
Replay simparity-wire-aws-v1: steps_total 425, steps_passed 286, steps_mismatched 139, steps_errored 0, steps_blocked 0, score_pct 67.3, divergence_count 28, emulator_up true (admin health 200), bootstrap_signal false. All 28 clusters are service=ecr-public; 7 are marked owned_by an open issue and excluded. Every cause below is verdict=mismatch with expected_status 400 and actual_status 400 — only $.message diverges.

Cause 1 [mismatch] associate-repositories-source-name-length-bounds#task#4 (AssociateRepositories), 3 steps in cluster:
  expected $.message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'"
  actual   $.message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
Cause 2 [mismatch] delete-premium-repository-registry-id-digit-count#task#1 (DeletePremiumRepository):
  expected "...'registryId' failed to satisfy constraint: 'must satisfy regular expression [0-9]{12}'"
  actual   "...'registryId' failed to satisfy constraint: 'must satisfy regular expression '[0-9]{12}''"
Cause 3 [mismatch] ecr-public-batch-delete-image-registry-id-length-bounds#task#2 (BatchDeleteImage), 2 steps:
  expected "...'registryId' failed to satisfy constraint: 'must have a length greater than or equal to 2'"
  actual   "...'registryId' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
Cause 4 [mismatch] ecr-public-delete-repository-policy-pattern-mismatch-refused#task#3 (DeleteRepositoryPolicy): same expected/actual pair as cause 2.
Cause 5 [mismatch] ecr-public-disassociate-repositories-associated-name-length-bound#task#5 (DisassociateRepositories), 3 steps:
  expected "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'"
  actual   "Invalid parameter at 'associatedRepositoryName' failed to satisfy constraint: 'Member must have length greater than or equal to 2'"
Cause 6 [mismatch] ecr-public-entitled-image-tags-registry-alias-grammar#task#2 (DescribeEntitledImageTags):
  expected "...'registryAlias' failed to satisfy constraint: 'Member must satisfy regular expression pattern: [a-z][a-z0-9]+(?:[._-][a-z0-9]+)*'"
  actual   "...'registryAlias' failed to satisfy constraint: 'must satisfy regular expression '[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*''"
Cause 7 [mismatch] ecr-public-get-repository-policy-pattern-mismatch-refused#task#4 (GetRepositoryPolicy): same expected/actual pair as cause 2.
Cause 8 [mismatch] ecr-public-premium-repositories-name-length-bounds#task#1 (DescribePremiumRepositories), 4 steps: same pair as cause 1.
Cause 9 [mismatch] ecr-public-publisher-report-download-url-unknown-report#task#2 (GetDownloadUrlForPublisherReport):
  expected "...'reportId' failed to satisfy constraint: 'Member must satisfy regular expression pattern: [a-z0-9]+'"
  actual   "...'reportId' failed to satisfy constraint: 'must satisfy regular expression '[a-z0-9]+''"

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): RepositoryName @length 2..205 + @pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$; RegistryId @pattern ^[0-9]{12}$; RegistryIdOrAlias @length 2..50; RegistryAliasName @length 2..50 + @pattern ^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$; PublisherReportId @length 1..64 + @pattern ^[a-z0-9]+$; every operation above models InvalidParameterException (client, httpError 400 defaulted).

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture associate-repositories-source-name-length-bounds step task#4 — AssociateRepositories with a repositoryName of 1 character. Assert 400 / InvalidParameterException and message "Invalid parameter at 'repositoryName' failed to satisfy constraint: 'must have length greater than or equal to 2'" (no "Member " prefix).
3. Cause 2: replay delete-premium-repository-registry-id-digit-count step task#1 — DeletePremiumRepository with a registryId that is not 12 digits. Assert the clause is "must satisfy regular expression [0-9]{12}" with the pattern bare and unanchored.
4. Cause 3: replay ecr-public-batch-delete-image-registry-id-length-bounds step task#2 — BatchDeleteImage with a 1-character registryId. Assert the clause "must have a length greater than or equal to 2".
5. Cause 4: replay ecr-public-delete-repository-policy-pattern-mismatch-refused step task#3 and assert the cause-2 clause.
6. Cause 5: replay ecr-public-disassociate-repositories-associated-name-length-bound step task#5 — DisassociateRepositories with a 1-character associatedRepositoryName. Assert the message names 'repositoryName' and uses the cause-1 clause.
7. Cause 6: replay ecr-public-entitled-image-tags-registry-alias-grammar step task#2 — DescribeEntitledImageTags with a registryAlias breaking the alias grammar. Assert "Member must satisfy regular expression pattern: [a-z][a-z0-9]+(?:[._-][a-z0-9]+)*".
8. Cause 7: replay ecr-public-get-repository-policy-pattern-mismatch-refused step task#4 and assert the cause-2 clause.
9. Cause 8: replay ecr-public-premium-repositories-name-length-bounds step task#1 and assert the cause-1 clause with member 'repositoryName'.
10. Cause 9: replay ecr-public-publisher-report-download-url-unknown-report step task#2 — GetDownloadUrlForPublisherReport with a reportId containing characters outside [a-z0-9]. Assert "Member must satisfy regular expression pattern: [a-z0-9]+".
11. Regression guard: the 286 currently passing steps must still pass — in particular the successful CreateRepository/DescribeRepositories legs, so the validation-wording change must not start refusing valid input.
