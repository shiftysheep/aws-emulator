Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr-public.describe-premium-repositories-quotes-a-foreign-page-token-as-invalid
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public.describe-premium-repositories-quotes-a-foreign-page-token-as-invalid|run#11|AssertionError|assert (code, message) == expected, (
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 0da5ee3097a0158f8b7f642fe10b10cacb311e5a

# ECR Public: a foreign/undecodable nextToken is refused with the generic "Invalid parameter at 'NextToken' failed to satisfy constraint" template instead of AWS's "The next token <token> is invalid"

> _Note: this issue was identified against the code base at commit `0da5ee3097a0158f8b7f642fe10b10cacb311e5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePremiumRepositories

## Description
Behavioral replay of simparity-behavioral-aws-v1 against this checkout: 128/140 passed (91.4%); ecr-public 128/139, ecr-public__iam 0/1. The emulator IS serving and ecr-public IS bootstrapped (service-com-amazonaws-ecrpublic-spencerfrontendservice is in the bootstrapped set; the only pending service is kiroadmin), so this is NOT a bootstrap gap. Of the 12 failures, 2 clusters are marked ALREADY FILED (unimplemented AssociateRepositories / SetPremiumRepositoryPolicy scaffold stubs, 4 checks) and 5 are marked OWNED by open issues and are skipped. Exactly ONE net-new root cause is filed here. (One further surviving failure, ecr-public.response-shapes-omit-private-ecr-only-members, is NOT filed: see the note at the end of this description.)

=== Cause 1 of 1: the InvalidParameterException message for a pagination token this service did not mint uses a non-AWS template and never quotes the rejected token ===

AWS: Smithy (services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json) models DescribePremiumRepositories with input member nextToken -> com.amazonaws.ecrpublic#NextToken and @paginated {inputToken: nextToken, outputToken: nextToken, items: repositories, pageSize: maxResults}; its modelled errors include InvalidParameterException (client, httpError 400, doc "The specified parameter is invalid. Review the available parameters for the API request."). A nextToken is scoped to the listing that MINTED it: a cursor minted by DescribeRepositories is not a DescribePremiumRepositories cursor, so refusing it 400 InvalidParameterException is correct and the emulator does refuse it. What AWS states in the body is the token-specific clause, which QUOTES the token it rejected:
  "The next token <token> is invalid"
Its FIXED text is "The next token " and " is invalid"; its single VARIABLE part is <token>, the nextToken value taken verbatim from the request. No member path and no constraint clause appear. (recorded behavior only for the exact wording - the model documents InvalidParameterException only generically; the behavioral check asserts this template, and the token it interpolates is whatever that run's DescribeRepositories issued, never a literal from one run.)

Emulator: HTTP status 400 and Error.Code InvalidParameterException are both CORRECT - the cross-listing refusal itself is implemented (describe_premium_repositories.rs rejects a cursor that does not name a premium-listing order key). Only the message diverges: it answers
  "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'"
Two divergences from AWS's fixed text: (a) the whole "Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'" framing is AWS's clause for a MEMBER-CONSTRAINT violation, not for a well-formed-but-foreign cursor, and (b) the rejected token is never interpolated - the emulator deliberately omits it ("The rejected token itself is never quoted back"), where AWS's message is built around it. The member path it quotes is the PascalCase shape name 'NextToken' rather than the wire member nextToken, which compounds the mismatch.

Why: the token is the only thing that identifies WHICH cursor was rejected. A client that pages several listings concurrently (free repositories, premium repositories, images, image tags) and logs or re-drives on failure cannot tell from the emulator's body which of its in-flight cursors was refused, and any consumer or conformance harness matching AWS's "The next token ... is invalid" clause extracts nothing. Because the check aborts on this assertion, the second leg of the same scenario - that the SAME token still continues the DescribeRepositories listing that issued it (maxResults=1, nextToken=<token> returning one repository) - was never exercised and its fidelity is unknown from this run; it should be confirmed once the message is corrected.

Fix: the shared invalid-page-token refusal rendering for this service, not the one operation's handler: services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs invalid_token_message() is the single renderer, consumed by decode_page_token() and by the per-listing "token minted by another listing" guards in the Describe* handlers. It must emit AWS's token-quoting clause - the fixed text "The next token " + the request's nextToken value + " is invalid" - and must therefore be given the offending token value, which it currently does not receive. Distinct from open issue 20261029T173115Z-ecr-public-the-pattern-constraint-invalidparameterexception-message-omits.md: that one reports the @pattern branch of the input-validation layer mis-wording the "Member must satisfy regular expression pattern:" clause; it does not carry this check's replay key and does not cover the pagination-token clause, which is a different message rendered from a different place. Because invalid_token_message() is shared, the fix also changes the refusal text of DescribeRepositories, DescribeImages, DescribeImageTags and DescribePremiumRepositories alike - keep the 400/InvalidParameterException classification and the refusal itself exactly as they are.

Traces: ecr-public.describe-premium-repositories-quotes-a-foreign-page-token-as-invalid (GROUP pagination; tags axis:rejection, cap:c2, concern:negative-classes, plane:control).

NOT FILED, reported for the record: ecr-public.response-shapes-omit-private-ecr-only-members fails with "DescribeImages.imageDetails[0] carries unmodeled member(s) ['repositoryType']", but that check hardcodes the member sets of the 2020-10-30 public ecr-public model, while THIS service's on-disk model declares ImageDetail.repositoryType -> RepositoryType (and also subjectManifestDigest, imageStatus, scheduledDeletionAt), and open issue 20261223T022507Z-ecr-public-describeimages-omits-the-modelled-repositorytype-member.md requires the emulator to EMIT repositoryType on every imageDetails entry. The emulator conforms to its model of record here, so filing a work item to drop the member would directly contradict that open issue; it is called out in the sweep's final report instead.

## Evidence
Replay: simparity-behavioral-aws-v1. Total 128/140 passed (91.4%); mismatched 11, errored 1, skipped 0, unloadable 0. Per-service: ecr-public 128/139 (92%, 11 failed), ecr-public__iam 0/1 (1 failed). emulator serving, bootstrap_signal false.

Skipped as already covered: associate-repositories-refuses-two-free-repositories and premium-operations-on-a-free-repository-name-rejected (ALREADY FILED - unimplemented AssociateRepositories / SetPremiumRepositoryPolicy stubs, 2 checks each); describe-registries-alias-record-is-fully-populated, pushed-image-is-anonymously-pullable-over-the-registry-v2-api, repository-uri-and-arn-are-alias-scoped-and-regionless, server-side-repository-uri-server-assigned (OWNED by 20261218T130130Z-ecr-public-published-registry-authority-has-no-public.md); registry-catalog-display-name-round-trip-and-limit (OWNED by 20261029T104628Z-ecr-public-putregistrycatalogdata-still-refuses-the-suite-s.md); ecr-public__iam.iam-policy-without-create-repository-blocks-only-that-action (OWNED by 20261225T014942Z-ecr-public-iam-createrepository-describerepositories-publish-repositoryuri-as.md).

Cause 1 - [mismatch] ecr-public.describe-premium-repositories-quotes-a-foreign-page-token-as-invalid:

The check creates two FREE repositories (CreateRepository succeeds), confirms DescribeRepositories(repositoryNames=[repo]) returns exactly that repository, then calls DescribeRepositories(maxResults=1) and gets a non-empty string nextToken - all of which PASS, so the free-tier listing and its cursor minting work. It then calls DescribePremiumRepositories(maxResults=1, nextToken=<that token>).

  expected: ("InvalidParameterException", "The next token <token> is invalid")   # <token> = the value DescribeRepositories just issued
  observed: ("InvalidParameterException", "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'")
  harness (check_ecr_public_describe_premium_repositories_quotes_a_foreign_page_token_as_invalid.py line 64):
    AssertionError: DescribePremiumRepositories with a repository-listing token answered ('InvalidParameterException', "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'")

The error CODE matches and the call is correctly refused (not a wrongly-refused operation, and not a regression of any fixed issue); the divergence is confined to Error.Message.

Code corroboration in this checkout:
- services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/state.rs:3056-3061 - invalid_token_message() returns format!("Invalid parameter at '{NEXT_TOKEN_PARAMETER}' failed to satisfy constraint: 'Invalid next token provided'"), with NEXT_TOKEN_PARAMETER = "NextToken" (state.rs:3048); the doc comment at state.rs:3050-3055 states the design intent that "The rejected token itself is never quoted back".
- services/service-com-amazonaws-ecrpublic-spencerfrontendservice/src/ops/describe_premium_repositories.rs:214-229 - decode_page_token() failures and the names_a_premium_listing_order_key() guard both refuse via invalid_parameter(crate::state::invalid_token_message()).

Model corroboration (smithy_query, model_path services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): DescribePremiumRepositories input nextToken -> NextToken, maxResults -> MaxResults (range 1..1000); paginated {inputToken nextToken, outputToken nextToken, items repositories, pageSize maxResults}; errors InvalidParameterException (client, 400), LimitExceededException, RepositoryNotFoundException, ServerException (500), UnsupportedCommandException. DescribeRepositories is paginated over the same NextToken shape.

Unverified because the check aborts here: the final leg asserting that the same token still continues the DescribeRepositories listing that issued it (DescribeRepositories(maxResults=1, nextToken=<token>) returning exactly 1 repository) was never exercised in this run.

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-behavioral-aws-v1 ecr-public suite (run_behavioral_suite).
2. Replay ecr-public.describe-premium-repositories-quotes-a-foreign-page-token-as-invalid.
3. Cause 1: create two FREE repositories with CreateRepository, call DescribeRepositories(maxResults=1) and keep the returned nextToken, then call DescribePremiumRepositories(maxResults=1, nextToken=<that token>). Assert HTTP 400 and Error.Code InvalidParameterException (the emulator already satisfies both) AND Error.Message exactly "The next token " + <that token> + " is invalid". The emulator instead answers "Invalid parameter at 'NextToken' failed to satisfy constraint: 'Invalid next token provided'", quoting a member path and a constraint clause and omitting the token.
4. Confirm the shared renderer is fixed, not just this call site: send a syntactically undecodable nextToken (e.g. "not-a-token") to DescribeRepositories, DescribeImages and DescribeImageTags and assert each answers the same token-quoting message with that request's own token value interpolated. invalid_token_message() in src/state.rs is the single renderer for all of them and currently takes no token argument.
5. Verify the leg this cause masked: in the same check, DescribeRepositories(maxResults=1, nextToken=<token>) must still return exactly 1 repository - a foreign-token refusal on the premium listing must not invalidate the cursor for the listing that minted it.
6. Regression guard: the refusal must stay a 400 InvalidParameterException (not a 200 empty page and not RepositoryNotFoundException), and the other 128 currently passing checks - including every paginated DescribeRepositories/DescribeImages/DescribeImageTags success path - must still pass.
