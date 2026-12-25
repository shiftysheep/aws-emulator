Issue-Source: trace-sweep-divergence
Issue-Trace: group-attribute-and-configuration-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: group-attribute-and-configuration-refusals resource-groups-create-group-owner-length-bound resource-groups-delete-group-identifier-length-bound
Issue-Shape-Id: com.amazonaws.resourcegroups#Ardi
Issue-Key: resource-groups|CreateGroup|4xx->2xx|$.Message
Issue-Key: resource-groups|CreateGroup|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|CreateGroup|4xx->2xx|status
Issue-Key: resource-groups|UpdateGroup|4xx->2xx|$.Message
Issue-Key: resource-groups|UpdateGroup|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|UpdateGroup|4xx->2xx|status
Issue-Key: resource-groups|ListGroups|4xx->2xx|$.Message
Issue-Key: resource-groups|ListGroups|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|ListGroups|4xx->2xx|status
Issue-Key: resource-groups|PutGroupConfiguration|4xx->2xx|$.Message
Issue-Key: resource-groups|PutGroupConfiguration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|PutGroupConfiguration|4xx->2xx|status
Issue-Key: resource-groups|CreateGroup|2xx->4xx|$.Group
Issue-Key: resource-groups|CreateGroup|2xx->4xx|$.ResourceQuery
Issue-Key: resource-groups|CreateGroup|2xx->4xx|status
Issue-Key: resource-groups|DeleteGroup|4xx->4xx|$.Message
Issue-Key: resource-groups|DeleteGroup|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: resource-groups|DeleteGroup|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.resourcegroups#Ardi
Issue-Trace-Services: com.amazonaws.resourcegroups#Ardi
Issue-Commit: 3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d

# resource-groups accepts requests AWS refuses: CreateGroup, UpdateGroup, PutGroupConfiguration and ListGroups skip input validation

> _Note: this issue was identified against the code base at commit `3b5ad3b2be0de82b82e8ff0def738be8d3dfb07d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGroup

## Description
Six net-new root causes in the resource-groups emulator, all of them the same shape of defect: a request AWS refuses at input-validation time is accepted and acted on (or, in cause 5, a request AWS accepts is refused, and in cause 6 the refusal is produced by a state lookup instead of by validation). All six must be closed before submitting. The open issue 20261216T213036Z-resource-groups-4-net-new-causes-a-deleted.md covers adjacent CreateGroup/Tag/Untag behavior from the BEHAVIORAL suite; it does not carry any of these wire fixtures' replay keys and does not cover these causes.

Cause 1 of 6 - CreateGroup with neither ResourceQuery nor Configuration is accepted and a group is created.
AWS: Smithy - CreateGroupInput requires only Name; ResourceQuery and Configuration are both optional in the model, but at runtime a group must be defined by one of them, and BadRequestException (httpError 400) is modeled on CreateGroup. A CreateGroup that carries neither is refused with HTTP 400, error type BadRequestException (x-amzn-errortype header) and Message "One or more parameters are missing: resourceQuery, configuration" - the fixed text is "One or more parameters are missing: " and the variable part is the comma-separated list of the input member names that were required and absent, written in the wire's lowerCamel form (resourceQuery, configuration). Nothing is created: a following GetGroup on the name answers NotFoundException.
Emulator: HTTP 200 with no Message and no x-amzn-errortype, and the group is created and then readable (which is what makes the GetGroup step of resource-groups-create-group-owner-length-bound answer 200 instead of 404; see the companion not-found issue).
Why: a client that relies on AWS rejecting an under-specified group instead gets a group with no membership definition at all, and every later call against that name behaves differently from AWS (it exists where AWS has nothing, and a subsequent create of the same name collides).
Fix: CreateGroup's input validation in the resource-groups handler - require ResourceQuery or Configuration before any state is written, and emit BadRequestException with AWS's missing-parameters message.
Traces: group-attribute-and-configuration-refusals#task#3 (and task#1 of resource-groups-create-group-owner-length-bound, the same cluster).

Cause 2 of 6 - UpdateGroup accepts application-group-only members on a group that cannot carry them.
AWS: Smithy - UpdateGroupInput declares Criticality (integer, range 1..10), Owner (@length 0..300) and DisplayName (@length 0..300) and models BadRequestException (httpError 400). These members apply to application groups only; sent against a group that is not an application group each one is refused with HTTP 400, BadRequestException and the Message "Unsupported parameter for this operation" - entirely fixed text, no variable parts - and the group is left unchanged.
Emulator: HTTP 200 with no error body for each of the three members; the update is applied.
Why: a caller gets a group carrying application-group attributes AWS would never have stored, so client code branches on application semantics that do not exist on that group type, and the AWS-side refusal path is never exercised.
Fix: UpdateGroup's input validation in the resource-groups handler - reject Criticality/Owner/DisplayName for non-application groups with BadRequestException "Unsupported parameter for this operation" before mutating state.
Traces: group-attribute-and-configuration-refusals#task#4 (cluster also covers task#5, task#6 - one per member).

Cause 3 of 6 - ListGroups accepts a criticality filter whose value is not a valid criticality.
AWS: Smithy - ListGroupsInput.Filters is a list of GroupFilter{Name: GroupFilterName enum (resource-type, configuration-type, owner, display-name, criticality), Values}; Criticality is an integer with range 1..10, and BadRequestException (httpError 400) is modeled. A filter Name=criticality whose Values entry is not a valid criticality is refused with HTTP 400, BadRequestException and Message "Criticality value is not valid: <value>" - fixed text "Criticality value is not valid: " plus the offending filter value taken verbatim from the request (the recorded case supplies a non-numeric value).
Emulator: HTTP 200 with a normal listing body, no Message and no x-amzn-errortype - the unparsable filter value is silently ignored.
Why: a client that mistypes or mis-serializes a criticality filter gets a result set that looks authoritative (and is simply unfiltered) rather than the validation error AWS returns, so bad filters go unnoticed and the returned group list is wrong.
Fix: ListGroups' filter validation in the resource-groups handler - validate each criticality filter value against the Criticality range and refuse with BadRequestException before executing the listing.
Traces: group-attribute-and-configuration-refusals#task#13 (cluster also covers task#14).

Cause 4 of 6 - PutGroupConfiguration accepts a request that omits a configuration the group requires.
AWS: Smithy - PutGroupConfigurationInput declares Group and Configuration (GroupConfigurationList, @length 0..2) and models BadRequestException (httpError 400); the http binding's success code is 202. When the request does not supply the configuration item type the group requires, AWS refuses with HTTP 400, BadRequestException and Message "One or more configuration are missing: <type>" - fixed text "One or more configuration are missing: " plus the required GroupConfigurationItem Type(s) (matching the model's ^AWS::[a-zA-Z0-9]+::[a-zA-Z0-9]+$ pattern; the recorded case names AWS::EC2::CapacityReservationPool), and the stored configuration is unchanged.
Emulator: HTTP 202 (the success code) with no Message and no x-amzn-errortype - the incomplete configuration is accepted.
Why: a client that depends on AWS rejecting an incomplete service configuration instead believes the configuration was accepted, and the group ends up in a configuration state AWS would not permit.
Fix: PutGroupConfiguration's input validation in the resource-groups handler - validate the supplied configuration item types against the ones the group requires and refuse with BadRequestException before accepting the update.
Traces: group-attribute-and-configuration-refusals#task#17.

Cause 5 of 6 - CreateGroup refuses an Owner that is inside the modeled length bound.
AWS: Smithy - CreateGroupInput.Owner has @length min 0 max 300, so a value of exactly the maximum length is valid. Such a CreateGroup succeeds with HTTP 200 and returns Group (GroupArn, Name and the owner identity fields) together with the request's ResourceQuery echoed back.
Emulator: HTTP 400 with no Group and no ResourceQuery in the body - a request at the inclusive upper bound is rejected.
Why: a client can never create a group whose owner identifier uses the full modeled length; a value AWS stores is reported as a validation failure, so the boundary of the documented constraint is unusable.
Fix: CreateGroup's input validation in the resource-groups handler - the owner length check must be inclusive of the modeled maximum (reject only above 300). Hypothesis: the emulator may instead be refusing because the group it wrongly created in cause 1 still occupies the name, in which case closing cause 1 is a prerequisite for this step to pass; verify the boundary check independently either way.
Traces: resource-groups-create-group-owner-length-bound#task#4.

Cause 6 of 6 - DeleteGroup does not enforce the group identifier's pattern, and answers from state instead.
AWS: Smithy - DeleteGroupInput.Group targets GroupStringV2 with @length 1..1600 and the pattern ([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}|arn:aws(-[a-z]+)*:resource-groups(-(test|beta|gamma))?:[a-z]{2,4}(-[a-z]+)+-\\d{1}:[0-9]{12}:group/([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26})); both BadRequestException (400) and NotFoundException (404) are modeled. An identifier that is within the length bound but violates the pattern fails input validation BEFORE any group lookup: HTTP 400 with Message "1 validation error detected: Value at 'group' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" - fixed text around the member name 'group' and the modeled pattern reproduced verbatim.
Emulator: HTTP 404 with x-amzn-errortype NotFoundException and Message "The specified group does not exist" - the pattern constraint is never evaluated, so a malformed identifier is treated as a lookup miss.
Why: a client cannot distinguish a malformed identifier from an absent group; retry/create-on-404 logic takes the wrong branch, and the modeled BadRequestException path for DeleteGroup is unreachable.
Fix: DeleteGroup's input validation in the resource-groups handler - evaluate the Group member's pattern (and length) and raise BadRequestException before resolving the group from state.
Traces: resource-groups-delete-group-identifier-length-bound#task#3.

## Evidence
Wire replay of trace set simparity-wire-aws-v1 against the emulator (score 79.2%, 22/106 steps mismatched). Each cause is one divergence cluster; expected values are the recorded AWS responses.

Cause 1 - group-attribute-and-configuration-refusals#task#3 (CreateGroup), cluster also covers resource-groups-create-group-owner-length-bound#task#1: status expected 400, got 200; $.Message expected 'One or more parameters are missing: resourceQuery, configuration', got none; $headers.x-amzn-errortype expected (shaped), got none.

Cause 2 - group-attribute-and-configuration-refusals#task#4 (UpdateGroup), cluster also covers task#5 and task#6: status expected 400, got 200; $.Message expected 'Unsupported parameter for this operation', got none; x-amzn-errortype missing.

Cause 3 - group-attribute-and-configuration-refusals#task#13 (ListGroups), cluster also covers task#14: status expected 400, got 200; $.Message expected 'Criticality value is not valid: eleven', got none; x-amzn-errortype missing.

Cause 4 - group-attribute-and-configuration-refusals#task#17 (PutGroupConfiguration): status expected 400, got 202; $.Message expected 'One or more configuration are missing: AWS::EC2::CapacityReservationPool', got none; x-amzn-errortype missing.

Cause 5 - resource-groups-create-group-owner-length-bound#task#4 (CreateGroup, Owner exactly 300 chars): status expected 200, got 400; $.Group expected {GroupArn, Name, OwnerId}, got none; $.ResourceQuery expected {Type: TAG_FILTERS_1_0, Query: ...}, got none.

Cause 6 - resource-groups-delete-group-identifier-length-bound#task#3 (DeleteGroup): status expected 400, got 404; $.Message expected "1 validation error detected: Value at 'group' failed to satisfy constraint: Member must satisfy regular expression pattern: ([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}|arn:aws(-[a-z]+)*:resource-groups(-(test|beta|gamma))?:[a-z]{2,4}(-[a-z]+)+-\\d{1}:[0-9]{12}:group/([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}))", got 'The specified group does not exist'; x-amzn-errortype got 'NotFoundException' where an error shape was expected.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Cause 1: POST /groups (CreateGroup) with only Name set - no ResourceQuery, no Configuration. Emulator answers 200 and creates the group; AWS answers 400 BadRequestException 'One or more parameters are missing: resourceQuery, configuration' and creates nothing. Replay group-attribute-and-configuration-refusals#task#3.
3. Cause 2: POST /update-group (UpdateGroup) against a non-application group with Criticality (then Owner, then DisplayName). Emulator answers 200; AWS answers 400 BadRequestException 'Unsupported parameter for this operation'. Replay group-attribute-and-configuration-refusals#task#4.
4. Cause 3: POST /groups-list (ListGroups) with Filters=[{Name:'criticality', Values:['eleven']}]. Emulator answers 200 with an unfiltered listing; AWS answers 400 BadRequestException 'Criticality value is not valid: eleven'. Replay group-attribute-and-configuration-refusals#task#13.
5. Cause 4: POST /put-group-configuration (PutGroupConfiguration) for a group requiring AWS::EC2::CapacityReservationPool without supplying that configuration item. Emulator answers 202; AWS answers 400 BadRequestException 'One or more configuration are missing: AWS::EC2::CapacityReservationPool'. Replay group-attribute-and-configuration-refusals#task#17.
6. Cause 5: POST /groups (CreateGroup) with a TAG_FILTERS_1_0 ResourceQuery and an Owner of exactly 300 characters. Emulator answers 400; AWS answers 200 with Group and the echoed ResourceQuery. Replay resource-groups-create-group-owner-length-bound#task#4.
7. Cause 6: POST /delete-group (DeleteGroup) with a Group identifier within 1600 characters that violates the GroupStringV2 pattern. Emulator answers 404 NotFoundException; AWS answers 400 with the single pattern validation error. Replay resource-groups-delete-group-identifier-length-bound#task#3.
