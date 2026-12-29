Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#15
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.APPLICATION_KEY.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.Description
Issue-Related: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c99412f512dbfbc32571deb4535b2fc44da89afc

# Glue DescribeConnectionType set N shared SecretArn ENTITY_NAME and API_VERSION property metadata is generic

> _Note: this issue was identified against the code base at commit `c99412f512dbfbc32571deb4535b2fc44da89afc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Two connection types whose only divergence is in the properties Glue shares across connectors - SecretArn, ConnectionOptions.ENTITY_NAME, ConnectionOptions.API_VERSION, ConnectionProperties.ROLE_ARN and PhysicalConnectionRequirements - plus the connector's own CustomAuthenticationProperties descriptions. Smithy: DescribeConnectionType binds ConnectionOptions, ConnectionProperties and PhysicalConnectionRequirements to PropertiesMap and AuthenticationConfiguration to AuthConfiguration; the content of each Property (Description, DisplayName, Order, Required, PropertyType, Validations) is recorded behavior only. 2 causes, both on 200 responses.

Cause 1 of 2 (fixture glue-catalog-describe-connection-type-01, step task#15): AWS - AuthenticationConfiguration.SecretArn.DisplayName is 'AWS Secret', SecretArn.Required is false and SecretArn.Validations[0].Description is 'Entry must be in IAM ARN format.'; AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description is 'CUSTOM Authentication' (uppercase token, not title case); the connector's CustomAuthenticationProperties API_KEY and APPLICATION_KEY carry its own sentences ("Your <Connector> instance's API key." / "Your <Connector> instance's application key."); ConnectionOptions.API_VERSION.AllowedValues carry a per-version Description naming the version and the entity it serves and DataOperationScopes includes both READ and WRITE; ConnectionOptions.ENTITY_NAME.Description is 'Select your <Connector> entity.', its Validations[0].Description is 'Entity name must be a valid <Connector> entity.' and its Patterns[0] is the connector's own entity regex; ConnectionProperties.ROLE_ARN carries Order, Required and its IAM-role Validations, and PhysicalConnectionRequirements.{AvailabilityZone,SecurityGroupIdList,SubnetId} carry per-member Description, DisplayName and DataType. Emulator - serves SecretArn.DisplayName 'AWS Secret Manager ARN' with Required true and 'Entry must be in SecretsManager ARN format', title-cases the authentication-type description to 'Custom Authentication', rewrites the two credential descriptions to 'Your <Connector> API key.' / 'Your <Connector> application key.', serves undescribed API_VERSION values with only READ in DataOperationScopes, replaces ENTITY_NAME.Description with 'Select your datastore entity', its validation description with 'Entry must be in entity name format' and its pattern with the generic '^[A-Za-z0-9_][A-Za-z0-9_./-]*$', omits ROLE_ARN.Order and misreports ROLE_ARN.Required and its pattern, and serves one generic form for all three PhysicalConnectionRequirements members. Why - a client validating user input against this catalog accepts entity names the connector rejects and rejects secret ARNs AWS accepts, and it marks the secret mandatory when AWS does not. Fix - the DescribeConnectionType handler's shared property table (SecretArn / ENTITY_NAME / API_VERSION / ROLE_ARN / PhysicalConnectionRequirements) plus this connector's credential descriptions.

Cause 2 of 2 (fixture glue-catalog-describe-connection-type-01, step task#27): AWS - ConnectionOptions.API_VERSION carries AllowedValues (one described entry per supported version), DataOperationScopes ['READ'], a DefaultValue and Required true; ENTITY_NAME.Description is 'Select your <Connector> entity.', its Validations[0].Description is 'Entity must be a valid <Connector> entity.' and its Patterns[0] is the connector's closed alternation of entity names; the CUSTOM parameters apiKey and apiSecretKey keep their literal names as DisplayName and carry the connector's instructional Descriptions ("Please provide 'token' as value." and 'Please provide your <Connector> API key as value.'); ConnectionProperties.ROLE_ARN carries its own Description, DisplayName, DocumentationUrl, Order and Required. Emulator - omits API_VERSION.AllowedValues, DataOperationScopes and DefaultValue and reports Required false with the generic "The version of the data source's API the entity is read through.", replaces ENTITY_NAME's description, validation description and pattern with the generic forms, retitles the credentials to 'Api Key' / 'Api Secret Key' with descriptions that restate the field name instead of the instruction, and serves generic ROLE_ARN and PhysicalConnectionRequirements metadata. Why - API_VERSION is a required selection AWS pre-populates; served as optional and empty, a client creates a connection with no version pinned. Fix - as cause 1, plus this connector's credential descriptions.

Related open issue that does NOT own these steps: 20261225T063257Z-glue-describeconnectiontype-answers-more-connectors-from-a-generic.md describes the same class for other connectors.

## Evidence
Both steps: expected_status 200, actual_status 200, verdict mismatch; divergence is in the response body.

Cause 1 (glue-catalog-describe-connection-type-01#task#15):
  $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].Description: expected 'CUSTOM Authentication', got 'Custom Authentication'
  $.AuthenticationConfiguration.SecretArn.DisplayName: expected 'AWS Secret', got 'AWS Secret Manager ARN'
  $.AuthenticationConfiguration.SecretArn.Required: expected False, got True
  $.AuthenticationConfiguration.SecretArn.Validations[0].Description: expected 'Entry must be in IAM ARN format.', got 'Entry must be in SecretsManager ARN format'
  $.AuthenticationConfiguration.CustomAuthenticationProperties.API_KEY.Description: expected "Your <Connector> instance's API key.", got 'Your <Connector> API key.'
  $.AuthenticationConfiguration.CustomAuthenticationProperties.APPLICATION_KEY.Description: expected "Your <Connector> instance's application key.", got 'Your <Connector> application key.'
  $.ConnectionOptions.API_VERSION.AllowedValues[0].Description: expected the per-version sentence naming the version and entity, got the emulator's 'The v1 release of the <Connector> API.'
  $.ConnectionOptions.API_VERSION.DataOperationScopes[1]: expected 'WRITE', got None
  $.ConnectionOptions.ENTITY_NAME.Description: expected 'Select your <Connector> entity.', got 'Select your datastore entity'
  $.ConnectionOptions.ENTITY_NAME.Validations[0].Description: expected 'Entity name must be a valid <Connector> entity.', got 'Entry must be in entity name format'
  $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0]: expected the connector's entity regex, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'
  $.ConnectionProperties.ROLE_ARN.Order: expected 2, got None; .Required and .Validations[0].{Description,Patterns[0]}: diverge
  $.ConnectionProperties.INSTANCE_URL: missing
  $.PhysicalConnectionRequirements.{AvailabilityZone,SecurityGroupIdList,SubnetId}.{Description,DisplayName,DataType}: diverge

Cause 2 (glue-catalog-describe-connection-type-01#task#27):
  $.ConnectionOptions.API_VERSION.AllowedValues: expected one described entry per supported version, got None
  $.ConnectionOptions.API_VERSION.DataOperationScopes: expected ['READ'], got None
  $.ConnectionOptions.API_VERSION.DefaultValue: expected the connector's default version, got None
  $.ConnectionOptions.API_VERSION.Description: expected 'Select the <Connector> API version.', got "The version of the data source's API the entity is read through."
  $.ConnectionOptions.API_VERSION.Required: expected True, got False
  $.ConnectionOptions.ENTITY_NAME.Validations[0].Patterns[0]: expected the connector's closed alternation of entity names, got '^[A-Za-z0-9_][A-Za-z0-9_./-]*$'
  $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.DisplayName: expected 'apiKey', got 'Api Key'
  $.AuthenticationConfiguration.CustomAuthenticationProperties.apiKey.Description: expected "Please provide 'token' as value.", got 'Your <Connector> API key.'
  $.AuthenticationConfiguration.CustomAuthenticationProperties.apiSecretKey.DisplayName: expected 'apiSecretKey', got 'Api Secret Key'

The fixed text ('AWS Secret', 'Entry must be in IAM ARN format.', 'CUSTOM Authentication', 'Select your <Connector> entity.', "Please provide 'token' as value.") is AWS's wording and is a requirement; the connector name, version list and entity regex are per-connector catalog data keyed by the ConnectionType in the request.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture glue-catalog-describe-connection-type-01 step task#15 and step task#27 - each issues DescribeConnectionType for one SaaS connection type and compares the 200 body field by field.
3. Observe the SecretArn / ENTITY_NAME / API_VERSION / ROLE_ARN / PhysicalConnectionRequirements mismatches listed under Evidence.
