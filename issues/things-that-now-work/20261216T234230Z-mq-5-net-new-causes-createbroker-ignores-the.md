Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mq.create-broker-rabbitmq-m7g-8xlarge-storage-size-outside-range-rejected mq.deleted-configuration-tags-refused mq.describe-broker-engine-types-refuses-max-results-4-and-101-pages-at-5-and-100 mq.update-configuration-section-mode-outside-one-or-three-rejected mq.update-configuration-strips-disallowed-activemq-element-with-warning
Issue-Shape-Id: com.amazonaws.mq#mq
Issue-Key: mq.create-broker-rabbitmq-m7g-8xlarge-storage-size-outside-range-rejected|_refusal#8|AssertionError|raise AssertionError(f"CreateBroker accepted storageSize {request['StorageSize']} on {_INSTANCE}")
Issue-Key: mq.deleted-configuration-tags-refused|run#18|AssertionError|assert added == want, f"CreateTags on the deleted configuration answered {added[:2]!r}"
Issue-Key: mq.describe-broker-engine-types-refuses-max-results-4-and-101-pages-at-5-and-100|_refusal#2|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: mq|UpdateConfiguration|BadRequestException
Issue-Key: mq.update-configuration-strips-disallowed-activemq-element-with-warning|run#13|AssertionError|assert warnings == [{"ElementName": "managementContext", "Reason": "DISALLOWED_ELEMENT_REMOVED"}], (
Issue-Finder-Service: com.amazonaws.mq#mq
Issue-Trace-Services: com.amazonaws.mq#mq
Issue-Commit: 434091a74bc857bdc626e9dc020a3b9b34074749

# mq: 5 net-new causes — CreateBroker ignores the host instance type's storage-size range, tag mutations on a deleted configuration answer 404 NotFoundException, DescribeBrokerEngineTypes still serves maxResults below 5, UpdateConfiguration cannot parse RabbitMQ instance-specific sections and never sanitizes disallowed ActiveMQ elements

> _Note: this issue was identified against the code base at commit `434091a74bc857bdc626e9dc020a3b9b34074749`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBroker

## Description
FIVE net-new root causes in the mq service, all surfaced by the behavioral suite. Each must be fixed before closing. Model references are to services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json. Amazon MQ's BadRequestException is modelled with members message (jsonName "message") and errorAttribute (jsonName "errorAttribute") and the x-amzn-errortype header naming the shape, so status, code and message text are part of the contract, not cosmetic.

Cause 1 of 5: CreateBroker accepts a StorageSize outside the configurable storage range of the requested host instance type.
AWS: Smithy models CreateBroker as POST /v1/brokers with StorageSize (jsonName storageSize, __integer, no @range) and HostInstanceType (required, __string); error BadRequestException (400). Recorded behavior only for the range itself: Amazon MQ enforces a per-host-instance-type configurable storage window and refuses a value outside it with 400 BadRequestException whose message fixed text is "Instance type [" + <the requested hostInstanceType in the service's enum spelling: upper-cased with '.' replaced by '_'> + "] does not support a configurable storage size value of [" + <the requested storageSize> + "]. Valid values are between [" + <that instance type's minimum> + "] and [" + <that instance type's maximum> + "]". The replayed check exercises a RabbitMQ mq.m7g.8xlarge broker, whose window is 175..400 GiB, with 401 and 174; those numbers are the request's values and that instance type's window, not literals to hardcode for every type.
Emulator: CreateBroker returns 200 and creates the broker for storageSize 401 on mq.m7g.8xlarge (the check fails at the first probe, so the below-minimum probe 174 was never reached and is presumed to behave the same way).
Why: a client gets a broker AWS would never have created, and a test or console flow that expects the parameter error to point at storageSize sees success instead; capacity-planning code calibrated on the emulator issues sizes AWS refuses.
Fix: CreateBroker's input validation (the host-instance-type catalog it validates engine/host compatibility against), emitting BadRequestException with the message above and errorAttribute naming the storage-size parameter.
Traces: mq.create-broker-rabbitmq-m7g-8xlarge-storage-size-outside-range-rejected.

Cause 2 of 5: CreateTags/DeleteTags on the ARN of a DELETED configuration are refused with the wrong status and error class.
AWS: Smithy models CreateTags as POST /v1/tags/{ResourceArn} (204) and DeleteTags as DELETE /v1/tags/{ResourceArn} (204), each with errors BadRequestException (400) and NotFoundException (404). Recorded behavior: once the configuration is deleted, both tag mutations on its ARN are refused 400 BadRequestException with the message fixed text "The resource name (ARN) [" + <the ResourceArn from the request> + "] does not exist" — i.e. the tagging path classifies an unknown ARN as a bad request, not as a not-found resource, even though DescribeConfiguration on the same deleted id answers 404 NotFoundException with "Configuration ID [<id>] can't be found. Make sure it exists." (that 404 matched).
Emulator: answers 404 NotFoundException to CreateTags on the deleted configuration's ARN. Replay: expected (400, 'BadRequestException', ...), got (404, 'NotFoundException'). DeleteTags and the follow-on expectation that ListTags on the deleted ARN answers an empty tag map were not reached by the check and are part of the same handler.
Why: a client that branches on the error class — retry/ignore on NotFoundException, surface-to-user on BadRequestException — takes the wrong branch, and any code matching the ARN-naming message gets no message at all.
Fix: the tag-mutation handlers' resource lookup (CreateTags/DeleteTags), which must emit BadRequestException with the ARN-naming template rather than the resource's own not-found error.
Traces: mq.deleted-configuration-tags-refused.

Cause 3 of 5: DescribeBrokerEngineTypes still accepts maxResults below Amazon MQ's floor of 5.
AWS: Smithy models DescribeBrokerEngineTypes as GET /v1/broker-engine-types with MaxResults (httpQuery maxResults, @range 1..100) while the OUTPUT MaxResults targets __integerMin5Max100 (@range 5..100), i.e. the service's effective paging window is 5..100; error BadRequestException (400). Recorded behavior: maxResults 4 and 101 are both refused 400 BadRequestException with message fixed text "Max results value [" + <the rejected value from the request> + "] must be between [5] and [100]." (the bounds are service constants), while 5 and 100 are accepted and page consistently.
Emulator: GET /v1/broker-engine-types?engineType=ACTIVEMQ&maxResults=4 answers 200 with BrokerEngineTypes [{EngineType: ACTIVEMQ, EngineVersions: [...]}] and echoes MaxResults 4 — a value its own output shape forbids. The open issue 20261216T200353Z-mq-describebrokerenginetypes-does-not-enforce-amazon-mq-s.md carries this same fault from the WIRE corpus, but the behavioral replay reported this check as neither stub-blocked nor owned, so it is filed here and should be closed together with that one.
Why: a client probing the paging floor succeeds against the emulator and is refused by AWS; the echoed MaxResults=4 also violates the modelled output range, so a strict SDK can fail to deserialize the response.
Fix: DescribeBrokerEngineTypes' input validation, rejecting maxResults outside 5..100 before serving the catalog.
Traces: mq.describe-broker-engine-types-refuses-max-results-4-and-101-pages-at-5-and-100.

Cause 4 of 5: UpdateConfiguration cannot parse a RabbitMQ instance-specific configuration SECTION, so a valid document is refused as an "invalid token" and the mode-specific refusal is never produced.
AWS: Smithy models UpdateConfiguration as PUT /v1/configurations/{ConfigurationId} with required Data (base64 configuration document) and error BadRequestException (400). Amazon MQ documents instance-specific RabbitMQ sections (https://docs.aws.amazon.com/amazon-mq/latest/developer-guide/configure-resource-limits.html): a marker line of the form {{<hostInstanceType>.<mode>}} opens and closes a section, and only modes 1 and 3 exist. Recorded behavior: a RabbitMQ 4.x document whose body is "connection_max = 1000", a blank line, then a {{m7g.large.1}} ... {{m7g.large.1}} section is ACCEPTED and lands as the next revision; the same document with mode 2 is refused 400 BadRequestException with message fixed text "The specified configuration data could not be parsed for reason [invalid section [" + <the marker's contents, e.g. m7g.large.2> + "] at line " + <the 1-based line number of the marker> + "]. Check your syntax." and the refused update adds NO revision (LatestRevision and ListConfigurationRevisions stay at the last accepted one).
Emulator: refuses the VALID mode-1 document with 400 BadRequestException "The specified configuration data could not be parsed for reason [invalid token at line 3]. Check your syntax." — line 3 is the {{m7g.large.1}} marker, so the cuttlefish parser treats any section marker as an invalid token. Consequently the accepted case never produces revision 2 and the mode-specific "invalid section [...]" wording can never be emitted either.
Why: a client cannot store any RabbitMQ configuration that uses per-instance resource limits — a documented, supported feature — and a client that does send an unsupported mode gets a reason naming the wrong defect ("invalid token" instead of "invalid section [m7g.large.2]"), so it cannot tell a typo from an unsupported mode.
Fix: UpdateConfiguration's RabbitMQ (cuttlefish) document parser and its parse-error reason formatting — recognise {{<instanceType>.1}}/{{<instanceType>.3}} section markers, and refuse any other mode with the "invalid section [...] at line N" reason while leaving the revision chain untouched.
Traces: mq.update-configuration-section-mode-outside-one-or-three-rejected.

Cause 5 of 5: UpdateConfiguration does not sanitize ActiveMQ elements the service disallows and returns no SanitizationWarning.
AWS: Smithy models UpdateConfiguration's output member Warnings (jsonName warnings) as __listOfSanitizationWarning; SanitizationWarning has ElementName, AttributeName and a required Reason of enum SanitizationWarningReason (DISALLOWED_ELEMENT_REMOVED | DISALLOWED_ATTRIBUTE_REMOVED | INVALID_ATTRIBUTE_VALUE_REMOVED), and Amazon MQ documents the permitted-element list (https://docs.aws.amazon.com/amazon-mq/latest/developer-guide/permitted-elements.html). Recorded behavior: an ActiveMQ document containing a disallowed element (here <managementContext>) is accepted, the element is REMOVED from the stored revision, and the response carries exactly one warning {ElementName: <the removed element's local name>, Reason: "DISALLOWED_ELEMENT_REMOVED"}; a document of permitted elements only draws no warnings (that case passed).
Emulator: accepts the document and creates the revision but answers Warnings [] — no warning for the disallowed element. Replay: expected [{'ElementName': 'managementContext', 'Reason': 'DISALLOWED_ELEMENT_REMOVED'}], got []. The check stops there, so whether the element is actually stripped from the stored revision is unverified; both halves belong to the same sanitizer.
Why: a client is told its configuration was stored verbatim when AWS would have altered it, so it ships a broker configuration whose effective contents differ from what it submitted and has no warning to surface or log.
Fix: UpdateConfiguration's ActiveMQ document sanitizer and the Warnings serializer — strip elements outside the permitted set and report each removal as a SanitizationWarning.
Traces: mq.update-configuration-strips-disallowed-activemq-element-with-warning.

## Evidence
Behavioral suite: 31/45 passed (68.9%); service mq 28/34 (82%), 6 failed.

Cause 1 — [mismatch] mq.create-broker-rabbitmq-m7g-8xlarge-storage-size-outside-range-rejected:
  AssertionError: CreateBroker accepted storageSize 401 on mq.m7g.8xlarge
  Expected refusal: ('BadRequestException', 'Instance type [MQ.M7G.8XLARGE] does not support a configurable storage size value of [401]. Valid values are between [175] and [400]') — fixed text is everything outside the brackets; MQ.M7G.8XLARGE is the requested hostInstanceType in enum spelling, 401 the requested storageSize, 175/400 that type's window.

Cause 2 — [mismatch] mq.deleted-configuration-tags-refused:
  AssertionError: CreateTags on the deleted configuration answered (404, 'NotFoundException')
  Expected: (400, 'BadRequestException', 'The resource name (ARN) [<configuration ARN>] does not exist'). DescribeConfiguration on the deleted id did answer the expected 404 NotFoundException 'Configuration ID [<id>] can't be found. Make sure it exists.'

Cause 3 — [mismatch] mq.describe-broker-engine-types-refuses-max-results-4-and-101-pages-at-5-and-100:
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'BrokerEngineTypes': [{'EngineType': 'ACTIVEMQ', 'EngineVersions': [{'Name': '5.19'}, {'Name': '5.18'}]}], 'MaxResults': 4}
  Expected: ('BadRequestException', 'Max results value [4] must be between [5] and [100].') and the same template for 101.

Cause 4 — [error] mq.update-configuration-section-mode-outside-one-or-three-rejected:
  botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the UpdateConfiguration operation: The specified configuration data could not be parsed for reason [invalid token at line 3]. Check your syntax.
  Raised on the update that AWS ACCEPTS (document 'connection_max = 1000\n\n{{m7g.large.1}}\nconnection_max = 2000\n{{m7g.large.1}}\n', expected LatestRevision.Revision 2). The mode-2 document is the one AWS refuses, with 'The specified configuration data could not be parsed for reason [invalid section [m7g.large.2] at line 3]. Check your syntax.' and no new revision.

Cause 5 — [mismatch] mq.update-configuration-strips-disallowed-activemq-element-with-warning:
  AssertionError: warnings for a disallowed managementContext element were []
  Expected Warnings: [{'ElementName': 'managementContext', 'Reason': 'DISALLOWED_ELEMENT_REMOVED'}]; the permitted-only update correctly drew no warnings.

Smithy (services/service-com-amazonaws-mq-mq/smithy-model/com-amazonaws-mq-mq.json): CreateBroker POST /v1/brokers, StorageSize jsonName storageSize (__integer), errors BadRequestException(400)/ConflictException(409); CreateTags POST /v1/tags/{ResourceArn} (204) errors BadRequestException(400)/NotFoundException(404); DeleteTags DELETE /v1/tags/{ResourceArn} (204) same errors; DescribeBrokerEngineTypes GET /v1/broker-engine-types, input MaxResults @range 1..100, output MaxResults -> __integerMin5Max100 @range 5..100; UpdateConfiguration PUT /v1/configurations/{ConfigurationId}, output Warnings -> __listOfSanitizationWarning, SanitizationWarning{ElementName, AttributeName, Reason: SanitizationWarningReason(DISALLOWED_ELEMENT_REMOVED|DISALLOWED_ATTRIBUTE_REMOVED|INVALID_ATTRIBUTE_VALUE_REMOVED)}; BadRequestException{message, errorAttribute}.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from that checkout, and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1 — CreateBroker with EngineType RABBITMQ, HostInstanceType mq.m7g.8xlarge, DeploymentMode SINGLE_INSTANCE and StorageSize 401 (then 174). Expect 400 BadRequestException 'Instance type [MQ.M7G.8XLARGE] does not support a configurable storage size value of [401]. Valid values are between [175] and [400]'; the emulator returns 200 and creates the broker.
3. Cause 2 — CreateConfiguration(EngineType=ACTIVEMQ), DeleteConfiguration on its Id, then CreateTags(ResourceArn=<that configuration's ARN>, Tags={...}) and DeleteTags on the same ARN. Expect 400 BadRequestException 'The resource name (ARN) [<arn>] does not exist'; the emulator answers 404 NotFoundException. Then ListTags on the same ARN must answer an empty tag map.
4. Cause 3 — DescribeBrokerEngineTypes(EngineType='ACTIVEMQ', MaxResults=4) and MaxResults=101. Expect 400 BadRequestException 'Max results value [4] must be between [5] and [100].' / '[101] ...'; the emulator answers 200 with a listing and MaxResults 4. MaxResults 5 and 100 must keep working and page consistently.
5. Cause 4 — CreateConfiguration(EngineType=RABBITMQ, EngineVersion='4.2'), then UpdateConfiguration with Data = base64('connection_max = 1000\n\n{{m7g.large.1}}\nconnection_max = 2000\n{{m7g.large.1}}\n'). Expect 200 with LatestRevision.Revision 2; the emulator refuses it with BadRequestException '... [invalid token at line 3] ...'. Then the same document with mode 2 must be refused with '... [invalid section [m7g.large.2] at line 3] ...' and must leave ListConfigurationRevisions at [1, 2].
6. Cause 5 — CreateConfiguration(EngineType=ACTIVEMQ, EngineVersion='5.19'), UpdateConfiguration with a <broker> document of permitted elements only (expect no Warnings — this passes), then UpdateConfiguration with the same document plus a nested <managementContext> element. Expect revision 3 with Warnings [{ElementName: 'managementContext', Reason: 'DISALLOWED_ELEMENT_REMOVED'}] and the stored revision 3 free of managementContext but still carrying forcePersistencyModeBrokerPlugin; the emulator returns Warnings [].
7. Re-replay the five check ids in trace_ids after the fix.
