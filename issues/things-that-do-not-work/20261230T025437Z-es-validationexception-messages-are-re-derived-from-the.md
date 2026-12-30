Issue-Source: trace-sweep-divergence
Issue-Trace: es-associate-package-domain-name-length-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: es-associate-package-domain-name-length-bounds es-authorize-vpc-endpoint-access-account-digits-grammar es-describe-domains-name-member-length-bounds es-describe-packages-filter-value-underscore-off-pattern es-outbound-connection-destination-domain-name-length-bounds
Issue-Shape-Id: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Key: es|AssociatePackage|4xx->4xx|$.message
Issue-Key: es|AuthorizeVpcEndpointAccess|4xx->4xx|$.message
Issue-Key: es|DescribeElasticsearchDomains|4xx->4xx|$.message
Issue-Key: es|DescribePackages|4xx->4xx|$.message
Issue-Key: es|CreateOutboundCrossClusterSearchConnection|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Trace-Services: com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015
Issue-Commit: 6f87acc96f630f0495ebc6f1871e63c549a98526

# es ValidationException messages are re-derived from the model instead of AWS's text (5 causes)

> _Note: this issue was identified against the code base at commit `6f87acc96f630f0495ebc6f1871e63c549a98526`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackage

## Description
The legacy Elasticsearch Service (`es`) input-constraint refusals all land on the right status (400) with the right error class, but the `message` string is re-derived from the Smithy model by the emulator's own constraint-validation framework rather than reproducing the service's constraint-violation text. Five distinct renderings diverge: the rejected value is injected where AWS omits it, pattern anchors are stripped where AWS keeps them, a list member's path is indexed one level deeper than AWS reports it (and only the pattern of the member's constraint bundle is reported), and multiple diagnostics in one message come out in a different order. All five are produced by the same shared message builder, so they are bundled as one root-cause family. 5 causes follow; a fixer must close all five before submitting.

Cause 1 of 5 — AssociatePackage's over-long domainName refusal injects the rejected value, which AWS omits (fixture `es-associate-package-domain-name-length-bounds`, step `task#5`).
AWS: Smithy (com.amazonaws.elasticsearchservice#AmazonElasticsearchService2015): AssociatePackage POST /2015-01-01/packages/associate/{PackageID}/{DomainName}; DomainName is @httpLabel @required, target DomainName with @length min 3 max 28 and @pattern ^[a-z][a-z0-9\-]+$; modelled 400 refusals are BaseException (httpError defaulted 400) and ValidationException (400). The recording shows the refusal message for this member as the fixed text "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" — i.e. the sentence names the member path ('domainName') and the limit (28) but contains NO rendering of the rejected value. Recorded behavior only for the value-omission rule (the model states the constraint, not the message form).
Emulator: same status 400 and same sentence skeleton, but with the rejected value spliced in: "1 validation error detected: Value 'sim2real-es-dom-cc369ad25bcax' at 'domainName' failed to satisfy constraint: Member must have length less than or equal to 28". The quoted domain name is a value taken from the request, not fixed text; the fixed text is everything around it, and the only variable parts AWS's form carries are the member path and the limit.
Why: a client (or a test) that matches AWS's refusal text for this member never matches, and any client that logs or surfaces the refusal sees a request value echoed back where AWS deliberately does not echo it — a behavioral difference for callers that treat a domain name as sensitive-ish input and for anyone diffing refusal text against the service.
Fix: the shared constraint-violation message builder used by the `es` request validation layer — specifically its decision to render "Value '<v>' at" for every member. The value-rendered form is correct for some members (see cause 2) and wrong for others, so the choice must follow the service's per-member form rather than being unconditional.
Traces: es-associate-package-domain-name-length-bounds#task#5.

Cause 2 of 5 — AuthorizeVpcEndpointAccess's account-pattern refusal strips the pattern's anchors (fixture `es-authorize-vpc-endpoint-access-account-digits-grammar`, step `task#1`).
AWS: Smithy: AuthorizeVpcEndpointAccess POST /2015-01-01/es/domain/{DomainName}/authorizeVpcEndpointAccess; Account is @required, target AWSAccount with @pattern ^[0-9]+$. The recording's refusal message reproduces that pattern VERBATIM, anchors included: "1 validation error detected: Value '<account>' at 'account' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]+$". Fixed text: the sentence and the trailing pattern literal; variable parts: the rejected value (here AWS does echo it) and the member path.
Emulator: 400 with the same sentence but the pattern literal rewritten to '[0-9]+' — the leading ^ and trailing $ are dropped: "... Member must satisfy regular expression pattern: [0-9]+".
Why: the message tells a client which grammar its input must satisfy; an unanchored '[0-9]+' is a strictly weaker statement (it matches '000000000000x', the very value being rejected), so the refusal reason contradicts the refusal. A client that reads the pattern out of the message to pre-validate subsequent requests derives the wrong rule and keeps sending values the service will reject.
Fix: the same constraint-violation message builder — it must emit the member's pattern as the service states it instead of normalising/stripping the anchors. Note the stripping is unconditional, which is why it is accidentally right where the service's own text is unanchored (cause 4) and wrong here.
Traces: es-authorize-vpc-endpoint-access-account-digits-grammar#task#1.

Cause 3 of 5 — DescribePackages' filter-value refusal reports the wrong member path and only part of the member's constraint bundle, with a wrongly rewritten pattern (fixture `es-describe-packages-filter-value-underscore-off-pattern`, step `task#5`).
AWS: Smithy: DescribePackages POST /2015-01-01/packages/describe; Filters: DescribePackagesFilterList of DescribePackagesFilter{Name, Value: DescribePackagesFilterValues @length min 1, member DescribePackagesFilterValue @pattern ^[0-9a-zA-Z\*\.\\/\?-]*$}. The recording reports the violation at the LIST member path 'filters.1.member.value' with the offending list rendered in brackets, and reports the whole constraint bundle the service applies to that member, aggregated in one 'Member must satisfy constraint: [...]' clause: "1 validation error detected: Value '[<value>]' at 'filters.1.member.value' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 28, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ^[0-9a-zA-Z\*\.\\/\?-]+$, Member must not be null]". Fixed text: the sentence, the bracketed constraint list and its four clauses; variable parts: the bracketed value list and the member path.
Emulator: 400 with a differently built message: it descends into the list element — path 'filters.1.member.value.1.member' instead of 'filters.1.member.value' — renders the bare element value rather than the bracketed list, reports ONLY the pattern clause instead of the four-clause bundle, and renders that pattern as '[0-9a-zA-Z\*\.\\/\?-]*' (anchors stripped per cause 2, quantifier '*' rather than the service's '+').
Why: the member path is the part of the message a client uses to point the user at the offending field; an extra '.1.member' level names a path that does not exist in the request document AWS acknowledges, so field-level error mapping in a client SDK/console binds the diagnostic to nothing. Reporting one clause instead of the bundle also hides that the value must additionally be 3..28 characters and non-null, so a client that fixes only the character set still gets refused.
Fix: the constraint-violation message builder's handling of list members — report the violation at the list member's own path with the bracketed value list, and emit the member's full constraint bundle in the service's aggregated form, with the service's pattern text.
Traces: es-describe-packages-filter-value-underscore-off-pattern#task#5.

Cause 4 of 5 — DescribeElasticsearchDomains' domainNames refusal injects the rejected list, which AWS omits (fixture `es-describe-domains-name-member-length-bounds`, step `task#4`).
AWS: Smithy: DescribeElasticsearchDomains POST /2015-01-01/es/domain-info; DomainNames is @required, target DomainNameList whose member is DomainName @length 3..28 @pattern ^[a-z][a-z0-9\-]+$. The recording's refusal is "1 validation error detected: Value at 'domainNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 28, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-z][a-z0-9\-]+]" — the aggregated bundle (as in cause 3) at the list path, with NO rendering of the rejected value, and with the pattern as the service words it here (unanchored).
Emulator: 400 with the same bundle and the same path, but with the rejected list spliced in: "Value '[sim2real-probe-es-496b27b8e8c]' at 'domainNames' ...". The bracketed list is a value from the request; the rest of the sentence is the fixed text.
Why: same as cause 1 — refusal text does not match the service's, and a request value is echoed where AWS omits it. Taken with cause 3 (where AWS DOES render the bracketed list at a list path) it shows the choice is per-member service behavior, not a global rule the emulator can apply uniformly in either direction.
Fix: the constraint-violation message builder, per-member value rendering (the same code path as cause 1).
Traces: es-describe-domains-name-member-length-bounds#task#4.

Cause 5 of 5 — CreateOutboundCrossClusterSearchConnection emits two diagnostics in the wrong order (fixture `es-outbound-connection-destination-domain-name-length-bounds`, step `task#1`).
AWS: Smithy: CreateOutboundCrossClusterSearchConnection POST /2015-01-01/es/ccs/outboundConnection; input members declared SourceDomainInfo, DestinationDomainInfo (DomainInformation.DomainName @length 3..28), ConnectionAlias (@length 0..20). When two members violate their constraints the recording emits "2 validation errors detected: " followed by the per-member clauses joined with '; ', with 'connectionAlias' BEFORE 'destinationDomainInfo.domainName'. Fixed text: the "<n> validation errors detected: " prefix and each clause's wording; variable parts: the count, the member paths, the rejected values and the limits. Hypothesis: the service orders the clauses lexicographically by member path ('connectionAlias' < 'destinationDomainInfo.domainName'), which is also what the recording shows; it is NOT the model's member declaration order.
Emulator: 400 with both clauses present and individually correct, but ordered 'destinationDomainInfo.domainName' first and 'connectionAlias' second — i.e. in input-member declaration/traversal order.
Why: the message is a single string and clients compare or display it whole; a differently ordered multi-error message never matches the service's, and a client that reports only the first diagnostic to its user blames a different field than AWS does.
Fix: the constraint-violation message builder's aggregation step — order the collected diagnostics as the service does (by member path) before joining them, instead of emitting them in traversal order.
Traces: es-outbound-connection-destination-domain-name-length-bounds#task#1.

Related but NOT covering (named for the fixer, not duplicates): the open `es` issue `20261227T111946Z-es-package-catalog-diverges-describepackages-serves-a-truncated.md` covers the package-catalog content/history clusters only; the replay marks every cluster above owned_by [] and stub_path "", so none of them is covered by it.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false, /__admin/health answered 200). All five clusters report stub_path "" and owned_by [] — neither blocked by an unimplemented operation nor owned by an open issue.

Cause 1 — divergence_key `service=es|AssociatePackage|status=400->400|keys=$.message`, verdict mismatch, expected_status 400, actual_status 400, fixture_id es-associate-package-domain-name-length-bounds, step_key task#5, affected_count 1. detail:
  $.message: value_mismatch (expected "1 validation error detected: Value at 'domainName' failed to satisfy constraint: Member must have length less than or equal to 28", got "1 validation error detected: Value 'sim2real-es-dom-cc369ad25bcax' at 'domainName' failed to satisfy constraint: Member must have length less than or equal to 28")

Cause 2 — divergence_key `service=es|AuthorizeVpcEndpointAccess|status=400->400|keys=$.message`, expected_status 400, actual_status 400, fixture_id es-authorize-vpc-endpoint-access-account-digits-grammar, step_key task#1, affected_count 1. detail:
  $.message: value_mismatch (expected "1 validation error detected: Value '000000000000x' at 'account' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[0-9]+$", got "... Member must satisfy regular expression pattern: [0-9]+")
  Model: AWSAccount @pattern ^[0-9]+$ — the expected text is the model's pattern verbatim; the emulator's is the same pattern with ^ and $ removed.

Cause 3 — divergence_key `service=es|DescribePackages|status=400->400|keys=$.message`, expected_status 400, actual_status 400, fixture_id es-describe-packages-filter-value-underscore-off-pattern, step_key task#5, affected_count 1. detail:
  $.message: value_mismatch (expected "1 validation error detected: Value '[sim2real-dpv-d2ceb467_x]' at 'filters.1.member.value' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 28, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: ^[0-9a-zA-Z\*\.\\/\?-]+$, Member must not be null]", got "1 validation error detected: Value 'sim2real-dpv-d2ceb467_x' at 'filters.1.member.value.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [0-9a-zA-Z\*\.\\/\?-]*")
  Model: DescribePackagesFilterValues @length min 1, member DescribePackagesFilterValue @pattern ^[0-9a-zA-Z\*\.\\/\?-]*$.

Cause 4 — divergence_key `service=es|DescribeElasticsearchDomains|status=400->400|keys=$.message`, expected_status 400, actual_status 400, fixture_id es-describe-domains-name-member-length-bounds, step_key task#4, affected_count 1. detail:
  $.message: value_mismatch (expected "1 validation error detected: Value at 'domainNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 28, Member must have length greater than or equal to 3, Member must satisfy regular expression pattern: [a-z][a-z0-9\-]+]", got the same sentence with "Value '[sim2real-probe-es-496b27b8e8c]' at 'domainNames'")

Cause 5 — divergence_key `service=es|CreateOutboundCrossClusterSearchConnection|status=400->400|keys=$.message`, expected_status 400, actual_status 400, fixture_id es-outbound-connection-destination-domain-name-length-bounds, step_key task#1, affected_count 2 (affected: #task#1, #task#4). detail:
  $.message: value_mismatch (expected "2 validation errors detected: Value 'sim2real-alias-21char' at 'connectionAlias' failed to satisfy constraint: Member must have length less than or equal to 20; Value 'zq' at 'destinationDomainInfo.domainName' failed to satisfy constraint: Member must have length greater than or equal to 3", got the same two clauses in the opposite order)

Model consulted: services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json — AssociatePackage, AuthorizeVpcEndpointAccess, DescribeElasticsearchDomains, DescribePackages, CreateOutboundCrossClusterSearchConnection, and shapes AWSAccount, DomainNameList, DescribePackagesFilterValues, ConnectionAlias.

Note on values: the concrete domain names, account string, filter value and alias above are the recorded corpus' inputs, quoted only to show which part of each message is fixed text and which is taken from the request. The requirement is the message FORM (value rendered or omitted per member, the service's pattern text, the list member path, the aggregated constraint bundle, and the clause order) — not these literal strings.

## Steps to Reproduce
1. git clone the project repo and boot the emulator built from that checkout.
2. Replay the wire corpus `simparity-wire-aws-v1`.
3. Cause 1: fixture `es-associate-package-domain-name-length-bounds`, step `task#5` — POST /2015-01-01/packages/associate/{PackageID}/{DomainName} with a 29-character domain name; the 400 body's message echoes the domain name where the recording's does not.
4. Cause 2: fixture `es-authorize-vpc-endpoint-access-account-digits-grammar`, step `task#1` — POST /2015-01-01/es/domain/{DomainName}/authorizeVpcEndpointAccess with Account='000000000000x'; the 400 message quotes the pattern as '[0-9]+' instead of '^[0-9]+$'.
5. Cause 3: fixture `es-describe-packages-filter-value-underscore-off-pattern`, step `task#5` — POST /2015-01-01/packages/describe with a filter value containing '_'; the 400 message uses path 'filters.1.member.value.1.member', the bare value and only the pattern clause.
6. Cause 4: fixture `es-describe-domains-name-member-length-bounds`, step `task#4` — POST /2015-01-01/es/domain-info with an over-long member of DomainNames; the 400 message echoes '[<name>]' where the recording omits the value.
7. Cause 5: fixture `es-outbound-connection-destination-domain-name-length-bounds`, step `task#1` (and `task#4`) — POST /2015-01-01/es/ccs/outboundConnection with a 21-character ConnectionAlias and a 2-character destination domain name; the two diagnostics come back in the opposite order to the recording.
8. All five re-replay green only when the `es` constraint-violation message builder reproduces the service's message form for each member instead of re-deriving it from the model.
