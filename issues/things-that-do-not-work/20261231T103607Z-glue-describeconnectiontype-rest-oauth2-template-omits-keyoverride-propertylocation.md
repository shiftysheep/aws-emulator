Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-02
Issue-Step: task#24
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-02 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Prompt.Description
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-rest-connectors-omit-restconfiguration-and-rewrite.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-omits-athenaconnectionproperties-pythonconnectionproperties-and-per-region.md
Issue-Related: 20261231T103607Z-glue-describeconnectiontype-iceberg-jdbc-and-athena-connection-metadata.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: d182550306fa0a57e21684f155ba4e69e494b348

# glue DescribeConnectionType REST OAuth2 template omits KeyOverride PropertyLocation and ContentType

> _Note: this issue was identified against the code base at commit `d182550306fa0a57e21684f155ba4e69e494b348`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For the OAuth2-authenticated REST connectors, DescribeConnectionType answers 200 but replaces the connector's OAuth2 token-exchange descriptor with a generic OAuth2 block: the wire-level members that tell a client HOW to perform the token exchange (KeyOverride, PropertyLocation, ContentType, RequestMethod, RedirectUri, CLIENT_ID/CLIENT_SECRET) are dropped, and RestConfiguration is omitted. Five connectors are affected; each is a separate catalog entry and therefore a separate cause. Smithy (services/service-com-amazonaws-glue-awsglue): DescribeConnectionTypeResponse.AuthenticationConfiguration targets AuthConfiguration and RestConfiguration is a modelled member of the response, so the members below are modelled output; their per-connector VALUES are recorded behavior only. Status is 200 in both AWS and the emulator; the divergence is in the body. Related open issues 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md and 20261228T112612Z-glue-describeconnectiontype-set-n-rest-connectors-omit-connector.md cover the same class of defect for OTHER fixture steps and do not own any of the five steps below.

Cause 1 of 5 (fixture -02 connector at step task#24):
AWS: recorded behavior only. OAuth2Properties.AuthorizationCodeUrl has Description 'AuthorizationCodeUrl for getting auth code.', DisplayName 'AuthorizationCodeUrl', PropertyType 'READ_ONLY', Required true and a Validations[0] REGEX entry 'Entry must be in valid url format'; AuthorizationCode has DisplayName 'AuthorizationCode', KeyOverride 'code' and PropertyLocation 'BODY'; CLIENT_ID and CLIENT_SECRET are present (KeyOverride 'client_id'/'client_secret', PropertyLocation 'BODY', PropertyType 'SECRET'); ContentType ('URL_ENCODED') and RequestMethod ('POST') are present; ACCESS_TOKEN and REFRESH_TOKEN carry KeyOverride/PropertyLocation; RedirectUri carries Description/DisplayName/KeyOverride/PropertyLocation/Validations; and RestConfiguration is returned.
Emulator: serves the generic authorization-code wording ("The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant.", DisplayName 'Authorization Code URL', PropertyType 'USER_INPUT', Required false, no Validations), drops AuthorizationCode.KeyOverride and PropertyLocation, drops CLIENT_ID, CLIENT_SECRET, ContentType and RequestMethod entirely, drops the KeyOverride/PropertyLocation on ACCESS_TOKEN/REFRESH_TOKEN/RedirectUri, and omits RestConfiguration.
Why: a client building the token request from this descriptor posts the wrong parameter names in the wrong place (query vs body) and has no entity configuration at all, so the OAuth2 exchange and every entity read fail.
Fix: the DescribeConnectionType handler's connection-type catalog data for this REST connector (OAuth2Properties and RestConfiguration).
Traces: glue-catalog-describe-connection-type-02#task#24.

Cause 2 of 5 (fixture -04 connector at step task#17):
AWS: recorded behavior only. Same OAuth2 token-exchange descriptor as cause 1 — AuthorizationCodeUrl.Description 'AuthorizationCodeUrl for getting auth code.', DisplayName 'AuthorizationCodeUrl', Required true, Validations[0].Patterns[0] the strict https URL regex; AuthorizationCode.KeyOverride 'code' / PropertyLocation 'BODY'; CLIENT_SECRET with DisplayName 'ClientSecret', KeyOverride 'client_secret', PropertyLocation 'BODY'; CLIENT_ID, ContentType, RequestMethod present; Scope carries DefaultValue and KeyOverride; ConnectionProperties.tenantId carries KeyOverride; RestConfiguration returned.
Emulator: generic authorization-code wording, DisplayName 'Authorization Code URL', PropertyType 'USER_INPUT', Required false, and the loose pattern '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$' instead of AWS's; CLIENT_ID/CLIENT_SECRET/ContentType/RequestMethod and the KeyOverride/PropertyLocation members absent; RestConfiguration absent.
Why: as cause 1 — plus the loose URL regex accepts http:// endpoints AWS rejects.
Fix: the same handler's catalog data for this connector.
Traces: glue-catalog-describe-connection-type-04#task#17.

Cause 3 of 5 (fixture -04 connector at step task#18):
AWS: recorded behavior only. As cause 2, and additionally AuthorizationCodeUrl.AllowedValues and TokenUrl.AllowedValues enumerate the connector's regional endpoints, Prompt carries KeyOverride/PropertyLocation/Description, and ConnectionProperties.URL carries AllowedValues with Required true.
Emulator: the generic OAuth2 block (no AllowedValues, no Prompt wire members, Required false), the loose URL regex, and no RestConfiguration.
Why: the client cannot select the connector's regional endpoint and sends an incorrectly shaped token request.
Fix: the same handler's catalog data for this connector.
Traces: glue-catalog-describe-connection-type-04#task#18.

Cause 4 of 5 (fixture -04 connector at step task#19):
AWS: recorded behavior only. As cause 3, with Scope.DefaultValue/Description/KeyOverride and the regional AllowedValues on AuthorizationCodeUrl/TokenUrl/URL as recorded.
Emulator: same generic substitution — AuthorizationCodeUrl described generically with PropertyType 'USER_INPUT' and Required false, the KeyOverride/PropertyLocation/ContentType/RequestMethod members missing, Scope wire members missing, RestConfiguration missing.
Why: as cause 3.
Fix: the same handler's catalog data for this connector.
Traces: glue-catalog-describe-connection-type-04#task#19.

Cause 5 of 5 (fixture -04 connector at step task#20):
AWS: recorded behavior only. As cause 4, and additionally ConnectionProperties.organization_id carries KeyOverride and PropertyLocation.
Emulator: the generic OAuth2 block again, organization_id without KeyOverride/PropertyLocation, and no RestConfiguration.
Why: as cause 4; the organization identifier is not placed on the wire where AWS places it.
Fix: the same handler's catalog data for this connector.
Traces: glue-catalog-describe-connection-type-04#task#20.

## Evidence
Replay of trace set simparity-wire-aws-v1: 5 DescribeConnectionType clusters, verdict mismatch, expected_status 200 / actual_status 200. Representative: fixture glue-catalog-describe-connection-type-02 step task#24 — $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description expected 'AuthorizationCodeUrl for getting auth code.', got "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant."; .DisplayName expected 'AuthorizationCodeUrl', got 'Authorization Code URL'; .PropertyType expected 'READ_ONLY', got 'USER_INPUT'; .Required expected True, got False; .Validations[0] expected the REGEX entry 'Entry must be in valid url format', got None; $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCode.KeyOverride expected 'code', got None; .PropertyLocation expected 'BODY', got None; $.AuthenticationConfiguration.OAuth2Properties.CLIENT_SECRET expected the client_secret property map, got None; ContentType, RequestMethod, CLIENT_ID likewise missing; $.RestConfiguration missing. The same key set recurs in glue-catalog-describe-connection-type-04 steps task#17, task#18, task#19 and task#20, where AuthorizationCodeUrl.Validations[0].Patterns[0] is additionally replaced by '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-02 step task#24 and diff the JSON body against the recording: AuthenticationConfiguration.OAuth2Properties loses KeyOverride/PropertyLocation/ContentType/RequestMethod/CLIENT_ID/CLIENT_SECRET and RestConfiguration is absent.
3. Repeat for glue-catalog-describe-connection-type-04 steps task#17, task#18, task#19 and task#20.
4. All five answer 200 with the generic OAuth2 template body.
