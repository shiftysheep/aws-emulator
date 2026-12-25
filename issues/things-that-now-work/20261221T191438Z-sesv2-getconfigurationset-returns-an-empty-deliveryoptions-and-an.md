Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-configuration-set-name-length-limit
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-configuration-set-name-length-limit
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|GetConfigurationSet|2xx->2xx|$.DeliveryOptions.SharedPoolDeliveryMode
Issue-Related: 20261217T072917Z-sesv2-configuration-set-name-length-refusal-and-getconfigurationset.md
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 8a36f247744e85a16e325ba920d064f53ba4fff4

# SESv2 GetConfigurationSet returns an empty DeliveryOptions and an invented LastFreshStart

> _Note: this issue was identified against the code base at commit `8a36f247744e85a16e325ba920d064f53ba4fff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
Reading back a configuration set that was created without DeliveryOptions and without ReputationOptions diverges in two response members: the DeliveryOptions block is serialized as an empty object instead of carrying the defaulted shared-pool delivery mode, and ReputationOptions.LastFreshStart is populated with a timestamp for a set that has never been given a fresh start. This issue bundles 2 causes; both must be closed before submitting.

Cause 1 of 2 - DeliveryOptions is returned empty, without the defaulted SharedPoolDeliveryMode.
AWS: Smithy GetConfigurationSet output member DeliveryOptions -> com.amazonaws.sesv2#DeliveryOptions {TlsPolicy, SendingPoolName, MaxDeliverySeconds (@range 300..50400), SharedPoolDeliveryMode -> enum SharedPoolDeliveryMode values [GLOBAL, REGIONAL, ACCOUNT]}. The model documents SharedPoolDeliveryMode: "ACCOUNT - The configuration set uses the shared pool delivery mode of your account" and "If you don't specify a value, the configuration set uses the shared pool delivery mode of your account." Accordingly a configuration set created with no DeliveryOptions reads back WITH a DeliveryOptions block whose SharedPoolDeliveryMode is the defaulted value ACCOUNT, and whose remaining members (TlsPolicy, SendingPoolName, MaxDeliverySeconds, and the account-specific routing members) are absent. Status 200.
Emulator: GetConfigurationSet answers 200 with DeliveryOptions present but EMPTY ({}) - SharedPoolDeliveryMode is missing entirely.
Why: a client that reads DeliveryOptions.SharedPoolDeliveryMode to learn the effective delivery mode of the set (for example to decide whether sending is regional or global before it routes a campaign) gets no value at all and must guess the account default; code that treats the member as always-present on a 200 read sees a null where an enum is modeled.
Fix: the GetConfigurationSet serializer and the configuration-set state it reads - materialize the defaulted SharedPoolDeliveryMode (ACCOUNT) when the set was created without delivery options, rather than emitting a bare empty structure.
Traces: sesv2-configuration-set-name-length-limit#task#4.

Cause 2 of 2 - ReputationOptions.LastFreshStart is populated for a set that never had a fresh start.
AWS: Smithy ReputationOptions {ReputationMetricsEnabled (boolean, @default false), LastFreshStart (timestamp)}; LastFreshStart is documented as the date and time when the reputation metrics were last given a fresh start. A newly created configuration set has had no fresh start, so the member is absent from the response. Status 200.
Emulator: ReputationOptions.LastFreshStart is present and set to the moment the configuration set was created (a per-run epoch value; the value itself is not the requirement - its presence is).
Why: reputation tooling uses LastFreshStart to decide whether the account's reputation metrics are trustworthy yet and how far back they reach; a fabricated fresh-start instant makes every newly created set look as though its metrics were just reset, which is a different operational state from "never reset".
Fix: the configuration-set state and the GetConfigurationSet serializer - leave LastFreshStart unset until a fresh start actually occurs, instead of defaulting it to the creation time.
Traces: sesv2-configuration-set-name-length-limit#task#4.

Related: open issue 20261217T072917Z-sesv2-configuration-set-name-length-refusal-and-getconfigurationset.md describes the same GetConfigurationSet surface, but its replay key covers the case where DeliveryOptions was absent altogether and does NOT cover the current divergence (DeliveryOptions present-but-empty with SharedPoolDeliveryMode missing), so this step replays as an unowned divergence and is filed here.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 415/495 steps passed, 28 divergence clusters; this cluster carries no owning issue.

Fixture sesv2-configuration-set-name-length-limit, step task#4, operation GetConfigurationSet, status 200 expected and 200 actual:
  - $.DeliveryOptions.SharedPoolDeliveryMode: missing (expected 'ACCOUNT', got None) - the emulator returned DeliveryOptions as {}.
  - $.ReputationOptions.LastFreshStart: type_mismatch (expected None, got 1797880169.2921133) - the numeric value is this run's clock and is not itself a requirement; the requirement is that the member is absent.

Smithy reference (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json): DeliveryOptions {TlsPolicy, SendingPoolName, MaxDeliverySeconds @range 300..50400, SharedPoolDeliveryMode}; SharedPoolDeliveryMode enum [GLOBAL, REGIONAL, ACCOUNT] with "If you don't specify a value, the configuration set uses the shared pool delivery mode of your account"; ReputationOptions {ReputationMetricsEnabled @default false, LastFreshStart timestamp = "when the reputation metrics were last given a fresh start"}.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, then replay the simparity-wire-aws-v1 wire corpus; re-replay fixture sesv2-configuration-set-name-length-limit, step task#4.
2. CreateConfigurationSet with a legal ConfigurationSetName and no DeliveryOptions and no ReputationOptions in the request.
3. Call GetConfigurationSet for that name.
4. Cause 1: expect DeliveryOptions to contain SharedPoolDeliveryMode = 'ACCOUNT' (and no TlsPolicy/SendingPoolName/MaxDeliverySeconds); observe an empty DeliveryOptions object with no SharedPoolDeliveryMode.
5. Cause 2: expect ReputationOptions to carry no LastFreshStart member; observe LastFreshStart populated with the set's creation time.
