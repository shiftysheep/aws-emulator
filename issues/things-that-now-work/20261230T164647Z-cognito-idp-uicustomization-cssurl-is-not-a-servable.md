Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-ui-customization-crud
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 657bb95653e3ee9dc5bda7c8d3d12365141ea5d9

# cognito-idp: UICustomization CSSUrl is not a servable asset host (2 causes)

> _Note: this issue was identified against the code base at commit `657bb95653e3ee9dc5bda7c8d3d12365141ea5d9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUICustomization

## Description
Both the write path and the read path of the hosted-UI customization surface return a UICustomization.CSSUrl whose authority is a loopback host and an arbitrary port, instead of the CDN asset host AWS publishes. Every other component of the URL (the user pool id, the app-client id or the literal ALL, and the /assets/CSS/custom-css.css suffix) is already correct, so the defect is confined to how the authority of that URL is built.

Cause 1 of 2 - SetUICustomization returns a CSSUrl on a loopback host:port (fixture cognito-idp-ui-customization-crud, step task#4; 7 steps in the cluster).
AWS: recorded behavior only - the service's Smithy model of UICustomizationType (UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate) does not model a CSSUrl member at all, so there is no modelled constraint to cite and the requirement comes from the recording. The recording shows SetUICustomization answering HTTP 200 with UICustomization.CSSUrl as an absolute https URL whose authority is a CloudFront-style asset distribution domain and whose path is /<UserPoolId>/<ClientId-or-ALL>/<CSSVersion>/assets/CSS/custom-css.css. The fixed text of that URL is the scheme, the /assets/CSS/custom-css.css suffix and the three-segment path layout; the variable parts are the asset host, the pool id and client id taken from the request, and the CSS version taken from the stored customization. The specific distribution label in the recording is a per-environment value and is not itself the requirement - what is required is that the authority is a host the deployment actually serves the stylesheet from.
Emulator: answers HTTP 200 but builds the authority from a loopback address with a port that is neither stable nor the port the emulator is reachable on. In this replay the data listener accepts on :43449, while SetUICustomization returned a CSSUrl on 127.0.0.1:38611 and GetUICustomization returned one on 127.0.0.1:43949 - three different authorities in one run, so the port is being synthesized per response rather than taken from the emulator's own endpoint configuration.
Why: the CSSUrl is the only handle a client has for fetching the hosted-UI stylesheet it just uploaded. A client that stores the returned URL, hands it to a browser, or round-trips it through a console or an infrastructure template gets an address that resolves to nothing: the host is loopback (so it is wrong for any caller that is not on the emulator host) and the port is not the one the emulator listens on (so it is wrong even for a caller that is). The upload appears to succeed while the asset it describes is unfetchable, and no error is raised at any point.
Fix: the SetUICustomization handler's response construction - specifically the helper that composes the UI-customization asset URL. It must take the authority from the emulator's configured, externally reachable endpoint (the same address the data listener accepts on) rather than minting a loopback host and a fresh port per response.
Traces: cognito-idp-ui-customization-crud#task#4 (representative), plus cognito-idp-ui-customization-global-and-client#task#4, cognito-idp-ui-customization-global-and-client#task#6, cognito-idp-ui-customization-lifecycle#task#5, cognito-idp-ui-customization-lifecycle#task#7, cognito-idp-ui-customization-requires-domain#task#6, cognito-idp-ui-customization-round-trip#task#5.

Cause 2 of 2 - GetUICustomization returns a CSSUrl on a loopback host:port (fixture cognito-idp-ui-customization-lifecycle, step task#6; 3 steps in the cluster).
AWS: recorded behavior only, same basis as Cause 1 - CSSUrl is unmodelled in UICustomizationType, and the recording shows GetUICustomization answering HTTP 200 with the same absolute https URL on the CDN asset host, including the pool-level form in which the client-id segment is the literal ALL when the customization is the pool-wide one. The read path must return the same URL the write path published for that customization.
Emulator: answers HTTP 200 with the stored customization but recomposes the authority as a loopback host and port (127.0.0.1:43949 in this replay) rather than echoing the address the stylesheet is served from, so a read of an existing customization also hands back an unfetchable URL. The port it emits differs from the one its own SetUICustomization emitted for a customization in the same run, so the write and read paths do not even agree with each other.
Why: a client that reads back a customization - to display it, to diff it before an update, or to fetch the live stylesheet - cannot reach the asset, and cannot rely on the URL being the same one it was given at write time. Because the two paths disagree, a client caching the URL from a write and revalidating it with a read sees a spurious change.
Fix: the GetUICustomization handler's response construction, sharing the corrected asset-URL helper with SetUICustomization so both paths derive the authority from the emulator's configured reachable endpoint and produce an identical URL for the same customization.
Traces: cognito-idp-ui-customization-lifecycle#task#6 (representative), plus cognito-idp-ui-customization-lifecycle#task#8, cognito-idp-ui-customization-requires-domain#task#7.

No open issue covers this. The existing announced-address issues for this service - 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md, 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md and 20261229T150238Z-cognito-idp-elbv2-the-user-pool-s-hosted.md - concern the token issuer claim and the hosted-UI/OAuth2 prefix domain, not the UI-customization asset URL, and none of them carries these fixtures' replay keys.

## Evidence
Cause 1 - SetUICustomization, fixture cognito-idp-ui-customization-crud step task#4, expected status 200 / actual status 200:
  $.UICustomization.CSSUrl: resource_not_identified
    expected 'https://dpp0gtxikpq3y.cloudfront.net/us-west-2_c40349afd/fb88853606f648b9a48ca9ae0a/{{css_version}}/assets/CSS/custom-css.css'
    actual   'https://127.0.0.1:38611/us-west-2_c40349afd/fb88853606f648b9a48ca9ae0a/20261230162806/assets/CSS/custom-css.css'
  The pool id (us-west-2_c40349afd), the client id (fb88853606f648b9a48ca9ae0a) and the /assets/CSS/custom-css.css suffix all match; only the authority diverges (CDN asset host -> 127.0.0.1:38611). The version segment is a normalized placeholder in the expectation and is not part of the divergence. Cluster covers 7 steps across 5 fixtures (cognito-idp-ui-customization-crud, -global-and-client, -lifecycle, -requires-domain, -round-trip).

Cause 2 - GetUICustomization, fixture cognito-idp-ui-customization-lifecycle step task#6, expected status 200 / actual status 200:
  $.UICustomization.CSSUrl: resource_not_identified
    expected 'https://dpp0gtxikpq3y.cloudfront.net/us-west-2_d60f369fb/ALL/20260907020800/assets/CSS/custom-css.css'
    actual   'https://127.0.0.1:43949/us-west-2_d60f369fb/ALL/20261230162740/assets/CSS/custom-css.css'
  Pool id and the pool-level 'ALL' client segment match; the authority diverges (CDN asset host -> 127.0.0.1:43949). Cluster covers 3 steps across 2 fixtures.

Cross-cause evidence that the authority is synthesized rather than taken from the emulator's endpoint: the replay summary reports the emulator's data listener accepting on :43449, while the two causes emitted :38611 and :43949 in the same run. No status or error-code divergence accompanies either cause - both answer 200, so the unfetchable URL is returned silently.

## Steps to Reproduce
1. Boot the emulator from this checkout (the replay harness reports /__admin/health 200 and the data listener accepting).
2. Replay fixture cognito-idp-ui-customization-crud and stop at step task#4: it creates a user pool and an app client, then calls SetUICustomization with a CSS body for that client. Read UICustomization.CSSUrl from the 200 response - its authority is 127.0.0.1 with a port that is not the emulator's data-listener port, instead of the CDN asset host in the recording. Attempt an HTTP GET of that URL: nothing serves it.
3. Replay fixture cognito-idp-ui-customization-lifecycle and stop at step task#6: after a pool-level SetUICustomization, GetUICustomization is called with only UserPoolId. Read UICustomization.CSSUrl from the 200 response - the client-id segment is correctly 'ALL' and the path matches, but the authority is again 127.0.0.1 with yet another port.
4. Compare the authority returned by step task#5 (SetUICustomization) and step task#6 (GetUICustomization) of cognito-idp-ui-customization-lifecycle, and both against the port the emulator's data listener accepts on: all three differ, showing the host:port is minted per response.
5. The remaining cluster members reproduce the same way: cognito-idp-ui-customization-global-and-client#task#4 and #task#6, cognito-idp-ui-customization-lifecycle#task#5/#task#7/#task#8, cognito-idp-ui-customization-requires-domain#task#6/#task#7, cognito-idp-ui-customization-round-trip#task#5.
