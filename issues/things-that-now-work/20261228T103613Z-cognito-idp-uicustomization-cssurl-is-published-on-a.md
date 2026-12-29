Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-set-ui-customization-id-pattern-edges
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-set-ui-customization-id-pattern-edges cognito-idp-ui-customization-crud cognito-idp-ui-customization-global-and-client cognito-idp-ui-customization-lifecycle cognito-idp-ui-customization-requires-domain cognito-idp-ui-customization-round-trip cognito-idp-ui-customization-and-risk-configuration
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|SetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Key: cognito-idp|GetUICustomization|2xx->2xx|$.UICustomization.CSSUrl
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# cognito-idp: UICustomization CSSUrl is published on a cloudfront.net host the emulator does not serve

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUICustomization

## Description
The hosted-UI customization write and read paths both return a UICustomization.CSSUrl whose authority is an invented `*.cloudfront.net` host, which is not an address this emulator answers on, and the write path additionally emits an unsubstituted template placeholder in the version segment of the path. 2 causes, both in cognito-idp.

Cause 1 of 2: SetUICustomization publishes CSSUrl on a foreign host and leaks the literal `{{css_version}}` placeholder (fixture cognito-idp-set-ui-customization-id-pattern-edges, step task#7).
AWS: Smithy: SetUICustomization output member UICustomization is required and targets UICustomizationType, whose members include CSSUrl (ImageUrlType-style URL path) and CSSVersion ("The CSS version number"). The model does not fix the host, so: recorded behavior only — the recording shows a CSSUrl that resolves against the serving endpoint, with a concrete CSS version in the version position of the path (the replay asserts the URL's shape and ownership, not a literal value). The requirement is that every URL the emulator hands back is reachable at the authority the client used to reach the API, and that every path segment is a resolved value, never a template token.
Emulator: returns CSSUrl = `https://dkyyzeib1u2xm.cloudfront.net/<poolId>/ALL/{{css_version}}/assets/CSS/custom-css.css` — HTTP 200, so the body is otherwise accepted. Replay verdict `host_not_own` on `$.UICustomization.CSSUrl`: the announced authority (`<generated>.cloudfront.net`) is a host the emulator neither serves nor is reached on, and the fourth path segment is the literal two-brace token `{{css_version}}` instead of the CSSVersion value for the customization just written. The host label and the pool id vary per run; the defect is the foreign authority and the unexpanded token, not those values.
Why: a client that stores the CSSUrl returned by SetUICustomization and later fetches it gets a DNS/connection failure against a CloudFront name that does not exist in the emulated environment; any console or hosted-UI shell that renders the stylesheet from that URL silently loses the customization. The `{{css_version}}` token also means the URL cannot be version-matched against CSSVersion, so cache-busting logic keyed on it breaks.
Fix: the SetUICustomization response serializer / the UI-customization URL builder in the cognito-idp handler — it must compose CSSUrl from the request's own endpoint authority and substitute the stored CSS version rather than rendering a template string.
Traces: cognito-idp-set-ui-customization-id-pattern-edges#task#7 (representative); cluster also covers cognito-idp-ui-customization-crud#task#4, cognito-idp-ui-customization-global-and-client#task#4 and #task#6, cognito-idp-ui-customization-lifecycle#task#5 and #task#7, cognito-idp-ui-customization-requires-domain#task#6, cognito-idp-ui-customization-round-trip#task#5.

Cause 2 of 2: GetUICustomization publishes the same foreign-host CSSUrl on the read path (fixture cognito-idp-set-ui-customization-id-pattern-edges, step task#8).
AWS: Smithy: GetUICustomization output member UICustomization is required and targets UICustomizationType with member CSSUrl. Recorded behavior only: the read path returns a CSSUrl on the serving endpoint, so a client that reads the customization back can fetch the stylesheet it just wrote.
Emulator: returns HTTP 200 with CSSUrl = `https://dkyyzeib1u2xm.cloudfront.net/<poolId>/ALL/<cssVersion>/assets/CSS/custom-css.css`. Replay verdict `host_not_own` on `$.UICustomization.CSSUrl`. Here the version segment IS resolved, so the two paths disagree with each other as well as with AWS, but the authority is still a `*.cloudfront.net` name the emulator does not serve.
Why: the read-back URL is the one clients actually consume (console refresh, hosted-UI bootstrap). Pointing it at an unreachable CloudFront authority makes every retrieved customization unloadable, and makes the write/read pair inconsistent in the version segment.
Fix: the GetUICustomization response serializer must build CSSUrl through the same endpoint-aware URL builder as the write path.
Traces: cognito-idp-set-ui-customization-id-pattern-edges#task#8 (representative); cluster also covers cognito-idp-ui-customization-and-risk-configuration#task#6, cognito-idp-ui-customization-crud#task#5, cognito-idp-ui-customization-global-and-client#task#5/#task#7/#task#8, cognito-idp-ui-customization-lifecycle#task#6 and #task#8, cognito-idp-ui-customization-requires-domain#task#7, cognito-idp-ui-customization-round-trip#task#6.

Related but NOT covering: open issues 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md and 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md concern the hosted-UI/OAuth2 prefix domain and token issuer hosts; neither carries the UICustomization CSSUrl replay key, and the replay reports no owner for these two clusters.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200):

Cause 1 — SetUICustomization, expected 200 / actual 200, cluster of 9 steps:
  $.UICustomization.CSSUrl: host_not_own (expected '<shaped-not-asserted>', got 'https://dkyyzeib1u2xm.cloudfront.net/us-west-2_1f4d96b73/ALL/{{css_version}}/assets/CSS/custom-css.css')
  Note the unsubstituted '{{css_version}}' path segment.

Cause 2 — GetUICustomization, expected 200 / actual 200, cluster of 10 steps:
  $.UICustomization.CSSUrl: host_not_own (expected '<shaped-not-asserted>', got 'https://dkyyzeib1u2xm.cloudfront.net/us-west-2_1f4d96b73/ALL/20261228101724/assets/CSS/custom-css.css')

Expected in both: a CSSUrl whose authority is the endpoint the request was sent to (the emulator's own data listener), with a resolved CSS version in the version segment.
Actual in both: an authority of the form '<random-label>.cloudfront.net', which the emulator does not serve and cannot be resolved by a client in the emulated environment.

## Steps to Reproduce
1. Replay fixture cognito-idp-set-ui-customization-id-pattern-edges against the emulator.
2. Step task#7 calls SetUICustomization for a user pool (CSS body, ClientId 'ALL'/absent). Read $.UICustomization.CSSUrl in the 200 response: its authority is a *.cloudfront.net name, not the emulator endpoint the request was sent to, and the version path segment is the literal '{{css_version}}'.
3. Step task#8 calls GetUICustomization for the same pool. $.UICustomization.CSSUrl again carries the *.cloudfront.net authority (version segment resolved this time).
4. Attempt an HTTP GET of either returned CSSUrl from the same client: it does not resolve to the emulator.
5. Same divergence reproduces in cognito-idp-ui-customization-crud, -lifecycle, -global-and-client, -requires-domain and -round-trip.
