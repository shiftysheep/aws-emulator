Issue-Source: trace-sweep-divergence
Issue-Trace: s3files-create-access-point-posix-uid-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3files-create-access-point-posix-uid-range s3files-create-file-system-bucket-pattern s3files-create-mount-session-network-origin-values s3files-create-mount-target-ipv6-address-length s3files-create-mount-target-security-group-length-bounds s3files-list-access-points-max-results-bounds s3files-list-file-systems-max-results-range s3files-list-tags-resource-id-pattern s3files-untag-resource-tag-keys-count-bounds
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3files|CreateAccessPoint|4xx->4xx|$.errorCode
Issue-Key: s3files|CreateFileSystem|4xx->4xx|$.errorCode
Issue-Key: s3files|CreateFileSystem|4xx->4xx|$.message
Issue-Key: s3files|CreateMountSession|4xx->4xx|$.errorCode
Issue-Key: s3files|CreateMountSession|4xx->4xx|$.message
Issue-Key: s3files|CreateMountTarget|4xx->4xx|$.errorCode
Issue-Key: s3files|CreateMountTarget|4xx->4xx|$.message
Issue-Key: s3files|ListAccessPoints|4xx->4xx|$.errorCode
Issue-Key: s3files|ListFileSystems|4xx->4xx|$.errorCode
Issue-Key: s3files|ListTagsForResource|4xx->4xx|$.errorCode
Issue-Key: s3files|ListTagsForResource|4xx->4xx|$.message
Issue-Key: s3files|UntagResource|4xx->4xx|$.errorCode
Issue-Key: s3files|UntagResource|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.s3files#S3Files
Issue-Trace-Services: com.amazonaws.s3files#S3Files
Issue-Commit: 51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea

# s3files: validation errors omit required errorCode and misrender constraint messages

> _Note: this issue was identified against the code base at commit `51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccessPoint, CreateFileSystem, CreateMountSession, CreateMountTarget, ListAccessPoints, ListFileSystems, ListTagsForResource, UntagResource

## Description
FIVE distinct net-new root causes in the way the s3files emulator SHAPES and WORDS the ValidationException it returns for an input-constraint violation. They are bundled because they all live in the one shared constraint-validation/refusal-rendering path that every operation's input binding runs before its handler; each must be closed before submitting. Nine replay clusters across eight operations are grounded here (one cause can show up in several clusters, and several causes can show up in one cluster).

Scope note: the open issue 20261229T125150Z-s3files-3-net-new-causes-createaccesspoint-clienttoken-reuse.md describes the same value-rendering formatter defect for PutSynchronizationConfiguration.importDataRules (its Cause 3). It does NOT carry any of the wire replay keys below, so closing it does not close Cause 5 here; the two must be fixed together in the one formatter.

--- Cause 1 of 5: every framework-generated ValidationException omits the REQUIRED errorCode member, so the error body carries only `message` ---
AWS: Smithy (com.amazonaws.s3files#ValidationException): structure with members errorCode (target ErrorCode, @required, @length min 1, doc "The error code associated with the exception.") and message (String); errorKind client, httpError 400. ValidationException is a service-common error bound to CreateAccessPoint, CreateFileSystem, CreateMountSession, CreateMountTarget, ListAccessPoints, ListFileSystems, ListTagsForResource and UntagResource. Every recorded 400 refusal therefore carries a body with BOTH members: errorCode is the fixed string "ValidationException" and message is the constraint sentence. The value of errorCode is fixed text for this error class; nothing in it comes from the request.
Emulator: the status (400) and the message are produced, but `errorCode` is absent from the JSON body entirely — the replay reports `$.errorCode: missing (expected 'ValidationException', got None)` on EVERY constraint-violation cluster in this corpus: CreateAccessPoint posixUser uid range (task#1, task#4), CreateMountTarget ipv6Address length (task#1, task#4), ListAccessPoints maxResults bounds (task#1, task#2), ListFileSystems maxResults range (task#1, task#4), CreateFileSystem bucket pattern, CreateMountSession networkOrigin enum, CreateMountTarget securityGroups bounds, ListTagsForResource resourceId pattern and UntagResource tagKeys count. Errors the operation HANDLERS author do carry errorCode (e.g. the ResourceNotFoundException seen on create-access-point task#5 and the ValidationException seen on create-mount-session task#4 both report an errorCode value), so the omission is specific to the shared pre-handler constraint-validation path, not to the error serializer in general.
Why: errorCode is a @required member, so a generated AWS SDK deserializing this body sees a modeled-required field missing; every client that branches on errorCode (rather than on the HTTP status or the x-amzn-errortype header) reads null and cannot classify the refusal at all, and strict deserializers can fail outright on a valid service response.
Fix: the shared input-constraint validation layer that the generated service entry runs before each handler must populate ValidationException.errorCode with "ValidationException" when it builds the refusal; the s3files-side seam for rewording a pre-handler refusal is `override_refusal` in services/service-com-amazonaws-s3files-s3files/src/service.rs (documented at lines 26-28), which currently returns None and keeps the framework's body.
Traces: s3files-create-access-point-posix-uid-range#task#1 (representative), s3files-create-mount-target-ipv6-address-length#task#1, s3files-list-access-points-max-results-bounds#task#1, s3files-list-file-systems-max-results-range#task#1, and the message-level clusters listed under Causes 2-5.

--- Cause 2 of 5: a @pattern constraint is rendered into the message WITH its ^ and $ anchors, which AWS strips ---
AWS: Smithy: CreateFileSystemRequest.bucket targets BucketArn with @pattern ^(arn:aws[a-zA-Z0-9-]*:s3:::.+)$; ListTagsForResourceRequest.resourceId targets ResourceId with @pattern ^(arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}(/access-point/fsap-[0-9a-f]{17,40})?|fs(ap)?-[0-9a-f]{17,40})$; SecurityGroups.member has @pattern ^(sg-[0-9a-f]{8,40})$. In AWS's constraint-formatter template the trailing clause is fixed text "Member must satisfy regular expression pattern: " followed by the modeled pattern with the leading ^ and trailing $ REMOVED — e.g. "(arn:aws[a-zA-Z0-9-]*:s3:::.+)". The variable parts of the whole message are the rejected value, the member path and the pattern; the anchors are never part of what AWS prints.
Emulator: identical template but it echoes the raw modeled pattern including the anchors: "...failed to satisfy constraint: Member must satisfy regular expression pattern: ^(arn:aws[a-zA-Z0-9-]*:s3:::.+)$" (CreateFileSystem), "...: ^(arn:aws[-a-z]*:s3files:...|fs(ap)?-[0-9a-f]{17,40})$" (ListTagsForResource) and "...: ^(sg-[0-9a-f]{8,40})$" (CreateMountTarget securityGroups).
Why: the refusal text is part of the API surface; a client, test or fixture that compares the message, or that lifts the pattern out of it to show the user what shape the value must have, gets a string AWS never emits, and every pattern-constrained member of this service is affected.
Fix: the pattern clause of the shared constraint-message formatter in this service's validation layer must strip a leading ^ and trailing $ from the modeled pattern before interpolating it.
Traces: s3files-create-file-system-bucket-pattern#task#1, s3files-list-tags-resource-id-pattern#task#1, s3files-create-mount-target-security-group-length-bounds#task#3.

--- Cause 3 of 5: an enum violation names the allowed value set instead of AWS's fixed "Member must be a valid enum value" clause ---
AWS: Smithy: CreateMountSessionRequest.networkOrigin targets NetworkOrigin, an enum whose values are [AWS_NETWORK, EXTERNAL_NETWORK]; a violation is the service-common ValidationException (client, httpError 400). Recorded behavior: the message is the constraint template with the fixed clause "failed to satisfy constraint: Member must be a valid enum value" — "1 validation error detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: Member must be a valid enum value". The only variable parts are the rejected value and the member path; AWS does NOT enumerate the accepted values here.
Emulator: same status and template, but substitutes its own clause listing the set: "1 validation error detected: Value 'PRIVATE_NETWORK' at 'networkOrigin' failed to satisfy constraint: Member must satisfy enum value set: [AWS_NETWORK, EXTERNAL_NETWORK]".
Why: every enum-typed member of the service refuses with wording AWS never produces, so message-matching clients and fixtures miss it, and the emulator leaks the modeled value set into a message AWS keeps closed.
Fix: the enum branch of the shared constraint-message formatter in this service's validation layer must emit the fixed "Member must be a valid enum value" clause.
Traces: s3files-create-mount-session-network-origin-values#task#1 (cluster also covers task#2).

--- Cause 4 of 5: a list-MEMBER constraint violation is reported as several errors at an indexed member path instead of ONE error at the list path with a combined constraint list ---
AWS: Smithy: CreateMountTargetRequest.securityGroups targets SecurityGroups (list, @length max 100) whose member SecurityGroup carries @length min 11 max 43 and @pattern ^(sg-[0-9a-f]{8,40})$. Recorded behavior: an element that breaks several of those constraints yields ONE validation error, counted once ("1 validation error detected:"), whose value is the WHOLE list rendered element-wise and whose member path is the list member itself, with the broken constraints collapsed into one bracketed clause: fixed text "1 validation error detected: Value '" + <list rendered as [elem, elem, ...]> + "' at '" + <list member path> + "' failed to satisfy constraint: Member must satisfy constraint: [" + <the broken member constraints, comma-separated> + "]". The variable parts are the rendered list, the member path and the constraint clauses (each carrying its own modeled limit/pattern).
Emulator: it validates each element separately and reports one error per broken constraint at an indexed path — "2 validation errors detected: Value 'sg-0a1b2c3' at 'securityGroups.1.member' failed to satisfy constraint: Member must have length greater than or equal to 11; Value 'sg-0a1b2c3' at 'securityGroups.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(sg-[0-9a-f]{8,40})$" — a different error COUNT, a different member path and a different value (the element instead of the list).
Why: a client that parses the refusal to learn which input member was rejected is pointed at a synthetic path ('securityGroups.1.member') that does not exist in the request model, and the leading count disagrees with AWS, so any consumer keyed on the error count or the member path is wrong for every list-of-constrained-scalars member in the service.
Fix: the collection branch of the shared constraint-message formatter must aggregate a list's member-constraint violations into a single error at the list's own member path, rendering the list value element-wise and the broken constraints as one bracketed "Member must satisfy constraint: [...]" clause.
Traces: s3files-create-mount-target-security-group-length-bounds#task#3 (cluster also covers task#4).

--- Cause 5 of 5: a collection value is summarised as a count ("51 items") instead of being rendered element-wise ---
AWS: Smithy: UntagResourceRequest.tagKeys targets TagKeys, @required, @length min 1 max 50, bound as httpQuery "tagKeys"; a violation is ValidationException (client, 400). Recorded behavior: AWS's constraint template embeds the REJECTED VALUE, a list rendered element-wise: fixed text "1 validation error detected: Value '" + <[k01, k02, ... ]> + "' at '" + <member path> + "' failed to satisfy constraint: Member must have length less than or equal to " + <the modeled max, 50>. The variable parts are the rendered list, the member path (tagKeys) and the limit; the particular 51 keys of one recording are filler for that template.
Emulator: same status and template, but substitutes a count summary for the value: "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50".
Why: the refusal stops telling the caller WHICH values were rejected — the reason AWS embeds the value — so every list- and map-typed length constraint in the service loses its diagnostic and clients parsing the offending value out of the message get a count.
Fix: the shared constraint-violation message formatter in this service's validation layer must render collection values element-wise, as it already does for scalars. This is the SAME formatter named by Cause 3 of the open behavioral issue 20261229T125150Z-s3files-3-net-new-causes-createaccesspoint-clienttoken-reuse.md (importDataRules) and by Cause 6 of 20261022T204614Z-s3files-six-control-plane-fidelity-defects-missing-nested.md (expirationDataRules); neither carries this wire replay key, so closing them does not close this.
Traces: s3files-untag-resource-tag-keys-count-bounds#task#2.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout (branch issues/finder-wi-8e24c6279088468298e842f2229d5509-1798563829737): 108/127 steps passed (85.0%), 19 mismatched, 13 divergence clusters. Nine of those clusters are bundled here; all are service=s3files, verdict=mismatch, with empty stub_path and empty owned_by.

Cause 1 — errorCode missing (expected status 400, actual 400 in every one of these):
  s3files-create-access-point-posix-uid-range#task#1 (+task#4): detail "$.errorCode: missing (expected 'ValidationException', got None)" — nothing else diverged, so the message already matched AWS.
  s3files-create-mount-target-ipv6-address-length#task#1 (+task#4): same single detail.
  s3files-list-access-points-max-results-bounds#task#1 (+task#2): same single detail.
  s3files-list-file-systems-max-results-range#task#1 (+task#4): same single detail.
  The same "$.errorCode: missing" detail also appears on the four clusters below.

Cause 2 — anchored pattern in the message (400 -> 400):
  s3files-create-file-system-bucket-pattern#task#1:
    Expected $.message: "1 validation error detected: Value '<bucket value>' at 'bucket' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws[a-zA-Z0-9-]*:s3:::.+)"
    Actual   $.message: "... Member must satisfy regular expression pattern: ^(arn:aws[a-zA-Z0-9-]*:s3:::.+)$"
  s3files-list-tags-resource-id-pattern#task#1:
    Expected: "... at 'resourceId' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:aws[-a-z]*:s3files:[0-9a-z-:]+:file-system/fs-[0-9a-f]{17,40}(/access-point/fsap-[0-9a-f]{17,40})?|fs(ap)?-[0-9a-f]{17,40})"
    Actual: the same string wrapped in ^...$
  (the recorded rejected values — a probe bucket name and a short fs- id — are per-run filler for the template.)

Cause 3 — enum clause (400 -> 400), s3files-create-mount-session-network-origin-values#task#1:
  Expected $.message: "1 validation error detected: Value 'PRIVATE_NETWORK' at 'networkOrigin' failed to satisfy constraint: Member must be a valid enum value"
  Actual   $.message: "1 validation error detected: Value 'PRIVATE_NETWORK' at 'networkOrigin' failed to satisfy constraint: Member must satisfy enum value set: [AWS_NETWORK, EXTERNAL_NETWORK]"

Cause 4 — list-member aggregation (400 -> 400), s3files-create-mount-target-security-group-length-bounds#task#3:
  Expected $.message: "1 validation error detected: Value '[sg-0a1b2c3]' at 'securityGroups' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 43, Member must have length greater than or equal to 11, Member must satisfy regular expression pattern: (sg-[0-9a-f]{8,40})]"
  Actual   $.message: "2 validation errors detected: Value 'sg-0a1b2c3' at 'securityGroups.1.member' failed to satisfy constraint: Member must have length greater than or equal to 11; Value 'sg-0a1b2c3' at 'securityGroups.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(sg-[0-9a-f]{8,40})$"

Cause 5 — count summary (400 -> 400), s3files-untag-resource-tag-keys-count-bounds#task#2:
  Expected $.message: "1 validation error detected: Value '[k01, k02, ... , k51]' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50" (the 51 keys rendered element-wise)
  Actual   $.message: "1 validation error detected: Value '51 items' at 'tagKeys' failed to satisfy constraint: Member must have length less than or equal to 50"

Model consulted: smithy_query query=operation/shape on services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json — ValidationException{errorCode @required @length min 1, message}; NetworkOrigin enum [AWS_NETWORK, EXTERNAL_NETWORK]; SecurityGroups @length max 100, member @length 11..43 @pattern ^(sg-[0-9a-f]{8,40})$; TagKeys @length 1..50; CreateFileSystem.bucket @pattern ^(arn:aws[a-zA-Z0-9-]*:s3:::.+)$; ListTagsForResource.resourceId @pattern ^(arn:aws[-a-z]*:s3files:...|fs(ap)?-[0-9a-f]{17,40})$; ListAccessPoints.maxResults @range 1..1000; ListFileSystems.maxResults @range 1..100.

## Steps to Reproduce
Boot the emulator from this checkout and replay the nine fixtures/steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids, or drive the operations directly against the s3files endpoint:

Cause 1: PUT /access-points with a valid fileSystemId and posixUser.uid outside the modeled range (and, equivalently, GET /access-points?fileSystemId=<fs>&maxResults=0, GET /file-systems?maxResults=0, PUT /mount-targets with a 2-character ipv6Address) -> observe HTTP 400 with a body carrying only {"message": ...}; expect {"errorCode": "ValidationException", "message": ...}.

Cause 2: PUT /file-systems with bucket='sim2real-probe-nobkt' (not an s3 ARN) and GET /resource-tags/fs-c52c545e65b3c6b4 (an id shorter than the modeled 17-40 hex) -> observe the pattern clause printed as ^(...)$; expect it printed without the anchors.

Cause 3: POST /file-systems/<existing fs>/mount-sessions with networkOrigin='PRIVATE_NETWORK' -> observe 'Member must satisfy enum value set: [AWS_NETWORK, EXTERNAL_NETWORK]'; expect 'Member must be a valid enum value'.

Cause 4: PUT /mount-targets with a valid fileSystemId/subnetId and securityGroups=['sg-0a1b2c3'] (10 chars, breaking both the min length and the pattern) -> observe '2 validation errors detected' at 'securityGroups.1.member'; expect '1 validation error detected' at 'securityGroups' with the whole list as the value and one bracketed 'Member must satisfy constraint: [...]' clause.

Cause 5: DELETE /resource-tags/<fs>?tagKeys=k01&...&tagKeys=k51 (51 keys) -> observe the value rendered as '51 items'; expect the 51 keys rendered element-wise inside AWS's template.
