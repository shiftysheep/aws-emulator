Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis-video-webrtc-storage.join-storage-session-stream-arn-as-channel-arn-rejected
Issue-Shape-Id: com.amazonaws.kinesisvideowebrtcstorage#AWSAcuityRoutingServiceLambda
Issue-Key: kinesis-video-webrtc-storage.join-storage-session-stream-arn-as-channel-arn-rejected|run#16|AssertionError|assert got == ("ResourceNotFoundException", _NOT_ACTIVE), (
Issue-Finder-Service: com.amazonaws.kinesisvideowebrtcstorage#AWSAcuityRoutingServiceLambda
Issue-Trace-Services: com.amazonaws.kinesisvideowebrtcstorage#AWSAcuityRoutingServiceLambda
Issue-Commit: a65ab64dbb983f76c7174ab7a3b71615b2043611

# JoinStorageSession refuses a non-channel kinesisvideo ARN with 400 InvalidArgumentException instead of resolving it as a channel and answering 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `a65ab64dbb983f76c7174ab7a3b71615b2043611`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
JoinStorageSession

## Description
Cause 1 of 1: JoinStorageSession pre-judges the RESOURCE TYPE embedded in `channelArn` and refuses anything that is not `channel` as a malformed argument, instead of treating the ARN as a channel identifier that simply resolves to no channel. Failing check: kinesis-video-webrtc-storage.join-storage-session-stream-arn-as-channel-arn-rejected.

AWS: Smithy (com.amazonaws.kinesisvideowebrtcstorage#JoinStorageSession) models `channelArn` (target ChannelArn, required) with @pattern ^arn:(aws[a-zA-Z-]*):kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$ — the resource-type segment is `[a-z]+`, so a Kinesis Video *stream* ARN (`.../stream/<name>/<creation-time>`) satisfies the modelled constraint exactly as a `channel` ARN does. The operation's modelled errors are AccessDeniedException (403), ClientLimitExceededException (400), InvalidArgumentException (400) and ResourceNotFoundException (404), where ResourceNotFoundException is documented 'The specified resource is not found.' Recorded behavior: given a syntactically valid kinesisvideo ARN that names no signaling channel the caller's account holds (here, the stream the channel's media-storage configuration is linked to), AWS answers HTTP 404 ResourceNotFoundException with the channel-not-found message this service words for every channel lookup miss — fixed text, no variable parts: "The requested channel is not found or not active." No resource-type pre-check exists at AWS: an ARN that passes @pattern is looked up as a channel, and a miss is a not-found, not an invalid argument.

Emulator: the handler rejects before the lookup with HTTP 400 InvalidArgumentException and emulator-authored prose: "channelArn must name a 'channel' resource, but '<arn>' names a '<resource-type>' resource" (observed with the linked stream's ARN, resource type `stream`). The later ResourceNotFoundException branch — the one that does word CHANNEL_NOT_FOUND_MESSAGE — is never reached for such an ARN.

Why: a client that passes the wrong ARN of the pair (stream vs. channel, an easy confusion precisely because the two are linked by UpdateMediaStorageConfiguration) gets a different HTTP status (400 vs 404), a different error code (InvalidArgumentException vs ResourceNotFoundException) and a message AWS never emits. Retry/branching logic keyed on ResourceNotFoundException — the documented way to detect 'channel gone or not active', including botocore error-code dispatch and waiter/retry wrappers — does not fire, and the caller is told its argument is malformed when it is well-formed. It also leaks the emulator's internal ARN taxonomy to callers in an error string.

Fix: the JoinStorageSession handler's input-ARN gate. The resource-type comparison against SIGNALING_CHANNEL_RESOURCE_TYPE must not produce its own refusal; an ARN that parses must fall through to the channel lookup, so a non-channel ARN (and any channel ARN not held) is answered by the existing not-found branch with CHANNEL_NOT_FOUND_MESSAGE at 404. The parse-failure branch above it is unreachable for @pattern-conforming input and should not be the path that classifies this case either. The sibling JoinStorageSessionAsViewer takes the same `channelArn` shape and should be checked for the same pre-check (no failing check covers it, so it is not claimed here).

This is net-new: no open issue carries this operation (list_existing_issues finds none for JoinStorageSession or this service). The open issues 20261226T185031Z-kinesis-video-describesignalingchannel-wrong-behavior.md and 20261228T204844Z-kinesis-video-describesignalingchannel-error-response.md discuss which operations word CHANNEL_NOT_FOUND_MESSAGE, but they are about the kinesis-video control plane's census comments, not about this handler short-circuiting that message with a 400.

Traces: kinesis-video-webrtc-storage.join-storage-session-stream-arn-as-channel-arn-rejected (handler: services/service-com-amazonaws-kinesisvideowebrtcstorage-awsacuityroutingservicelambda/src/ops/join_storage_session.rs lines 222-234, the pre-check; lines 255-262, the not-found branch it bypasses).

## Evidence
Expected (AWS): JoinStorageSession(channelArn=<ARN of the Kinesis video stream linked to the channel>) -> HTTP 404, Error.Code = "ResourceNotFoundException", Error.Message = "The requested channel is not found or not active." (entirely fixed text; the request's ARN is not interpolated).

Actual (emulator): HTTP 400, Error.Code = "InvalidArgumentException", Error.Message = "channelArn must name a 'channel' resource, but 'arn:aws:kinesisvideo:us-west-2:000000000000:stream/sim2real-kvsa-s-0cec56a91ca1/1798610406179' names a 'stream' resource". Fixed text of the emulator's message: "channelArn must name a 'channel' resource, but '" ... "' names a '" ... "' resource"; its variable parts are the request's channelArn and the resource-type segment parsed out of it (the account id, stream name and creation-time digits shown are this run's values, not part of any template). AWS emits no message of this form for this operation.

Assertion from the replay:
  AssertionError: JoinStorageSession given the linked stream's ARN as channelArn: ('InvalidArgumentException', "channelArn must name a 'channel' resource, but 'arn:aws:kinesisvideo:...:stream/.../...' names a 'stream' resource")
  expected == ("ResourceNotFoundException", "The requested channel is not found or not active.")

Side effect check that did pass/was not reached: the stream's mapping must still name only its channel after the refusal (DescribeMappedResourceConfiguration) — the refusal itself must write nothing either way.

## Steps to Reproduce
1. kinesisvideo.CreateStream(StreamName=<name>, DataRetentionInHours=1) -> StreamARN; wait for StreamInfo.Status == ACTIVE.
2. kinesisvideo.CreateSignalingChannel(ChannelName=<name>, ChannelType=SINGLE_MASTER) -> ChannelARN; wait for ChannelInfo.ChannelStatus == ACTIVE.
3. kinesisvideo.UpdateMediaStorageConfiguration(ChannelARN=<channel>, MediaStorageConfiguration={StreamARN: <stream>, Status: ENABLED}).
4. kinesisvideo.GetSignalingChannelEndpoint(ChannelARN=<channel>, SingleMasterChannelEndpointConfiguration={Protocols:[WEBRTC], Role:MASTER}) -> the single WEBRTC ResourceEndpoint; build a kinesis-video-webrtc-storage client against it.
5. JoinStorageSession(channelArn=<channel ARN>) -> succeeds (200).
6. JoinStorageSession(channelArn=<the STREAM ARN from step 1>) -> observe HTTP 400 InvalidArgumentException "channelArn must name a 'channel' resource, ..."; AWS answers HTTP 404 ResourceNotFoundException "The requested channel is not found or not active."
7. kinesisvideo.DescribeMappedResourceConfiguration(StreamARN=<stream>) -> MappedResourceConfigurationList must still contain exactly the channel ARN (the refusal writes nothing).
