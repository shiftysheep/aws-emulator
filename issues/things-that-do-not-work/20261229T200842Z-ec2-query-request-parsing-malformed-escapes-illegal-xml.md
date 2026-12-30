Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-describe-vpcs-query-string-grammar-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-describe-vpcs-query-string-grammar-refusals ec2-form-body-malformed-percent-escape-refused ec2-query-parameter-xml-illegal-character-refused-tab-kept ec2-query-request-without-action-or-credentials
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeVpcs|4xx->2xx|$.Response
Issue-Key: ec2|DescribeVpcs|4xx->2xx|status
Issue-Key: ec2|DescribeVpcs|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DescribeVpcs|2xx->4xx|$.DescribeVpcsResponse
Issue-Key: ec2|DescribeVpcs|2xx->4xx|status
Issue-Key: ec2|CreateTags|4xx->2xx|$.Response
Issue-Key: ec2|CreateTags|4xx->2xx|status
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$
Issue-Key: ec2|DescribeVpcs|2xx->2xx|$.DescribeVpcsResponse.vpcSet.item.state
Issue-Key: ec2|DescribeTags|2xx->2xx|$
Issue-Key: ec2|DescribeVpcs|4xx->4xx|$.Response
Issue-Key: ec2|DescribeVpcs|4xx->4xx|$headers.content-type
Issue-Key: ec2|DescribeVpcs|4xx->4xx|status
Issue-Related: 20261221T111651Z-ec2-refused-requests-answer-the-wrong-error-code.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 62c91f1366a03d602b7b1a8c3e830cca4e175faf

# ec2 Query request parsing: malformed escapes, illegal XML characters and a missing Action are not refused (7 causes)

> _Note: this issue was identified against the code base at commit `62c91f1366a03d602b7b1a8c3e830cca4e175faf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeVpcs

## Description
Seven net-new causes in the ec2 Query (ec2Query protocol) request front end: the layer that percent-decodes the query string / form body, resolves the Action, and validates the characters a value may carry. The emulator accepts shapes of request AWS refuses, refuses one AWS accepts, and mis-attributes the refusals it does emit. A fixer must close ALL SEVEN before submitting.

Cause 1 of 7: DescribeVpcs with a VpcId that does not exist is answered 200 with a VPC set instead of being refused.
AWS: Smithy: DescribeVpcs.VpcIds -> VpcIdStringList (ec2 Query member name VpcId.N); EC2 looks every explicitly named id up and refuses the whole call if any one is unknown. Recorded response: HTTP 400, Code 'InvalidVpcID.NotFound', Message "The vpc ID 'vpc-0123456789abcdef0' does not exist" - fixed text "The vpc ID '" ... "' does not exist", with the quoted id taken verbatim from the request's VpcId.N member. (Note that the emulator DOES produce this code and sentence on other spellings of the same request, so the id lookup itself exists; what fails is that this request's VpcId.N never reaches it.)
Emulator: HTTP 200 with a full DescribeVpcsResponse - the named, nonexistent id is silently dropped and the call degrades to an unfiltered describe.
Why: a client that names an id and gets 200 concludes the VPC exists. Worse, the unfiltered describe returns OTHER accounts' VPCs in the response, so a caller reading result[0] operates on the wrong resource instead of handling a not-found.
Fix: the ec2 Query request decoder / parameter binding for indexed list members (VpcId.N) - a parameter the decoder fails to bind must not be dropped; it must reach DescribeVpcs' id-lookup path. This cluster spans three fixtures that each encode the parameter differently (query string, form body, and a body carrying an illegal XML character), which is why it is attributed to the decoder rather than to DescribeVpcs itself.
Traces: ec2-describe-vpcs-query-string-grammar-refusals#task#4 (8 steps in the cluster, spanning ec2-describe-vpcs-query-string-grammar-refusals task#4-task#8, ec2-form-body-malformed-percent-escape-refused task#4-task#5, and ec2-query-parameter-xml-illegal-character-refused-tab-kept task#8).

Cause 2 of 7: a malformed percent-escape in a parameter value is not detected; the raw escape is passed through as a value.
AWS: recorded behavior only - the Smithy model has no trait for percent-decoding. EC2 rejects a request whose query string or form body contains an invalid percent-escape before it binds any parameter. Recorded response: HTTP 400, Code 'InvalidHttpRequest', Message 'The HTTP request is invalid. Reason: Unable to parse request' - entirely fixed text, with 'Unable to parse request' as the reason clause.
Emulator: HTTP 400 but Code 'InvalidVpcID.NotFound' and Message "The vpc ID '%ZZ' does not exist" - the undecodable escape is carried through verbatim as if it were a legitimate id, and the request is refused by the resource lookup instead of by the parser.
Why: the status matches only by accident. A client distinguishing 'my request was malformed' (not retryable, fix the client) from 'that resource is gone' (retryable, re-resolve) is told the wrong one, and any id-shaped garbage that survives decoding will be reported as a missing resource.
Fix: the ec2 Query request decoder - fail percent-decoding of the query string / form body with InvalidHttpRequest before parameters are bound.
Traces: ec2-describe-vpcs-query-string-grammar-refusals#task#9 (2 steps in the cluster, with ec2-query-request-without-action-or-credentials#task#2).

Cause 3 of 7: a DescribeVpcs query-string form AWS accepts is refused 400.
AWS: Smithy: DescribeVpcs (ec2Query, no http binding - httpBindingsInert). Recorded response: HTTP 200 with a DescribeVpcsResponse carrying the probe VPC (vpcSet.item with its cidrBlockAssociationSet, dhcpOptionsId/dhcpOptionsSource, tagSet, instanceTenancy, isDefault and blockPublicAccessStates).
Emulator: HTTP 400 with no DescribeVpcsResponse at all.
Why: this is the false-negative side of the same decoder gap - a legitimate query-string spelling is rejected outright, so a client using that spelling can never read its own VPCs.
Fix: the ec2 Query request decoder - accept the query-string grammar AWS accepts (the step is the accepting case inside the grammar-refusal fixture).
Traces: ec2-describe-vpcs-query-string-grammar-refusals#task#3.

Cause 4 of 7: CreateTags accepts tag keys and values containing characters that cannot be serialized in XML.
AWS: Smithy: CreateTags.Tags -> TagList (required); Tag.Key/Tag.Value are plain strings, so the restriction is not modelled - recorded behavior only. The Query front end refuses a request whose parameter values contain a character that is illegal in XML 1.0 (C0 controls other than tab/CR/LF, and the non-characters U+FFFE/U+FFFF), because the response document could not carry it. Tab (U+0009) is legal and IS kept. Recorded response for the illegal ones: HTTP 400, Code 'InvalidCharacter', Message 'Your request contains an invalid XML character and can not be processed.' - entirely fixed text, naming neither the character nor the member.
Emulator: HTTP 200 - the tag is created.
Why: the emulator stores a value AWS would never admit, so a client gets a successful write that cannot be reproduced against AWS, and every later read of that resource serializes an XML document no conformant parser will accept (see causes 5 and 6).
Fix: the ec2 Query request front end's character validation - screen every decoded parameter value for XML-illegal characters and refuse with InvalidCharacter before the operation handler runs, keeping tab/CR/LF legal.
Traces: ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#2 (2 steps in the cluster, with task#3).

Cause 5 of 7: DescribeVpcs serves back the tags that cause 4 should have refused, so the read-back diverges and never settles.
AWS: recorded behavior only. Because the illegal-character CreateTags calls are refused, the recorded DescribeVpcs read-back shows only the legal tags (the Name tag and the tab-bearing 'note' tag) and reports the VPC state as 'available'.
Emulator: HTTP 200 whose tagSet additionally carries the control-character key/value pair and the U+FFFF-bearing key, and the harness' poll for vpcSet.item.state never observes 'available' (24 attempts) because the response document does not parse.
Why: the response is not well-formed XML, so an SDK client cannot deserialize the describe at all - the failure is not 'extra tags', it is that every DescribeVpcs on the tagged resource becomes unreadable.
Fix: DescribeVpcs' serializer plus the state written by cause 4 - once the write is refused the read-back follows, but the serializer must also never emit an XML-illegal codepoint.
Traces: ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#5.

Cause 6 of 7: DescribeTags serves the same unserializable tags.
AWS: recorded behavior only. Recorded DescribeTagsResponse carries exactly two items for the VPC - the Name tag and the tab-bearing 'note' tag.
Emulator: HTTP 200 with four items, adding the control-character and U+FFFF keys, again producing a document with codepoints that are illegal in XML.
Why: same as cause 5 for the tag-centric read path - ListTags-style clients cannot deserialize the response.
Fix: DescribeTags' serializer plus the state written by cause 4.
Traces: ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#7.

Cause 7 of 7: a Query request with no Action and no credentials is answered 403 instead of 400 InvalidAction, and its error content-type omits the charset.
AWS: recorded behavior only - Action resolution precedes authentication in the ec2 Query front end. Recorded response: HTTP 400, Code 'InvalidAction', Message 'The provided action is not valid for this web service.' - entirely fixed text - served with header content-type 'text/xml;charset=UTF-8'.
Emulator: HTTP 403 with no Response document matching, and content-type 'text/xml' with the charset parameter dropped.
Why: the ordering is observable: a client that sent a typo'd or absent Action is told its credentials are bad and will rotate or re-sign them forever instead of fixing the Action. The missing charset also makes strict clients decode the error body with the wrong default encoding.
Fix: the ec2 Query request front end - resolve and validate Action before the auth check, and set content-type 'text/xml;charset=UTF-8' on error responses.
Traces: ec2-query-request-without-action-or-credentials#task#4.

Related open issues that do NOT cover these: 20261227T074755Z-ec2-refusals-answer-the-wrong-error-code-and--r2.md and 20261229T034022Z-ec2-parameter-refusal-error-codes-and-messages-do.md both concern per-operation refusal wording, not the Query front end's decoding, character screening or Action resolution; none of these seven steps is owned by an open issue.

## Evidence
Cause 1 - ec2-describe-vpcs-query-string-grammar-refusals#task#4 (DescribeVpcs): expected status 400 with {'Errors': {'Error': {'Code': 'InvalidVpcID.NotFound', 'Message': "The vpc ID 'vpc-0123456789abcdef0' does not exist"}}}; actual status 200 with a full DescribeVpcsResponse (no Response/error element at all). 8 affected steps across 3 fixtures.
Cause 2 - ec2-describe-vpcs-query-string-grammar-refusals#task#9 (DescribeVpcs): expected Code 'InvalidHttpRequest' / Message 'The HTTP request is invalid. Reason: Unable to parse request'; actual Code 'InvalidVpcID.NotFound' / Message "The vpc ID '%ZZ' does not exist" (status 400 both sides). 2 affected steps.
Cause 3 - ec2-describe-vpcs-query-string-grammar-refusals#task#3 (DescribeVpcs): expected status 200 with DescribeVpcsResponse.vpcSet.item populated; actual status 400, DescribeVpcsResponse missing.
Cause 4 - ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#2 (CreateTags): expected status 400 with Code 'InvalidCharacter' / Message 'Your request contains an invalid XML character and can not be processed.'; actual status 200 with no error document. 2 affected steps (task#2, task#3).
Cause 5 - ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#5 (DescribeVpcs): expected tagSet of two items ('Name', and 'note' = 'a\tb'); actual tagSet of four, adding key 'note-ctl' value 'a\x01b' and key 'note\uffff' value 'b'; additionally $.DescribeVpcsResponse.vpcSet.item.state polled 24 times and never observed 'available' (got None).
Cause 6 - ec2-query-parameter-xml-illegal-character-refused-tab-kept#task#7 (DescribeTags): expected two tagSet items for vpc-...; actual four, adding the 'note-ctl' (value 'a\x01b') and 'note\uffff' (value 'b') items.
Cause 7 - ec2-query-request-without-action-or-credentials#task#4 (DescribeVpcs): expected status 400 with Code 'InvalidAction' / Message 'The provided action is not valid for this web service.' and header content-type 'text/xml;charset=UTF-8'; actual status 403 and content-type 'text/xml'.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-describe-vpcs-query-string-grammar-refusals at steps task#3, task#4 and task#9; fixture ec2-query-parameter-xml-illegal-character-refused-tab-kept at steps task#2, task#5 and task#7; and fixture ec2-query-request-without-action-or-credentials at step task#4.
4. Each step returns the status/code/message/body quoted under Evidence instead of the recorded AWS response.
