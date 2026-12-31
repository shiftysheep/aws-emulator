Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-microvms-auth-token-empty-port-list-refused
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-microvms-auth-token-empty-port-list-refused lambda-microvms-create-image-code-artifact-uri-length-edge lambdamicrovms-create-image-egress-connector-length-edge lambdamicrovms-tag-resource-arn-grammar lambdamicrovms-tag-resource-identifier-length-edge lambdamicrovms-untag-tag-key-pattern-edge lambdamicrovms-auth-token-range-start-port-bounds
Issue-Shape-Id: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Key: lambda-microvms|CreateMicrovmAuthToken|4xx->4xx|$.message
Issue-Key: lambda-microvms|CreateMicrovmImage|4xx->4xx|$.message
Issue-Key: lambda-microvms|UntagResource|4xx->4xx|$.message
Issue-Key: lambda-microvms|UntagResource|4xx->4xx|$headers.x-amzn-errortype
Issue-Related: 20261229T135547Z-lambda-microvms-modeled-input-constraints-are-not-enforced.md
Issue-Finder-Service: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Trace-Services: com.amazonaws.lambdamicrovms#LambdaMicrovms
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# lambda-microvms: 400/404 error bodies and the x-amzn-errortype header diverge from AWS wording

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMicrovmAuthToken

## Description
Six causes, all in the lambdamicrovms service: the emulator returns the right HTTP status and the right error code, but the error body's message text and the error-type header are not what AWS emits, so every client that reads the error detail reads something AWS never sends. Each cause below is a separate defect and all six must be closed.

Cause 1 of 6: the validation message for an empty allowedPorts list omits the rejected value.
AWS: Smithy com.amazonaws.lambdamicrovms#CreateMicrovmAuthToken, POST /2025-09-09/microvms/{microvmIdentifier}/auth-token, modeled error ValidationException (errorKind=client, @httpError 400). Input member allowedPorts is @required and targets ListOfPortSpecification with @length min 1. For an empty list AWS answers 400 with message '1 validation error detected: Value '[]' at 'allowedPorts' failed to satisfy constraint: Member must have length greater than or equal to 1'. The fixed text includes the rendered rejected value in single quotes - for an empty list that rendering is '[]' - followed by ' at '<member path>' failed to satisfy constraint: Member must have length greater than or equal to <min>'.
Emulator: 400 ValidationException with '1 validation error detected: Value at 'allowedPorts' failed to satisfy constraint: Member must have length greater than or equal to 1' - the "Value '<rendered value>'" slot collapses to the bare word 'Value' whenever the rejected value is a collection.
Why: clients and operators parse the quoted value out of the message to report what was rejected; the emulator's message is not the AWS sentence and a parser expecting "Value '...'" either fails or reports an empty value.
Fix: the shared validation-error message formatter in the lambdamicrovms service crate - render collection values (empty list as '[]') into the quoted value slot.
Traces: lambda-microvms-auth-token-empty-port-list-refused#task#1.

Cause 2 of 6: CreateMicrovmImage replaces the standard validation sentence with bespoke prose.
AWS: CreateMicrovmImage's codeArtifact targets union CodeArtifact, member uri -> NonBlankString @length min 1 max 2048 @pattern ^[^\s]+$; egressNetworkConnectors targets NetworkConnectorList (@length max, members @length min 1 max 2048). A value violating two constraints yields both, joined by '; ', e.g. for an empty uri: '2 validation errors detected: Value '' at 'codeArtifact.uri' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'codeArtifact.uri' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\s]+'. Fixed text: '<N> validation error(s) detected: ' then one 'Value '<v>' at '<path>' failed to satisfy constraint: <constraint phrase>' clause per violation; N, v, path and the constraint phrase come from the request and the model.
Emulator: 400 with a hand-written sentence instead - 'CodeArtifact URI must be a valid S3 URI in the format: s3://<bucket>/<key>' - carrying no member path, no rejected value and no constraint list. The same cluster covers the egressNetworkConnectors length edges, where the member path and constraint text are likewise replaced.
Why: the message is neither AWS's text nor machine-parseable; a client that surfaces the failing member path to its user, or that counts the reported violations, gets nothing it can use, and the prose implies a format rule AWS does not state here.
Fix: CreateMicrovmImage's validation in the lambdamicrovms service crate - raise model-constraint violations through the shared validation formatter instead of bespoke per-member prose.
Traces: lambda-microvms-create-image-code-artifact-uri-length-edge#task#2, lambdamicrovms-create-image-egress-connector-length-edge#task#1, lambdamicrovms-create-image-egress-connector-length-edge#task#2.

Cause 3 of 6: TagResource's resource-ARN pattern message quotes a truncated pattern.
AWS: TagResource/UntagResource input member Resource is @httpLabel @required, target TaggableResource, @length min 1 max 10000 with an ARN @pattern. For an ARN that does not match, AWS answers 400 ValidationException with '1 validation error detected: Value '<the ARN sent>' at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: <the service's full pattern>'. The pattern quoted in the message is a fixed part of the sentence and, as recorded, ends with the alternatives '...|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9])'.
Emulator: emits the same sentence but with the pattern cut short after '(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})' - the trailing 'runtime/...' alternative is missing, so the quoted pattern differs from AWS's byte for byte.
Why: a client or test that compares the returned pattern against the documented one, or that re-applies it locally to decide which ARNs are taggable, derives a narrower rule than AWS's.
Fix: the TaggableResource pattern constant used by the TagResource/UntagResource validation in the lambdamicrovms service crate - carry the service's full alternation (note the on-disk model's own pattern also differs from the recorded text; the recorded AWS sentence is the requirement).
Traces: lambdamicrovms-tag-resource-arn-grammar#task#2, lambdamicrovms-tag-resource-identifier-length-edge#task#1, lambdamicrovms-tag-resource-identifier-length-edge#task#2.

Cause 4 of 6: UntagResource reports a bad tag key per list member instead of per parameter.
AWS: UntagResource input member TagKeys is @required @httpQuery('tagKeys'), target TagKeyList whose member targets TagKey (@length min 1 max 128, @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$). For a key outside that class AWS answers 400 ValidationException with '1 validation error detected: Value '[<the keys sent>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]' - the value slot is the whole list rendered in square brackets, the path is the parameter name 'tagKeys', and the constraint is the full bracketed list of the member's constraints.
Emulator: '1 validation error detected: Value '<the single key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)' - it names an indexed member path and only the one constraint that failed.
Why: the member path and the constraint list are what a client shows the user and what tests assert on; an indexed path like 'tagKeys.1.member' does not exist in AWS's vocabulary for this error, so error-text assertions and user-facing messages both diverge.
Fix: the tag-key validation shared by TagResource/UntagResource in the lambdamicrovms service crate - aggregate member violations onto the parameter and emit the bracketed constraint list.
Traces: lambdamicrovms-untag-tag-key-pattern-edge#task#1.

Cause 5 of 6: the x-amzn-errortype response header carries an internal Coral namespace suffix.
AWS: this is a restJson1 service; its error responses identify the error shape in the x-amzn-errortype header, and the recorded responses carry only the error code token (e.g. 'ValidationException', 'ResourceNotFoundException') - recorded behavior only, the model states no value for the header.
Emulator: appends an internal namespace URL, e.g. 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/' (and 'ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/' on 404s), on every modeled error of this service.
Why: SDKs and hand-written clients that match the header value, rather than splitting it, fail to classify the error at all, and the leaked internal hostname is not something AWS ever returns.
Fix: the restJson1 error serializer for the lambdamicrovms service crate - set x-amzn-errortype to the bare error shape name.
Traces: lambdamicrovms-tag-resource-arn-grammar#task#1 (same header divergence also visible on lambdamicrovms-tag-key-pattern-grammar#task#1 and lambdamicrovms-untag-tag-key-pattern-edge#task#1).

Cause 6 of 6: CreateMicrovmAuthToken's 404 message names an identifier other than the one requested.
AWS: CreateMicrovmAuthToken's microvmIdentifier is @httpLabel @required (target MicrovmIdentifier, @length min 1 max 256), modeled error ResourceNotFoundException (@httpError 404). When the identifier resolves to no MicroVM, AWS answers 404 with 'MicroVM not found: <microvmIdentifier>': 'MicroVM not found: ' is fixed text and the trailing value is the {microvmIdentifier} path label taken verbatim from the request URI.
Emulator: returns 404 ResourceNotFoundException whose message names a MicroVM identifier held in its own state rather than the label that was sent, so the message does not identify the MicroVM the caller asked about.
Why: a client that parses or logs the message to say which MicroVM is missing, or that correlates a 404 back to one of several concurrent auth-token calls, is told about a different resource than the one it requested.
Fix: the shared MicroVM lookup error path behind CreateMicrovmAuthToken in the lambdamicrovms service crate - interpolate the request's microvmIdentifier path label into the message template.
Traces: lambda-microvms-auth-token-empty-port-list-refused#task#2, lambdamicrovms-auth-token-range-start-port-bounds#task#3, lambdamicrovms-auth-token-range-start-port-bounds#task#4.

Related open issues, none of which carries these replay keys: 20261227T135259Z-lambda-microvms-over-length-path-label-400-refusals.md (over-length path-label 400 text, which owns the imageVersion/Resource label clusters but not these), 20261228T205538Z-lambda-microvms-getmicrovm-404-resourcenotfoundexception-message-emits-the.md and the wire issue it names for the GetMicrovm/SuspendMicrovm/... 404 placeholder - cause 6 here is the same shared lookup error path seen from CreateMicrovmAuthToken, reported with a state-held id rather than a placeholder.

## Evidence
Wire corpus simparity-wire-aws-v1 replay, 6 divergence clusters (verdict mismatch), all service lambda-microvms. Status and error code agree with AWS in every one; the message text and/or the x-amzn-errortype header diverge.

1) lambda-microvms-auth-token-empty-port-list-refused#task#1, CreateMicrovmAuthToken, 400 -> 400:
   $.message: expected "1 validation error detected: Value '[]' at 'allowedPorts' failed to satisfy constraint: Member must have length greater than or equal to 1"
                  got "1 validation error detected: Value at 'allowedPorts' failed to satisfy constraint: Member must have length greater than or equal to 1"

2) lambda-microvms-create-image-code-artifact-uri-length-edge#task#2 (+ lambdamicrovms-create-image-egress-connector-length-edge#task#1, #task#2), CreateMicrovmImage, 400 -> 400:
   $.message: expected "2 validation errors detected: Value '' at 'codeArtifact.uri' failed to satisfy constraint: Member must have length greater than or equal to 1; Value '' at 'codeArtifact.uri' failed to satisfy constraint: Member must satisfy regular expression pattern: [^\s]+"
                  got 'CodeArtifact URI must be a valid S3 URI in the format: s3://<bucket>/<key>'

3) lambdamicrovms-tag-resource-arn-grammar#task#2 (+ lambdamicrovms-tag-resource-identifier-length-edge#task#1, #task#2), TagResource, 400 -> 400:
   $.message: expected "... at 'resource' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:(aws[a-zA-Z-]*):lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:(function:...|layer:...|code-signing-config:csc-[a-z0-9]{17}|event-source-mapping:...|(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64}|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9])"
                  got the same sentence ending at "(capacity-provider|network-connector):[a-zA-Z0-9-_]{1,64})" - the 'runtime/...' alternative is absent.

4) lambdamicrovms-untag-tag-key-pattern-edge#task#1, UntagResource, 400 -> 400:
   $.message: expected "1 validation error detected: Value '[team#owner]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)]"
                  got "1 validation error detected: Value 'team#owner' at 'tagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ([\p{L}\p{Z}\p{N}_.:/=+\-@]*)"
   $headers.x-amzn-errortype: shape_mismatch, got 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/'

5) lambdamicrovms-tag-resource-arn-grammar#task#1, TagResource, 400 -> 400:
   $headers.x-amzn-errortype: shape_mismatch (expected the bare error-code token as recorded), got 'ValidationException:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/'

6) lambda-microvms-auth-token-empty-port-list-refused#task#2 (+ lambdamicrovms-auth-token-range-start-port-bounds#task#3, #task#4), CreateMicrovmAuthToken, 404 -> 404:
   $.message: expected 'MicroVM not found: <the identifier sent in the request URI>', got 'MicroVM not found: <an identifier from the emulator's own state>'

Quoted tag keys, ARNs, URIs and identifiers are per-run fillers of the message templates; the fixed text, the member paths ('allowedPorts', 'codeArtifact.uri', 'resource', 'tagKeys', 'tags'), the constraint phrases and the pattern text are the requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point a lambda-microvms client at its data listener.
2. Cause 1: CreateMicrovmAuthToken(microvmIdentifier=<an existing microvm>, expirationInMinutes=5, allowedPorts=[]) -> 400; observe the message says 'Value at 'allowedPorts'' instead of "Value '[]' at 'allowedPorts'".
3. Cause 2: CreateMicrovmImage(..., codeArtifact={'uri': ''}) -> 400; observe 'CodeArtifact URI must be a valid S3 URI in the format: s3://<bucket>/<key>' instead of the '2 validation errors detected: ...' sentence. Repeat with an over-length egressNetworkConnectors entry for the same substitution.
4. Cause 3: TagResource on an ARN that does not match the taggable-resource pattern (e.g. a 'microvm:' ARN) with any valid tag -> 400; compare the quoted regular expression in the message with AWS's: the trailing '|runtime/[a-z0-9]([a-z0-9_.-]{0,126})?[a-z0-9]' alternative is missing.
5. Cause 4: UntagResource(Resource=<valid taggable ARN>, tagKeys=['team#owner']) -> 400; observe path 'tagKeys.1.member' and a single constraint instead of path 'tagKeys' with the bracketed constraint list.
6. Cause 5: inspect the x-amzn-errortype header on any of the above error responses; it reads '<Code>:http://internal.amazon.com/coral/com.amazonaws.lambda.microvms/' instead of '<Code>'.
7. Cause 6: CreateMicrovmAuthToken against a microvmIdentifier that exists in no state entry, in an environment where at least one MicroVM does exist -> 404; observe the message names a different identifier than the one in the request URI. Repeat with a second bogus identifier to confirm the requested label is never echoed.
8. Or re-replay the wire corpus fixtures/steps listed under Traces for each cause.
