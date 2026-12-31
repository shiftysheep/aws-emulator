Issue-Source: trace-sweep-divergence
Issue-Trace: access-log-subscription-s3-destination-lifecycle
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: access-log-subscription-s3-destination-lifecycle vpc-lattice-access-log-subscription-client-token-pattern vpc-lattice-access-log-subscription-tag-count-bound vpc-lattice-rule-priority-range-bounds vpc-lattice-target-group-health-check-path-length-bounds vpclattice-target-group-ip-address-type-enum
Issue-Shape-Id: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->2xx|$.message
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->2xx|$.resourceType
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->2xx|status
Issue-Key: vpc-lattice|GetAccessLogSubscription|2xx->2xx|$.serviceNetworkLogType
Issue-Key: vpc-lattice|ListAccessLogSubscriptions|2xx->2xx|$.items[*]
Issue-Key: vpc-lattice|ListAccessLogSubscriptions|2xx->2xx|$.items[*].serviceNetworkLogType
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.resourceId
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|$.resourceType
Issue-Key: vpc-lattice|CreateAccessLogSubscription|4xx->4xx|status
Issue-Key: vpc-lattice|CreateRule|4xx->4xx|$.message
Issue-Key: vpc-lattice|CreateRule|4xx->4xx|$.resourceId
Issue-Key: vpc-lattice|CreateRule|4xx->4xx|$.resourceType
Issue-Key: vpc-lattice|GetTargetGroup|2xx->2xx|$.config.dynamicSni
Issue-Key: vpc-lattice|GetTargetGroup|2xx->2xx|$.config.healthCheck
Issue-Key: vpc-lattice|GetTargetGroup|2xx->2xx|$.config.ipAddressType
Issue-Key: vpc-lattice|CreateTargetGroup|2xx->2xx|$.config.dynamicSni
Issue-Key: vpc-lattice|CreateTargetGroup|2xx->2xx|$.config.healthCheck
Issue-Related: 20261229T183501Z-vpc-lattice-validationexception-bodies-omit-fieldlist-and-reason.md
Issue-Finder-Service: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Trace-Services: com.amazonaws.vpclattice#MercuryControlPlane
Issue-Commit: fd375a270861ac105777fef533f8a553a2122792

# vpc-lattice access-log-subscription and target-group responses drop modeled fields and skip conflict, tag and existence checks

> _Note: this issue was identified against the code base at commit `fd375a270861ac105777fef533f8a553a2122792`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessLogSubscription

## Description
Six distinct net-new root causes in the vpc-lattice access-log-subscription and target-group handlers. All six are in vpc-lattice and each must be closed before submitting.

Cause 1 of 6: GetAccessLogSubscription and ListAccessLogSubscriptions never return `serviceNetworkLogType`.
AWS: Smithy: GetAccessLogSubscriptionResponse and AccessLogSubscriptionSummary both declare `serviceNetworkLogType` -> ServiceNetworkLogType, and CreateAccessLogSubscriptionRequest accepts it. For a subscription on a service network AWS reports the log type it was created with (the recorded reads return 'SERVICE'), on the create response, on the single-resource read and on every list item.
Emulator: the create succeeds, but GetAccessLogSubscription returns a body with `serviceNetworkLogType` absent, and ListAccessLogSubscriptions items likewise omit it.
Why: a client that reads back a subscription to learn which log type it is delivering (or that round-trips a read into an update) sees the field as unset and cannot distinguish log types; the stored value supplied at create time is silently dropped.
Fix: the access-log-subscription state must persist serviceNetworkLogType, and the GetAccessLogSubscription / ListAccessLogSubscriptions serializers must emit it.
Traces: access-log-subscription-s3-destination-lifecycle#task#5, access-log-subscription-s3-destination-lifecycle#task#8.

Cause 2 of 6: CreateAccessLogSubscription accepts a duplicate subscription instead of refusing it with ConflictException, and the duplicate then pollutes the list and survives the original's deletion.
AWS: Smithy: CreateAccessLogSubscription declares ConflictException (httpError 409) whose members `message`, `resourceId` and `resourceType` are all required; the operation's success code is 201. A second subscription for the same resourceId with a destination of the same type is refused with 409 ConflictException, x-amzn-errortype ConflictException, resourceType 'ACCESS_LOG_SUBSCRIPTION' and the message "An AccessLogSubscription with the same resourceId and destination type already exists." — that message is entirely fixed text, carrying no request values; `resourceId` is the identifier from the request/state. Because the duplicate is refused, ListAccessLogSubscriptions for that resource keeps exactly one item, and after the single subscription is deleted the list is empty.
Emulator: the second CreateAccessLogSubscription for the same resourceId and a second S3 destination returns 201 with a brand-new als- id; ListAccessLogSubscriptions then returns two items instead of one, and after the first subscription is deleted the list still returns the stray duplicate instead of being empty.
Why: a client that uses the 409 as its "already subscribed, nothing to do" signal never gets it and silently creates a second delivery pipeline; teardown that deletes the one subscription it knows about leaves an orphan behind, so log delivery continues after the caller believes it was switched off.
Fix: the CreateAccessLogSubscription handler's conflict check / subscription state — reject when state already holds a non-deleted subscription for that resourceId with a destination of the same type, returning ConflictException with resourceType 'ACCESS_LOG_SUBSCRIPTION'.
Traces: access-log-subscription-s3-destination-lifecycle#task#6, #task#8, #task#11.

Cause 3 of 6: CreateAccessLogSubscription validates the destination before the target resource, so a missing service network is reported as a missing destination.
AWS: Smithy: CreateAccessLogSubscription takes required `resourceIdentifier` and `destinationArn` and declares ResourceNotFoundException (httpError 404) with required `message`, `resourceId` and `resourceType`. When `resourceIdentifier` names a service network that does not exist, AWS answers 404 with resourceType 'SERVICE_NETWORK', resourceId set to the service-network id from the request, and the message "ServiceNetwork <serviceNetworkId> cannot be found." — the fixed text is "ServiceNetwork " … " cannot be found." and the only variable part is the id taken from the request. The existence of the target resource is checked before the destination.
Emulator: answers 404 but about the destination — resourceType 'ACCESS_LOG_SUBSCRIPTION', resourceId set to the destination ARN, message "AccessLogSubscription destination <destinationArn> cannot be found." — so the caller is told the log destination is missing when in fact the service network is.
Why: a client branching on resourceType/resourceId to decide what to create next is pointed at the wrong resource entirely: it will try to provision a log destination that already exists instead of the service network that does not.
Fix: the CreateAccessLogSubscription handler's validation order — resolve and existence-check `resourceIdentifier` first and raise ResourceNotFoundException for the named resource type before touching the destination.
Traces: vpc-lattice-access-log-subscription-client-token-pattern#task#3 (and #task#4, vpc-lattice-access-log-subscription-tag-count-bound#task#3).

Cause 4 of 6: the 50-user-tag resultant limit is not enforced on CreateAccessLogSubscription.
AWS: in addition to the TagMap @length max 200 on the request member, AWS enforces the per-resource user-tag quota and refuses with HTTP 400 and the message "The resultant tag set must not have more than 50 user tags." — that message is entirely fixed text, with no request values in it.
Emulator: performs no such check; the request instead falls through to the destination existence check and returns 404 ResourceNotFoundException "AccessLogSubscription destination <destinationArn> cannot be found." (x-amzn-errortype ResourceNotFoundException) where AWS returns 400.
Why: a client that stays under the tag quota by catching this 400 and trimming tags instead sees a 404 about a destination, mis-classifies the failure as a missing resource and retries forever; over-tagged resources are accepted where AWS rejects them.
Fix: the tag-validation stage of the CreateAccessLogSubscription handler (and the shared tag-application path) must enforce the 50-user-tag resultant limit and return the 400 with that message, ahead of destination resolution.
Traces: vpc-lattice-access-log-subscription-tag-count-bound#task#2.

Cause 5 of 6: CreateRule reports the service as missing when it is the listener that cannot be found.
AWS: Smithy: CreateRule takes required httpLabel members `serviceIdentifier` and `listenerIdentifier` and declares ResourceNotFoundException (httpError 404) with required `message`, `resourceId`, `resourceType`. When the service exists but the listener does not, AWS answers 404 with resourceType 'LISTENER', resourceId set to the listener id from the request path, and the message "Listener <listenerId> cannot be found." — fixed text "Listener " … " cannot be found.", variable part the listener id from the request.
Emulator: answers 404 naming the service instead — resourceType 'SERVICE', resourceId the svc- id, message "Service <serviceId> cannot be found." — even though that service is the one the caller just created.
Why: a client that reads resourceType/resourceId to recreate the missing parent recreates the wrong one, and the error contradicts the caller's own state (the service exists).
Fix: the CreateRule handler's path-resolution — once the service resolves, a failure to resolve the listener must raise ResourceNotFoundException for the LISTENER, not re-report the service.
Traces: vpc-lattice-rule-priority-range-bounds#task#3 (and #task#4).

Cause 6 of 6: target-group responses omit the server-applied config defaults (`healthCheck`, `ipAddressType`, `dynamicSni`).
AWS: Smithy: TargetGroupConfig declares `healthCheck` -> HealthCheckConfig and `ipAddressType` -> IpAddressType, documented "The default is IPV4" for IP-type target groups; HealthCheckConfig's members are documented with service-applied defaults (enabled, protocol HTTP, protocolVersion HTTP1, path "/", healthCheckIntervalSeconds 30, healthCheckTimeoutSeconds 5, healthyThresholdCount 5, unhealthyThresholdCount 2, matcher httpCode "200"). When a target group is created without an explicit health check, AWS materializes that default block and returns it on CreateTargetGroup, GetTargetGroup and UpdateTargetGroup, together with ipAddressType and `dynamicSni` (recorded behavior only — `dynamicSni` is not in this checkout's model, and the recordings show it returned as false).
Emulator: returns the target group with `config.healthCheck` absent, `config.ipAddressType` absent and `config.dynamicSni` absent — on the 201 create response and on subsequent reads alike — so the defaults AWS applies are never materialized.
Why: a client that reads a target group to learn its effective health-check settings (to display them, or to read-modify-write them through UpdateTargetGroup, whose `healthCheck` member is required) finds nothing to carry forward and must invent values; anything branching on ipAddressType sees it as unset.
Fix: the target-group state/create handler must populate the default HealthCheckConfig and ipAddressType at creation, and the CreateTargetGroup / GetTargetGroup / UpdateTargetGroup serializers must emit config.healthCheck, config.ipAddressType and config.dynamicSni.
Traces: vpclattice-target-group-ip-address-type-enum#task#4, #task#5, vpc-lattice-target-group-health-check-path-length-bounds#task#5 (and #task#8).

No open issue covers these. The open "vpc-lattice: four control-plane fidelity defects …" issue (20261229T163826Z-vpc-lattice-four-control-plane-fidelity-defects-vpc.md) is behavioral and concerns VPC-association uniqueness, DeleteServiceNetwork/GetResourcePolicy message wording and the S3 delivery.logs.amazonaws.com bucket grant; it does not cover duplicate-subscription conflicts, validation ordering, the tag quota, serviceNetworkLogType or target-group config defaults.

## Evidence
Cause 1 — access-log-subscription-s3-destination-lifecycle#task#5 (GetAccessLogSubscription), expected 200 / got 200:
  $.serviceNetworkLogType: missing — expected 'SERVICE', got None
  #task#8 (ListAccessLogSubscriptions): $.items[0].serviceNetworkLogType missing — expected 'SERVICE', got None

Cause 2 — access-log-subscription-s3-destination-lifecycle#task#6 (CreateAccessLogSubscription):
  status: expected 409, got 201
  $.message: missing — expected 'An AccessLogSubscription with the same resourceId and destination type already exists.', got None
  $.resourceType: missing — expected 'ACCESS_LOG_SUBSCRIPTION', got None
  $headers.x-amzn-errortype: missing — expected a shaped ConflictException errortype, got None
  #task#8 (ListAccessLogSubscriptions): $.items[1] extra — expected None, got the duplicate subscription (als-…, destinationArn arn:aws:s3:::…-als-b-…)
  #task#11 (ListAccessLogSubscriptions, after deleting the original): $.items[0] extra — expected None (empty list), got the same stray duplicate

Cause 3 — vpc-lattice-access-log-subscription-client-token-pattern#task#3 (CreateAccessLogSubscription), expected 404 / got 404:
  $.message: expected 'ServiceNetwork sn-<id> cannot be found.', got 'AccessLogSubscription destination arn:aws:logs:<region>:<account>:log-group:<name> cannot be found.'
  $.resourceId: expected the sn-<id>, got the destination log-group ARN
  $.resourceType: expected 'SERVICE_NETWORK', got 'ACCESS_LOG_SUBSCRIPTION'

Cause 4 — vpc-lattice-access-log-subscription-tag-count-bound#task#2 (CreateAccessLogSubscription):
  status: expected 400, got 404
  $.message: expected 'The resultant tag set must not have more than 50 user tags.', got 'AccessLogSubscription destination arn:aws:logs:<region>:<account>:log-group:<name> cannot be found.'
  $headers.x-amzn-errortype: got 'ResourceNotFoundException' where a 400 validation errortype was expected

Cause 5 — vpc-lattice-rule-priority-range-bounds#task#3 (CreateRule), expected 404 / got 404:
  $.message: expected 'Listener listener-<id> cannot be found.', got 'Service svc-<id> cannot be found.'
  $.resourceId: expected the listener-<id>, got the svc-<id>
  $.resourceType: expected 'LISTENER', got 'SERVICE'

Cause 6 — vpclattice-target-group-ip-address-type-enum#task#4 (CreateTargetGroup, 201) and #task#5 (GetTargetGroup, 200), plus vpc-lattice-target-group-health-check-path-length-bounds#task#5 (GetTargetGroup, 200):
  $.config.healthCheck: missing — expected {'enabled': True, 'healthCheckIntervalSeconds': 30, 'healthCheckTimeoutSeconds': 5, 'healthyThresholdCount': 5, 'matcher': {'httpCode': '200'}, 'path': '/', 'protocol': 'HTTP', 'protocolVersion': 'HTTP1', 'unhealthyThresholdCount': 2}, got None
  $.config.dynamicSni: missing — expected False, got None
  $.config.ipAddressType: missing — expected 'IPV4', got None

## Steps to Reproduce
Cause 1: CreateServiceNetwork; CreateAccessLogSubscription(resourceIdentifier=<sn-id>, destinationArn=<s3 bucket arn>, serviceNetworkLogType='SERVICE'); then GET /accesslogsubscriptions/{als-id} and GET /accesslogsubscriptions?resourceIdentifier=<sn-id> — look for serviceNetworkLogType in the single read and in each list item.

Cause 2: with that subscription in place, call CreateAccessLogSubscription again for the same resourceIdentifier with a second S3 bucket destination — expect 409 ConflictException with resourceType 'ACCESS_LOG_SUBSCRIPTION' and the message 'An AccessLogSubscription with the same resourceId and destination type already exists.', observe 201 and a new als- id. Then ListAccessLogSubscriptions (two items instead of one), DeleteAccessLogSubscription on the first, and ListAccessLogSubscriptions again (should be empty, still returns the duplicate).

Cause 3: CreateAccessLogSubscription(resourceIdentifier=<a service-network id that was never created>, destinationArn=<an existing CloudWatch log-group arn>) — expect 404 resourceType 'SERVICE_NETWORK' naming that sn- id, observe 404 resourceType 'ACCESS_LOG_SUBSCRIPTION' naming the destination.

Cause 4: CreateServiceNetwork; CreateAccessLogSubscription for it with 51+ user tags — expect 400 'The resultant tag set must not have more than 50 user tags.', observe a 404 about the destination.

Cause 5: CreateService; without creating a listener, POST /services/{svc-id}/listeners/listener-<nonexistent>/rules (CreateRule) — expect 404 resourceType 'LISTENER' with 'Listener listener-<id> cannot be found.', observe 404 resourceType 'SERVICE'.

Cause 6: POST /targetgroups (CreateTargetGroup) of type IP with a config that omits healthCheck, then GET /targetgroups/{tg-id} — inspect config.healthCheck, config.ipAddressType and config.dynamicSni on both responses.
