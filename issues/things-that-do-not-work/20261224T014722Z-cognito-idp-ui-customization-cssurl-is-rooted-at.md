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
Issue-Commit: 3ded3861f7ba65e74f2d3df3d3ab2dc6f85dbb5b

# cognito-idp UI customization CSSUrl is rooted at the emulator listener instead of the pool domain CloudFront distribution

> _Note: this issue was identified against the code base at commit `3ded3861f7ba65e74f2d3df3d3ab2dc6f85dbb5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUICustomization

## Description
Two net-new causes, both in the hosted-UI customization read/write path, both producing a UICustomization.CSSUrl whose host is the emulator's own data listener rather than the user pool domain's hosted-UI distribution host. The requirement at issue is the URL's ORIGIN, not the per-run distribution id or port: CSSUrl must be rooted at the same host that DescribeUserPoolDomain reports as the pool's CloudFrontDistribution for the pool whose customization is being read or written, with the path <userPoolId>/<clientId or ALL>/<cssVersion>/assets/CSS/custom-css.css. Related open issue 20261216T191428Z-cognito-idp-user-pool-domain-managed-login-and.md covers DescribeUserPoolDomain's own CloudFrontDistribution field; it does NOT cover the CSSUrl built by the UI-customization operations, so these two causes are filed here.

Cause 1 of 2: SetUICustomization returns a CSSUrl pointing at the emulator listener (fixture cognito-idp-ui-customization-crud, step task#4; same cluster also covers cognito-idp-ui-customization-global-and-client task#4 and task#6, cognito-idp-ui-customization-lifecycle task#5 and task#7, cognito-idp-ui-customization-requires-domain task#6, cognito-idp-ui-customization-round-trip task#5).
AWS: recorded behavior only — the Smithy model's UICustomizationType declares UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate and does not model CSSUrl at all, so the wire recording is the only statement of its form. The recording shows HTTP 200 with CSSUrl = https://<pool-domain-cloudfront-host>/<userPoolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css — i.e. an https URL on the hosted-UI distribution host of the pool's domain, with the literal path segments 'assets/CSS/custom-css.css' and the literal '{{css_version}}' placeholder at the version position on the write path. The host label itself (dpp0gtxikpq3y.cloudfront.net in the recording) is a per-run generated value and is not the requirement; that it is the pool domain's distribution host is.
Emulator: returns HTTP 200 with CSSUrl = https://127.0.0.1:<data-listener-port>/<userPoolId>/<clientId>/{{css_version}}/assets/CSS/custom-css.css — the path and the {{css_version}} placeholder are right, but the origin is the emulator's own data listener (verdict host_not_own) rather than the pool domain's hosted-UI host.
Why: a client that takes CSSUrl and fetches it, stores it, or renders it into a page gets a loopback address scoped to one emulator process instead of a hosted-UI origin. Anything that asserts the customization is served from the pool's hosted-UI domain, or that correlates CSSUrl's host with DescribeUserPoolDomain's CloudFrontDistribution, fails even though the customization was stored correctly.
Fix: the SetUICustomization handler's response construction in the cognito-idp service — the CSSUrl it formats must resolve the pool's configured domain and use that domain's hosted-UI distribution host, not the request/listener address.

Cause 2 of 2: GetUICustomization returns the same wrongly-rooted CSSUrl on the read path (fixture cognito-idp-ui-customization-lifecycle, step task#6; same cluster also covers cognito-idp-ui-customization-lifecycle task#8 and cognito-idp-ui-customization-requires-domain task#7).
AWS: recorded behavior only (CSSUrl is unmodelled, as above). The recording shows HTTP 200 with CSSUrl = https://<pool-domain-cloudfront-host>/<userPoolId>/ALL/<cssVersion>/assets/CSS/custom-css.css — on the read path the version position carries the stored CSS version rather than the placeholder, and 'ALL' appears where the customization is pool-wide rather than per-client.
Emulator: returns HTTP 200 with CSSUrl = https://127.0.0.1:<data-listener-port>/<userPoolId>/ALL/<cssVersion>/assets/CSS/custom-css.css (verdict resource_not_identified): again the emulator's listener origin instead of the pool domain's hosted-UI host. The version segment also differs between recording and replay, but that is a per-run clock value and is NOT part of this finding.
Why: the same client breakage as cause 1, on the read path that applications actually poll after a customization change.
Fix: the GetUICustomization handler's response construction in the cognito-idp service, sharing one CSSUrl formatter with SetUICustomization so both derive the origin from the pool's domain record.

## Evidence
Cause 1 — fixture cognito-idp-ui-customization-crud#task#4, SetUICustomization, expected 200 / actual 200:
  $.UICustomization.CSSUrl: value_mismatch
    expected 'https://dpp0gtxikpq3y.cloudfront.net/us-west-2_2027a7674/b5a159e938ea4a4fbacda8c4f5/{{css_version}}/assets/CSS/custom-css.css'
    actual   'https://127.0.0.1:42983/us-west-2_2027a7674/b5a159e938ea4a4fbacda8c4f5/{{css_version}}/assets/CSS/custom-css.css'
  Cluster of 7 steps (affected_count 7).
  Fixed text: scheme 'https://', path segments '/assets/CSS/custom-css.css', and the '{{css_version}}' placeholder on the write path. Values from request/state: the user pool id, the app client id, and the host — which must come from the pool domain's hosted-UI distribution, not from the emulator's listener. 'dpp0gtxikpq3y.cloudfront.net' and ':42983' are per-run values, not requirements.

Cause 2 — fixture cognito-idp-ui-customization-lifecycle#task#6, GetUICustomization, expected 200 / actual 200:
  $.UICustomization.CSSUrl: resource_not_identified
    expected 'https://dpp0gtxikpq3y.cloudfront.net/us-west-2_d36405031/ALL/20260907020800/assets/CSS/custom-css.css'
    actual   'https://127.0.0.1:33499/us-west-2_d36405031/ALL/20261224012825/assets/CSS/custom-css.css'
  Cluster of 3 steps (affected_count 3).
  Fixed text: 'https://', the 'ALL' segment for a pool-wide customization, '/assets/CSS/custom-css.css'. Values from request/state: user pool id and stored CSS version; host must be the pool domain's hosted-UI distribution. The differing version segment (20260907020800 vs 20261224012825) is a per-run clock value and is explicitly not part of this finding.

Smithy: com.amazonaws.cognitoidentityprovider#UICustomizationType declares no CSSUrl member (UserPoolId, ClientId, ImageUrl, CSS, CSSVersion, LastModifiedDate, CreationDate only) — hence 'recorded behavior only' for the field's form.

## Steps to Reproduce
1. git_clone() and replay_wire_corpus() against this checkout (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture 'cognito-idp-ui-customization-crud' step 'task#4' — CreateUserPool, create an app client, CreateUserPoolDomain, then SetUICustomization with CSS for that client. Read $.UICustomization.CSSUrl from the 200 response: its host is the emulator's data listener (127.0.0.1:<port>) instead of the host DescribeUserPoolDomain reports as CloudFrontDistribution for that pool.
3. Cause 2: replay fixture 'cognito-idp-ui-customization-lifecycle' step 'task#6' — after setting a pool-wide (ALL) customization on a pool with a domain, call GetUICustomization and read $.UICustomization.CSSUrl; the same loopback origin is returned on the read path.
4. Confirm a fix by re-replaying both bindings: cognito-idp-ui-customization-crud#task#4 and cognito-idp-ui-customization-lifecycle#task#6 (together they cover all 10 affected steps).
