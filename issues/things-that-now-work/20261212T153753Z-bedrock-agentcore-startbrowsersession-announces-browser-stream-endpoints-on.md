Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-browser-os-actions-on-own-session
Issue-Step: setup#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-browser-os-actions-on-own-session bedrock-agentcore-error-double-stop-and-invoke-terminated
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|StartBrowserSession|2xx->2xx|$.streams.automationStream.streamEndpoint
Issue-Key: bedrock-agentcore|StartBrowserSession|2xx->2xx|$.streams.liveViewStream.streamEndpoint
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 0cf447ed4b3382ab9319e42c1b35692a590d750e

# bedrock-agentcore StartBrowserSession announces browser stream endpoints on an address the service is not reached on

> _Note: this issue was identified against the code base at commit `0cf447ed4b3382ab9319e42c1b35692a590d750e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
1 cause.

Cause 1 of 1: StartBrowserSession returns 200 with a streams object whose automationStream.streamEndpoint and liveViewStream.streamEndpoint are built on a loopback host and a port that is not the port the caller reached the service on, so neither announced stream address is connectable by the client that received it.

AWS: Smithy (com.amazonaws.bedrockagentcore) StartBrowserSession -> StartBrowserSessionResponse.streams : BrowserSessionStream, whose automationStream.streamEndpoint (required, BrowserStreamEndpoint, @length 10..512) is documented as "The endpoint URL for the automation stream. This URL is used to establish a WebSocket connection to the stream for sending commands and receiving responses", and liveViewStream.streamEndpoint as "The endpoint URL for the live view stream. This URL is used to establish a connection to receive visual updates from the browser session". The requirement is therefore that each returned URL be an address the same caller can connect to: AWS builds both on the service endpoint host the request was made against, with the wss:// scheme for the automation stream and https:// for the live view, and the per-session resource path /browser-streams/{browserIdentifier}/sessions/{sessionId}/<automation|live-view>. The recording shows exactly that shape (scheme, the service's own host, the browserIdentifier from the request and the sessionId from this response). Host, port and the generated sessionId value itself are environment-specific and are NOT the requirement here; what is required is that the announced authority be the authority the client reached the service on, and that the path carry this session's own identifiers.

Emulator: for the same call the emulator answers 200 but announces a different authority than the one it serves on. Replay reached the data listener on port 37453 (replay summary: "/__admin/health answered 200 and the :37453 data listener accepts") while the response announced 'wss://127.0.0.1:34965/browser-streams/<browserIdentifier>/sessions/<sessionId>/automation' and 'https://127.0.0.1:34965/browser-streams/<browserIdentifier>/sessions/<sessionId>/live-view' - a loopback host plus a port that is not the listener the request arrived on. The comparator classed both members as resource_not_identified because the announced URL does not identify a reachable stream for the session. The scheme and path template are otherwise correct, and the sessionId it mints does satisfy BrowserSessionId @pattern ^[0-9a-zA-Z]{1,40}$, so the id format is not part of this finding.

Why: a client gets a 200 and two URLs it cannot use. Any SDK or agent runtime that takes streams.automationStream.streamEndpoint and opens the WebSocket, or renders liveViewStream.streamEndpoint, connects to an address the emulator is not listening on (and, from any other host or container, to its own loopback), so browser automation and live view fail with a connection error even though the session was created successfully. The failure surfaces far from StartBrowserSession, which makes it read as a client bug rather than an endpoint-advertisement bug.

Fix: the StartBrowserSession handler's response construction for the streams member - it must derive the announced authority from the request the session was started on (the Host/authority the data listener was reached on, and that listener's own port) rather than from a hardcoded or separately allocated loopback address, and keep the scheme/path template per session. The same builder serves the live-view and automation endpoints, so both are fixed together. Related but NOT covering this: open issue 20261127T220709Z-bedrock-agentcore-evaluate-rating-and-the-default-browser-viewport-remain.md concerns the browser session's default viewport dimensions, not stream endpoint advertisement.

Traces: bedrock-agentcore-browser-os-actions-on-own-session#setup#3 (representative) and bedrock-agentcore-error-double-stop-and-invoke-terminated#setup#1 - both StartBrowserSession, both diverging on $.streams.automationStream.streamEndpoint and $.streams.liveViewStream.streamEndpoint.

## Evidence
Fixture bedrock-agentcore-browser-os-actions-on-own-session, step setup#3, StartBrowserSession, expected status 200, actual status 200.

Expected (recorded AWS):
  $.streams.automationStream.streamEndpoint = wss://bedrock-agentcore.us-west-2.amazonaws.com/browser-streams/sim2realprobe_brw_e8540bfc-mcdesbgmji/sessions/01M8TWK51Q1MP8J68PP61GMZ2R/automation
  $.streams.liveViewStream.streamEndpoint  = https://bedrock-agentcore.us-west-2.amazonaws.com/browser-streams/sim2realprobe_brw_e8540bfc-mcdesbgmji/sessions/01M8TWK51Q1MP8J68PP61GMZ2R/live-view

Actual (emulator):
  $.streams.automationStream.streamEndpoint = wss://127.0.0.1:34965/browser-streams/sim2realprobe_brw_e8540bfc-mcdesbgmji/sessions/1a26adc25b80000000000000001/automation
  $.streams.liveViewStream.streamEndpoint  = https://127.0.0.1:34965/browser-streams/sim2realprobe_brw_e8540bfc-mcdesbgmji/sessions/1a26adc25b80000000000000001/live-view

Comparator verdict for both members: resource_not_identified. The host/port of the recording and the concrete session id are environment-specific; the invariant being violated is that the announced authority is not the authority the request was served on - the replay reached the data listener on :37453 while the response advertised :34965 - and the two URLs are therefore unreachable for the client that received them. Same divergence cluster also hit by fixture bedrock-agentcore-error-double-stop-and-invoke-terminated#setup#1 (divergence_key service=bedrock-agentcore|StartBrowserSession|status=200->200|keys=$.streams.automationStream.streamEndpoint,$.streams.liveViewStream.streamEndpoint).

## Steps to Reproduce
1. Boot the emulator from this checkout and note the port the data listener accepts on (the replay summary reports it, e.g. :37453).
2. Replay fixture bedrock-agentcore-browser-os-actions-on-own-session and stop at step setup#3, or call StartBrowserSession directly: PUT /browsers/{browserIdentifier}/sessions/start against the data listener, with a browser created by the preceding setup steps.
3. Read the 200 response's streams.automationStream.streamEndpoint and streams.liveViewStream.streamEndpoint.
4. Observe the announced authority is 127.0.0.1:<other-port>, not the host:port the request was just served on, so opening the WebSocket at the automation endpoint (or fetching the live-view endpoint) from the same client fails to connect.
5. Fixture bedrock-agentcore-error-double-stop-and-invoke-terminated#setup#1 reproduces the identical divergence.

## Resolution

Both halves of the announcement were corrected where the rule lives rather than in the handler:

1. WHICH ADDRESS THE CLIENT REACHED. `services/common/src/data_plane_addressing.rs` now ranks
   every statement a forwarding front end makes about where the client dialled above what the
   request states about itself: a front end that re-addresses a request to the socket this
   process is served on replaces the client's `Host` with its own upstream, so the front door's
   PORT, stated by that front end on a host of AWS's own, is read before the upstream `Host`.
   Previously the upstream `Host` won and the announcement carried this process's own port
   instead of the port the client reached — the ":34965 announced, :37453 reached" above. The
   correction is in the one reading every service announces an address of its own through, so it
   holds for every announced endpoint of this emulator and not only for these two members.
2. THE ANNOUNCED ADDRESS IS ANSWERED. The live view address this service announces is now claimed
   and served by this service (`src/service/browser_live_view.rs`): a `GET`/`HEAD` of it answers
   the addressed session's own screen as a PNG while the session is `READY`, and names no session
   otherwise. Before, nothing answered at the address the start handed out.

NOT fixed, and recorded here rather than left implicit: the AUTOMATION stream keeps the authority
the request reached (what this issue requires), and that address still answers no WebSocket
upgrade. The emulator's front door cannot carry one — `vendor/server/src/listeners.rs:548` refuses
an upgrade on a core HTTP listener, and the front-door seam hands a service one buffered request
and takes one buffered response — so no address announced on the authority the client reached can
complete an RFC 6455 handshake. Serving it would mean announcing a core-owned socket of its own
(the pattern the AppSync real-time and Kinesis Video signalling planes use), which carries a port
other than the one the request reached and is what this issue reports as the defect; that trade is
left to a change that owns it.

