// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon AppFlow's CONNECTOR REGISTRY: the custom connector an
//! `AWS::AppFlow::Connector` declares. One file of [`super`]'s per-type arms, dispatched to by its
//! `Provisioner`, beside the connector-profile and flow arms of the same service
//! ([`super::appflow_connector_profiles`], [`super::appflow_flows`]).
//!
//! A registered connector is LABELLED: `RegisterConnector` takes a `connectorLabel` whose "name
//! is unique for each ConnectorRegistration in your Amazon Web Services account", and that label
//! is the handle every later call on the registration takes — `DescribeConnector`,
//! `UpdateConnectorRegistration` and `UnregisterConnector` each address one by it, and
//! `CreateConnectorProfile` names it to make a profile an instance of the connector. So the
//! label is the resource's physical id, which is what the type's `Ref` returns, and the
//! registration is made in the owning service under exactly it. The property the declaration
//! states it in is not the conventional `<last segment>Name`, so it is registered with the
//! naming rules ([`super::template::declared_name_property`]).
//!
//! What the type PUBLISHES beyond that label is the ARN Amazon AppFlow minted for the
//! registration, which is read off that service's own answer rather than recomputed here.
//!
//! A registration is finished when its create answers: `RegisterConnector` answers the ARN of a
//! connector that is already registered, and that service reports no provisioning status for one,
//! so the resource needs no readiness wait.

use super::*;

/// The `AWS::<Namespace>::<Resource>` type of an Amazon AppFlow registered CONNECTOR, as the "AWS
/// resource and property types reference" publishes it.
pub(crate) const APPFLOW_CONNECTOR: &str = "AWS::AppFlow::Connector";

/// The operations this module calls, as Amazon AppFlow's own model names them, with the URI each
/// is bound to (`POST` for every one of them).
const REGISTER_CONNECTOR: &str = "RegisterConnector";
const REGISTER_CONNECTOR_URI: &str = "/register-connector";
const UPDATE_CONNECTOR_REGISTRATION: &str = "UpdateConnectorRegistration";
const UPDATE_CONNECTOR_REGISTRATION_URI: &str = "/update-connector-registration";
const UNREGISTER_CONNECTOR: &str = "UnregisterConnector";
const UNREGISTER_CONNECTOR_URI: &str = "/unregister-connector";
const DESCRIBE_CONNECTOR: &str = "DescribeConnector";
const DESCRIBE_CONNECTOR_URI: &str = "/describe-connector";

/// The members a call of that service carries the registration's identity, its ARN and the
/// configuration a read of it reports in, as its own model names them.
const CONNECTOR_LABEL_MEMBER: &str = "connectorLabel";
const CONNECTOR_ARN_MEMBER: &str = "connectorArn";
const CONNECTOR_TYPE_MEMBER: &str = "connectorType";
const CONNECTOR_CONFIGURATION_MEMBER: &str = "connectorConfiguration";

/// The one `ConnectorType` that stands for a connector an account REGISTERED rather than one
/// Amazon AppFlow vends (`smithy_query(query="shape", shape="ConnectorType")` names the whole
/// set), which is the type `DescribeConnector` takes beside the label to read one.
const CONNECTOR_TYPE_CUSTOM: &str = "CustomConnector";

/// The property an `AWS::AppFlow::Connector` states the connector's LABEL in, which is neither
/// the type's last segment plus `Name` nor plain `Name` — so the naming rules read it through
/// [`super::template::declared_name_property`], which this is registered with.
pub(crate) const CONNECTOR_LABEL_PROPERTY: &str = "ConnectorLabel";

/// The TEXT properties of [`APPFLOW_CONNECTOR`] this arm carries onto `RegisterConnector`, with
/// the member each travels as — the type's property names being its members' own, spelled with an
/// upper-case initial.
const CONNECTOR_TEXT_MEMBERS: &[(&str, &str)] = &[
    ("ConnectorProvisioningType", "connectorProvisioningType"),
    ("Description", "description"),
];

/// The TEXT members `UpdateConnectorRegistration` takes of those: that call carries a new
/// description beside the provisioning configuration, addressed by the label the connector was
/// registered under (`smithy_query(query="operation",
/// operation="UpdateConnectorRegistration")`). The provisioning TYPE is a member of the register
/// alone, which is why a declaration restating it replaces the resource
/// ([`super::template::replacement_properties`]) instead of reaching the update.
const CONNECTOR_UPDATABLE_TEXT_MEMBERS: &[(&str, &str)] = &[("Description", "description")];

/// The property that carries the connector's provisioning CONFIGURATION, and the member it
/// travels as: the document naming the Lambda the connector is deployed as
/// (`smithy_query(query="shape", shape="ConnectorProvisioningConfig")`: one `lambda` member,
/// whose `lambdaArn` is the "Lambda ARN of the connector being registered"). Every key of it is a
/// member name spelled with an upper-case initial, so the usual re-casing serves it
/// ([`camel_cased`]).
const CONNECTOR_PROVISIONING_CONFIG_PROPERTY: &str = "ConnectorProvisioningConfig";
const CONNECTOR_PROVISIONING_CONFIG_MEMBER: &str = "connectorProvisioningConfig";

/// Every property of the type this arm carries, so a declaration stating one outside the set is
/// REFUSED rather than reported as created without it ([`refuse_unmapped_properties`]).
///
/// The type publishes no `Tags` property at all — Amazon AppFlow holds a resource's tags through
/// its own `TagResource` and `RegisterConnector` takes none — so no tags are propagated to a
/// connector a stack registers.
const CONNECTOR_MAPPED_PROPERTIES: &[&str] = &[
    CONNECTOR_LABEL_PROPERTY,
    CONNECTOR_PROVISIONING_CONFIG_PROPERTY,
    "ConnectorProvisioningType",
    "Description",
];

/// The attribute NAMES an [`APPFLOW_CONNECTOR`] publishes — what the stand-in table reads
/// ([`super::template::published_attribute_names`]).
///
/// Source: the type's own "Return values" section — the ARN Amazon AppFlow minted for the
/// registration, which that service produces, so it is a STAND-IN until
/// [`create_appflow_connector`] has reported what that service really answered.
pub(crate) const CONNECTOR_ATTRIBUTE_NAMES: &[&str] = &[CONNECTOR_ARN_ATTRIBUTE];

/// The attribute of [`CONNECTOR_ATTRIBUTE_NAMES`] that carries that ARN, and the resource path a
/// registered connector's ARN carries before its label — the form that service itself mints
/// (`connector_arn` in its own state module) and the one `connectorArn`'s pattern
/// `^arn:aws:.*:.*:[0-9]+:` admits. Amazon AppFlow's own ARN namespace is the one the FLOW arms
/// already name ([`super::appflow_flows::APPFLOW_ARN_NAMESPACE`]).
pub(crate) const CONNECTOR_ARN_ATTRIBUTE: &str = "ConnectorArn";
pub(crate) const CONNECTOR_ARN_PATH: &str = "connector";

/// The scalar properties a read of the registration reports back under the names the type
/// declares, for drift detection: the label it is held under, how it is provisioned and the
/// description the registration carried. A property that is a STRUCTURE on the wire (the
/// provisioning configuration) is left out, which is the position every arm whose property is
/// not a scalar is in.
const CONNECTOR_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    (CONNECTOR_LABEL_PROPERTY, CONNECTOR_LABEL_MEMBER),
    ("ConnectorProvisioningType", "connectorProvisioningType"),
    ("Description", "connectorDescription"),
];

/// What `Ref` returns for the connector an [`APPFLOW_CONNECTOR`] declares, and what `Fn::GetAtt`
/// reads off it — this type's row of the return-value table
/// ([`super::template::return_values`]), carried HERE beside the arms that provision the
/// resource so the one spelling of the connector's ARN serves both.
///
/// "Ref returns the connector label", which is the handle every call of that service on a
/// registration takes, so the physical id is that label; `Fn::GetAtt ConnectorArn` reads the ARN
/// Amazon AppFlow minted for it. That ARN is `connector/<label>` under that service's own ARN
/// namespace — the same ARN it mints (`connector_arn` in its own state module), since both are
/// built from the one account id this emulator mints and the connector's label — and
/// [`super::provisioning`] re-points it at what that service really answered
/// ([`create_appflow_connector`]).
pub(crate) fn row(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    attributes.insert(
        CONNECTOR_ARN_ATTRIBUTE.to_string(),
        ::emulator_server::emulator_arn(
            APPFLOW_ARN_NAMESPACE,
            region,
            &format!("{CONNECTOR_ARN_PATH}/{name}"),
        ),
    );
    (name.to_string(), attributes)
}

/// Register the custom connector an `AWS::AppFlow::Connector` declares, in Amazon AppFlow itself
/// — so a client that deployed the stack reads it back through that service's own
/// `DescribeConnector` under the label the stack published, and can define a connector profile
/// over it rather than getting a `ResourceNotFoundException` for a connector nothing registered.
///
/// The declared properties ARE `RegisterConnector`'s members, each spelled with the initial its
/// own member takes ([`CONNECTOR_TEXT_MEMBERS`], [`push_provisioning_config`]), with the label the
/// naming rules settled pushed as `connectorLabel` — this resource's physical id, which is what
/// the type's `Ref` returns.
///
/// What the resource PUBLISHES is read off that call's own answer: the ARN AppFlow minted for the
/// registration.
pub(super) async fn create_appflow_connector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, CONNECTOR_MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, CONNECTOR_TEXT_MEMBERS, &mut request);
    push_provisioning_config(&properties, &mut request)?;
    request.insert(
        CONNECTOR_LABEL_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = call_appflow(
        ctx,
        region,
        REGISTER_CONNECTOR,
        REGISTER_CONNECTOR_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::attributes(reported_connector_attributes(Some(
        &answered,
    ))))
}

/// Apply a CHANGED declaration of the type to the connector the stack already registered, through
/// `UpdateConnectorRegistration` — the one call that re-points a registration that exists.
///
/// It "updates the connector with … the latest version of the AWS Lambda function that's assigned
/// to the connector [or] a new AWS Lambda function that you specify", with a new description,
/// addressed by the label the connector was registered under; the provisioning TYPE is fixed when
/// the registration is made, so a declaration restating it replaces the resource rather than
/// reaching here. The label itself identifies the registration, so the ARN the type publishes is
/// unchanged by this call.
pub(super) async fn update_appflow_connector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, CONNECTOR_MAPPED_PROPERTIES)?;
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, CONNECTOR_UPDATABLE_TEXT_MEMBERS, &mut request);
    push_provisioning_config(&properties, &mut request)?;
    request.insert(
        CONNECTOR_LABEL_MEMBER.to_string(),
        Value::String(resource.physical_resource_id.clone()),
    );
    let answered = call_appflow(
        ctx,
        region,
        UPDATE_CONNECTOR_REGISTRATION,
        UPDATE_CONNECTOR_REGISTRATION_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::attributes(reported_connector_attributes(Some(
        &answered,
    ))))
}

/// Unregister the connector a stack registered, by the label it was registered under — this
/// resource's physical id. One Amazon AppFlow no longer holds
/// ([`super::appflow_connector_profiles::APPFLOW_NOT_FOUND`], judged on the CODE) is already in
/// the state the delete asks for.
///
/// `forceDelete` is not sent: it "[i]ndicates whether Amazon AppFlow should unregister the
/// connector, even if it is currently in use in one or more connector profiles", and a profile
/// that is an instance of the connector is a resource that DEPENDS on it, which CloudFormation
/// tears down first — so the unforced unregister is the one this stack asks for, and a connector
/// some other stack's profile still uses is refused rather than silently breaking that profile.
pub(super) async fn delete_appflow_connector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_appflow(
        ctx,
        region,
        UNREGISTER_CONNECTOR,
        UNREGISTER_CONNECTOR_URI,
        Some(&serde_json::json!({
            CONNECTOR_LABEL_MEMBER: physical_resource_id,
        })),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == APPFLOW_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The registration's configuration as Amazon AppFlow reports it, for drift detection: that
/// service's own read of the connector, by the label the stack published. One it no longer holds
/// was unregistered.
pub(super) async fn describe_appflow_connector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(read_connector(ctx, region, physical_resource_id)
        .await?
        .map(|connector| reported_as_properties(&connector, CONNECTOR_REPORTED_PROPERTIES)))
}

/// The registration record that service holds under `connector_label`, or `None` when it holds
/// none (`ResourceNotFoundException`, judged on the CODE and never on a message, which carries
/// the request's own label).
///
/// `DescribeConnector` takes the connector TYPE beside the label and answers the configuration
/// under `connectorConfiguration`, so the record is read out of that member: the type is the one
/// that stands for a connector an account registered ([`CONNECTOR_TYPE_CUSTOM`]), a label
/// identifying no connector AppFlow vends.
async fn read_connector(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    connector_label: &str,
) -> Result<Option<Value>, Refusal> {
    match call_appflow(
        ctx,
        region,
        DESCRIBE_CONNECTOR,
        DESCRIBE_CONNECTOR_URI,
        Some(&serde_json::json!({
            CONNECTOR_TYPE_MEMBER: CONNECTOR_TYPE_CUSTOM,
            CONNECTOR_LABEL_MEMBER: connector_label,
        })),
    )
    .await
    {
        Ok(answered) => Ok(answered.get(CONNECTOR_CONFIGURATION_MEMBER).cloned()),
        Err(refusal) if refusal.code == APPFLOW_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes one answer about the registration gives the resource: the ARN that service
/// minted, under every spelling the uniform convention answers a resource's ARN under
/// ([`super::template::arn_attributes`]) — the type's published `ConnectorArn` among them — so
/// none is left holding the stand-in the naming rules computed. An answer carrying no ARN gives
/// none, so the resource keeps what those rules computed.
fn reported_connector_attributes(answered: Option<&Value>) -> BTreeMap<String, String> {
    answered
        .and_then(|answered| reported_text(answered, CONNECTOR_ARN_MEMBER))
        .map(|arn| {
            template::arn_attributes(APPFLOW_CONNECTOR, &arn)
                .into_iter()
                .collect()
        })
        .unwrap_or_default()
}

/// Put the declared `ConnectorProvisioningConfig` onto `request` as the member the register and
/// the update both take, when the declaration states one.
fn push_provisioning_config(
    properties: &Map<String, Value>,
    request: &mut Map<String, Value>,
) -> Result<(), Refusal> {
    if let Some(declared) = properties.get(CONNECTOR_PROVISIONING_CONFIG_PROPERTY) {
        request.insert(
            CONNECTOR_PROVISIONING_CONFIG_MEMBER.to_string(),
            camel_cased(declared, 0)?,
        );
    }
    Ok(())
}

/// Call one Amazon AppFlow operation in process, on the REST-JSON wire that service publishes —
/// the one call the connector-profile arms of the same service make
/// ([`super::appflow_connector_profiles::APPFLOW_SIGNING_NAME`]).
async fn call_appflow(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        APPFLOW_SIGNING_NAME,
        region,
        operation,
        "POST",
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published attribute NAMES of the type are exactly the attributes a read of that
    /// service's answer fills, in the SORTED order a resource's own attribute map holds them in.
    ///
    /// The two halves are read by different callers — the names by the stand-in table, the ARN by
    /// the arms here — so a name missing from one half or invented in the other would make what a
    /// stack publishes for a resource disagree with what the type publishes.
    #[test]
    fn the_published_name_is_the_arn_the_owning_service_answers() {
        let answered = serde_json::json!({
            CONNECTOR_ARN_MEMBER: "arn:aws:appflow:us-east-1:000000000000:connector/AcmeCrm",
        });
        let reported = reported_connector_attributes(Some(&answered));
        for attribute in CONNECTOR_ATTRIBUTE_NAMES {
            assert_eq!(
                reported.get(*attribute).map(String::as_str),
                Some("arn:aws:appflow:us-east-1:000000000000:connector/AcmeCrm"),
                "case {APPFLOW_CONNECTOR:?}: expected {attribute:?} to carry the ARN that \
                 service answered, got {reported:?}"
            );
        }
        assert!(
            reported_connector_attributes(None).is_empty(),
            "case \"no answer\": expected no attribute at all, got {:?}",
            reported_connector_attributes(None)
        );
    }

    /// The declared provisioning configuration reaches the owning API with every key in the
    /// spelling that key takes on the wire: each of them is a member name, so each is
    /// lower-initialled, however deeply it is nested.
    #[test]
    fn the_provisioning_configuration_is_re_cased_onto_the_members() {
        let mut properties = Map::new();
        properties.insert(
            CONNECTOR_PROVISIONING_CONFIG_PROPERTY.to_string(),
            serde_json::json!({
                "Lambda": { "LambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:acme" },
            }),
        );
        let mut request = Map::new();
        push_provisioning_config(&properties, &mut request)
            .expect("the declared configuration is shallow enough to convert");
        assert_eq!(
            request.get(CONNECTOR_PROVISIONING_CONFIG_MEMBER),
            Some(&serde_json::json!({
                "lambda": { "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:acme" },
            })),
            "case {APPFLOW_CONNECTOR:?}: expected the request member, got {request:?}"
        );
        // A declaration stating none sends none, rather than an empty document the register
        // would read as a connector deployed as nothing.
        let mut absent = Map::new();
        push_provisioning_config(&Map::new(), &mut absent)
            .expect("an empty declaration converts");
        assert!(
            absent.is_empty(),
            "case \"no configuration declared\": expected no member, got {absent:?}"
        );
    }
}
