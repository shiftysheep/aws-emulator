Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-pagination-and-limit-validation
Issue-Step: task#7
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-pagination-and-limit-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListAnswers|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: f5e0cc16296a90033096f0d559324df9f9ef731e

# ListAnswers NextToken is an internal offset cursor, not an AWS-shaped continuation token

> _Note: this issue was identified against the code base at commit `f5e0cc16296a90033096f0d559324df9f9ef731e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAnswers

## Description
One cause.

Cause 1 of 1: ListAnswers returns a paginated page whose NextToken is the emulator's internal cursor rather than an opaque, AWS-shaped continuation token.

AWS: ListAnswers is modelled @paginated with inputToken/outputToken NextToken and pageSize MaxResults (Smithy: ListAnswers.paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; http GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers, 200). The token member targets com.amazonaws.wellarchitected#NextToken, a string constrained only by @pattern ^[A-Za-z0-9+\/=_-]+$ and documented as "The token to use to retrieve the next set of results." The model therefore says nothing about the token's internal composition, so the requirement here is recorded behavior only: the recording for this step carries a NextToken that the corpus asserts by SHAPE rather than by value (expected '<shaped-not-asserted>'), i.e. an opaque continuation token of AWS's form whose per-run bytes are allowed to vary but whose form is not. AWS's ListAnswers continuation token is an opaque blob carrying no client-visible structure.

Emulator: the step answers 200 with a NextToken that does not conform to that shape class. The served token is composed of a decimal page-offset prefix, a '-' separator and a random URL-safe suffix — the replay recorded the form '<offset>-<random url-safe suffix>' for this step. The leading offset-and-hyphen prefix is the emulator's own cursor state rendered verbatim into the wire field, which is why a shape assertion that deliberately tolerates per-run token bytes still diverges. The token does satisfy the model's @pattern, so this is a divergence in the token's form, not a constraint violation; every other field of the page matches.

Why: the token is contractually opaque, so a client is entitled to treat it as a meaningless blob and only to round-trip it. By publishing the page offset in the clear the emulator invites, and validates, client or test code that parses, arithmetic-increments or synthesises tokens ("next page is offset+N"), and that code then fails against real AWS, whose token carries no offset. It also makes the emulator unusable for exercising the inverse case — a client or SDK paginator that asserts the token is an unparseable continuation handle, or a recorded-token comparison across a page sequence, sees structure AWS never emits. Nothing about the page contents is wrong, so the defect is silent until the client depends on token opacity.

Fix: the NextToken encoder used by ListAnswers' pagination in the wellarchitected service crate — the shared next-token helper its list handlers call to project the internal cursor onto the wire. The cursor should be serialised into an opaque token of AWS's form (encode the cursor, do not render the raw offset and separator into the token text) and decoded symmetrically on the way back in, so that the token stays within the modelled @pattern while exposing no page offset.

Traces: wellarchitected-pagination-and-limit-validation#task#7 (ListAnswers, 200 -> 200, $.NextToken shape_mismatch against the recorded opaque token). This cluster has a single affected step. Adjacent but distinct open issues on the same fixture/service that do NOT cover it: 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md (ListAnswers PillarId ValidationException message, task#6 of the same fixture) and 20261229T140128Z-wellarchitected-validationexception-responses-omit-reason-and-fields-and-reword.md (error-shape wording) — both concern error responses, whereas this is a successful 200 page's token form.

## Evidence
Replay step wellarchitected-pagination-and-limit-validation#task#7, operation ListAnswers.

Expected (recorded AWS response): status 200, $.NextToken present and asserted by shape ('<shaped-not-asserted>') — an opaque continuation token.
Actual (emulator): status 200, $.NextToken = '0-fTQqXNZcwpCb8zNIbwFyZUUtZ6DDfLOISR3LE6ylbm4MirkR8HZnmkyvAz8xT_MdBzJI6_LMfIWObgXTs'.
Verdict: mismatch; divergence_key service=wellarchitected|ListAnswers|status=200->200|keys=$.NextToken.

Reading of the actual value (the literal bytes above are this run's and are NOT the requirement): the fixed, structural part is the '<decimal-offset>' + '-' prefix the emulator always emits; the trailing suffix is a per-run random string and is correctly allowed to vary. It is the presence of the offset prefix — not the suffix bytes — that fails the shape assertion, since the assertion already tolerates a differing opaque token.

Model grounding: Smithy com.amazonaws.wellarchitected#NextToken — string, @pattern ^[A-Za-z0-9+\/=_-]+$, doc "The token to use to retrieve the next set of results."; ListAnswers @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}. The emitted token satisfies the pattern, so the model does not reject it; the divergence is against recorded behavior, which is cited as such.

Status, error code and error message are not at issue for this step: both sides are 200 with no error.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture wellarchitected-pagination-and-limit-validation up to step task#7: it creates a workload/lens review and calls ListAnswers with a MaxResults smaller than the number of answers in the lens, so the response must be a partial page carrying a continuation token.
3. Equivalently by hand: GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers?MaxResults=<n less than the answer count> against the emulator's data listener.
4. Read $.NextToken from the 200 response. Observed: a token beginning with a decimal page offset followed by '-' and a random URL-safe suffix. Expected: an opaque continuation token exposing no page offset (the corpus asserts this member by shape, so any AWS-shaped opaque token passes and only the offset-prefixed form fails).
5. Confirm the fix by re-replaying wellarchitected-pagination-and-limit-validation#task#7 and checking that the token still round-trips as the NextToken input of the following page request.
