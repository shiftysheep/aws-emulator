// SPDX-License-Identifier: CC0-1.0

//! `AWS::WorkSpaces::ConnectionAlias` and `AWS::WorkSpaces::WorkspaceIpGroup`: the connection
//! alias a stack declares for cross-Region redirection, and the IP access control group it
//! declares to bound where a user may reach a WorkSpace from — each created in Amazon
//! WorkSpaces itself.
//!
//! This is the per-type half of provisioning for two resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives in
//! its own module beside [`super::identitystore_resources`] for the reason that module records
//! — the catalogue file is far past the length a change to this repository may touch — and is
//! reached through the same seam ([`super::Owner`]).
//!
//! ## Why the resources are really created
//!
//! Both are addressed by an identifier Amazon WorkSpaces MINTS, and by nothing else:
//! `CreateConnectionAlias` answers the `AliasId` it drew (`^wsca-[0-9a-z]{8,63}$`) and
//! `CreateIpGroup` the `GroupId` it drew (`^wsipg-[0-9a-z]{8,63}$`). Neither type declares a
//! value that service would resolve to one — an alias declares only the connection string it
//! redirects, and a group's `GroupName` is what the group is CALLED — so a stack that reported
//! either created while nothing created it publishes a handle no call of that service admits:
//! `DescribeConnectionAliases` and `DescribeIpGroups` report nothing for it,
//! `AssociateConnectionAlias` and `AssociateIpGroups` cannot bind it, `UpdateRulesOfIpGroup`
//! has no group to write, and the stack's own deletion has nothing to delete. Creating them
//! where they belong is also what makes the refusals this family answers the owning service's
//! own: a connection string that account already holds an alias under, and a rule that is no
//! address range.
//!
//! ## The properties
//!
//! `AWS::WorkSpaces::ConnectionAlias` declares the `ConnectionString` the alias redirects —
//! `CreateConnectionAlias`'s own required member under the same name — and the standard
//! CloudFormation `Tags` list, which that call takes as its own `Tags` member.
//!
//! `AWS::WorkSpaces::WorkspaceIpGroup` declares the `GroupName`, the `GroupDesc` and the
//! `UserRules` `CreateIpGroup` takes under those same names, and the `Tags` list it takes as its
//! own member. A rule INSIDE that list is the one place the two sides differ, and they differ by
//! the one rule this layer already has for it ([`super::lower_camel`]): a CloudFormation resource
//! type spells the API members of the resource it wraps with their initial UPPER-cased, so a
//! declared rule's `IpRule` and `RuleDesc` are the `ipRule` and `ruleDesc` of that model's own
//! `IpRuleItem` (`smithy_query(query="shape",shape="IpRuleItem")`), re-cased member by member
//! ([`api_rules`]) rather than through a translation table.
//!
//! A declared property these arms do not apply is REFUSED rather than dropped
//! ([`refuse_unapplied_properties`]): a resource reported created with less than its
//! declaration asked for is the shallow success they exist to avoid.
//!
//! ## What a changed declaration applies
//!
//! `UpdateRulesOfIpGroup` is the one call Amazon WorkSpaces publishes that changes a resource
//! of either type: it "replaces the current rules of the specified IP access control group with
//! the specified rules", so a declaration restating `UserRules` is applied to the group the
//! stack has. Everything else is fixed when the resource is made — that service publishes no
//! call that renames a group, re-describes one or re-points an alias — so a declaration
//! restating one of those properties replaces the resource
//! ([`crate::state::template::replacement_properties`]).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{
    is_reserved_tag_key, key_value_tag_list, lower_camel, Created, Readiness, Refusal, Removal,
};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state
/// because more than one module answers about them: the identity in force is the one Amazon
/// WorkSpaces minted, the return-value catalogue publishes each type's attributes, and the
/// replacement rules name the properties a resource of one cannot take anew.
pub(in crate::state) const WORKSPACES_CONNECTION_ALIAS: &str = "AWS::WorkSpaces::ConnectionAlias";
/// See [`WORKSPACES_CONNECTION_ALIAS`].
pub(in crate::state) const WORKSPACES_IP_GROUP: &str = "AWS::WorkSpaces::WorkspaceIpGroup";

/// Amazon WorkSpaces' signing name, which is what routes an in-process call to its own
/// handlers, and the service shape an awsJson `X-Amz-Target` names an operation under (that
/// model's `sigv4Name: workspaces` and service shape `WorkspacesService`,
/// `smithy_query(query="service_info")`). It speaks `awsJson1_1`.
const WORKSPACES_SIGNING_NAME: &str = "workspaces";
const WORKSPACES_TARGET_PREFIX: &str = "WorkspacesService";

/// The operations this module calls, as that API's own model names them.
const CREATE_CONNECTION_ALIAS: &str = "CreateConnectionAlias";
const DELETE_CONNECTION_ALIAS: &str = "DeleteConnectionAlias";
const DESCRIBE_CONNECTION_ALIASES: &str = "DescribeConnectionAliases";
const CREATE_IP_GROUP: &str = "CreateIpGroup";
const UPDATE_RULES_OF_IP_GROUP: &str = "UpdateRulesOfIpGroup";
const DELETE_IP_GROUP: &str = "DeleteIpGroup";
const DESCRIBE_IP_GROUPS: &str = "DescribeIpGroups";
const CREATE_TAGS: &str = "CreateTags";
const DELETE_TAGS: &str = "DeleteTags";
const DESCRIBE_TAGS: &str = "DescribeTags";

/// The `Fn::GetAtt` attributes an [`WORKSPACES_CONNECTION_ALIAS`] publishes: the identifier
/// Amazon WorkSpaces minted for the alias, and the state it reports the alias in. (Its
/// `Associations` are a LIST of structures, which the string-valued attribute map does not
/// carry.)
pub(in crate::state) const ALIAS_ID_ATTRIBUTE: &str = "AliasId";
/// See [`ALIAS_ID_ATTRIBUTE`].
pub(in crate::state) const CONNECTION_ALIAS_STATE_ATTRIBUTE: &str = "ConnectionAliasState";
/// See [`ALIAS_ID_ATTRIBUTE`]; the roster in the order a resource's attribute map reports it.
pub(in crate::state) const WORKSPACES_CONNECTION_ALIAS_ATTRIBUTES: &[&str] =
    &[ALIAS_ID_ATTRIBUTE, CONNECTION_ALIAS_STATE_ATTRIBUTE];

/// The `Fn::GetAtt` attributes an [`WORKSPACES_IP_GROUP`] publishes: the ARN of the group, which
/// is also what the type's `Ref` returns and so the resource's physical id, and the `GroupId`
/// `CreateIpGroup` answers — the handle every later call of that API on the group takes.
pub(in crate::state) const IP_GROUP_ARN_ATTRIBUTE: &str = "Arn";
/// See [`IP_GROUP_ARN_ATTRIBUTE`].
pub(in crate::state) const IP_GROUP_ID_ATTRIBUTE: &str = "GroupId";
/// See [`IP_GROUP_ARN_ATTRIBUTE`]; the roster in the order a resource's attribute map reports it.
pub(in crate::state) const WORKSPACES_IP_GROUP_ATTRIBUTES: &[&str] =
    &[IP_GROUP_ARN_ATTRIBUTE, IP_GROUP_ID_ATTRIBUTE];

/// The ARN namespace Amazon WorkSpaces builds a resource's ARN under (that model's
/// `awsService.arnNamespace`, `smithy_query(query="service_info")`), and the resource path an IP
/// ACCESS CONTROL GROUP's ARN carries: `arn:<partition>:workspaces:<region>:<account>:
/// workspaceipgroup/<group id>`, the form that service's own authorization reference publishes
/// for the type.
const WORKSPACES_ARN_NAMESPACE: &str = "workspaces";
const IP_GROUP_ARN_PATH: &str = "workspaceipgroup";

/// The ARN of the IP access control group `group_id` in `region`.
///
/// Built here, beside the arms that provision the type, so the stand-in the naming rules compute
/// and the ARN a create really reports are the same shape.
pub(in crate::state) fn ip_group_arn(region: &str, group_id: &str) -> String {
    ::emulator_server::emulator_arn(
        WORKSPACES_ARN_NAMESPACE,
        region,
        &format!("{IP_GROUP_ARN_PATH}/{group_id}"),
    )
}

/// The group id inside such an ARN, which is what every call of that API on the group takes.
fn group_id_in(arn: &str) -> Option<&str> {
    arn.rsplit_once(&format!("{IP_GROUP_ARN_PATH}/"))
        .map(|(_, group_id)| group_id)
        .filter(|group_id| !group_id.is_empty())
}

/// The `GroupId` a stack's record of the group carries — the one the create answered, which is
/// what every call here addresses the group by.
///
/// A record whose attribute is not there falls back to the id inside the ARN its physical id is,
/// and to that id itself for a record whose create never answered: a call addressed by anything
/// else would reach no group of that service.
fn addressed_group(resource: &StoredResource) -> String {
    if let Some(group_id) = resource
        .attributes
        .get(IP_GROUP_ID_ATTRIBUTE)
        .filter(|group_id| !group_id.is_empty())
    {
        return group_id.clone();
    }
    group_id_in(&resource.physical_resource_id)
        .unwrap_or(&resource.physical_resource_id)
        .to_string()
}

/// The prefix and the digit count each type's identifier carries, from the patterns that
/// service's own model fixes (`ConnectionAliasId` is `^wsca-[0-9a-z]{8,63}$` with
/// `length 13..68`, `IpGroupId` is `^wsipg-[0-9a-z]{8,63}$`): the shortest value either admits
/// is the prefix and eight characters, which is the form the stand-in the naming rules compute
/// takes so that it is a value of the same shape as the one the create really answers.
pub(in crate::state) const CONNECTION_ALIAS_ID_PREFIX: &str = "wsca";
/// See [`CONNECTION_ALIAS_ID_PREFIX`].
pub(in crate::state) const IP_GROUP_ID_PREFIX: &str = "wsipg";
/// See [`CONNECTION_ALIAS_ID_PREFIX`].
pub(in crate::state) const WORKSPACES_ID_DIGITS: usize = 8;

/// The state Amazon WorkSpaces reports a connection alias of this account in once its create
/// has answered (`ConnectionAliasState`: `CREATING`, `CREATED`, `DELETING`), which is the one a
/// `DescribeConnectionAliases` issued after the create reports. Published as the type's own
/// `ConnectionAliasState` attribute.
pub(in crate::state) const CONNECTION_ALIAS_CREATED_STATE: &str = "CREATED";

/// The property an alias states the connection string it redirects in, which is also the
/// member `CreateConnectionAlias` takes it as — one spelling on both sides.
const CONNECTION_STRING_PROPERTY: &str = "ConnectionString";

/// The properties a group states the name and the description `CreateIpGroup` takes under
/// those same names.
pub(in crate::state) const GROUP_NAME_PROPERTY: &str = "GroupName";
const GROUP_DESC_PROPERTY: &str = "GroupDesc";

/// The property a group states its rules in, which is also the member the two calls that carry
/// them take the same list as — one spelling on both sides.
pub(in crate::state) const IP_GROUP_RULES_PROPERTY: &str = "UserRules";

/// The standard CloudFormation tag LIST either type publishes, which both creates take as
/// their own `Tags` member in the `[{Key, Value}]` form that model spells a `Tag` with.
const TAGS_PROPERTY: &str = "Tags";

/// The member either create answers its minted identifier under, and the members the two reads
/// report a resource's own values under (`WorkspacesIpGroup`'s are lower camel, a
/// `ConnectionAlias`'s upper).
const GROUP_ID_MEMBER: &str = IP_GROUP_ID_ATTRIBUTE;
const GROUP_IDS_MEMBER: &str = "GroupIds";
const ALIAS_IDS_MEMBER: &str = "AliasIds";
const IP_GROUPS_MEMBER: &str = "Result";
const CONNECTION_ALIASES_MEMBER: &str = "ConnectionAliases";
const REPORTED_GROUP_NAME_MEMBER: &str = "groupName";
const REPORTED_GROUP_DESC_MEMBER: &str = "groupDesc";
const REPORTED_USER_RULES_MEMBER: &str = "userRules";

/// The member a reported connection alias carries the state that service has it in under
/// (`ConnectionAlias$State`).
const ALIAS_STATE_MEMBER: &str = "State";

/// The members the three tagging calls address a resource by and carry a tag set under.
const RESOURCE_ID_MEMBER: &str = "ResourceId";
const TAG_KEYS_MEMBER: &str = "TagKeys";
const TAG_LIST_MEMBER: &str = "TagList";

/// The code Amazon WorkSpaces answers for a resource it does not hold (`ResourceNotFound
/// Exception`, the modelled not-found of its deletes), which is what says a delete has nothing
/// left to remove. Judged on the CODE and never on a message carrying the request's own values.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The code that service answers for a create whose identity the account already holds — a
/// connection string already bound to an alias, a group name already held by a group — and the
/// class these providers MAP it onto ([`mapped_collision`]).
const ALREADY_EXISTS_EXCEPTION: &str = "ResourceAlreadyExistsException";
const ALREADY_EXISTS: &str = "AlreadyExists";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the same
/// one every other arm of this layer uses for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that states none of a required property, or for
/// an answer that identifies nothing.
const MISSING_PROPERTY: &str = "InvalidRequest";

/// Which of the two types one resource is.
///
/// Visible to the whole of this service's state module because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::WorkSpaces::ConnectionAlias`.
    ConnectionAlias,
    /// `AWS::WorkSpaces::WorkspaceIpGroup`.
    IpGroup,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(in crate::state) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        WORKSPACES_CONNECTION_ALIAS => Some(Kind::ConnectionAlias),
        WORKSPACES_IP_GROUP => Some(Kind::IpGroup),
        _ => None,
    }
}

/// Create the resource one of the two declarations asks for, in Amazon WorkSpaces itself — so a
/// client that deployed the stack can pass `!Ref <resource>` straight to that API, and the
/// handle the stack publishes is the one it answered with.
///
/// The identifier that service minted REPLACES the stand-in the naming rules computed: it is
/// what `Ref` and the type's own identifier attribute resolve to, and what every call of that
/// API on the resource takes.
///
/// `Err` is that service's own refusal — a connection string the account already holds an alias
/// under, a group name it already holds a group under, a declared rule that is no address range
/// — which is what the resource fails with.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(&resource.properties, &resource.resource_type, kind)?;
    match kind {
        Kind::ConnectionAlias => create_connection_alias(ctx, region, resource, propagated).await,
        Kind::IpGroup => create_ip_group(ctx, region, resource, propagated).await,
    }
}

/// Create the alias an `AWS::WorkSpaces::ConnectionAlias` declares.
///
/// `ConnectionString` is required by the type and by the call alike, so a declaration stating
/// none is refused naming it rather than sent as a create that would redirect nothing.
async fn create_connection_alias(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        CONNECTION_STRING_PROPERTY.to_string(),
        Value::String(declared_text(resource, CONNECTION_STRING_PROPERTY)?),
    );
    insert_tags(&mut request, &resource.properties, propagated);
    let connection_string = declared_text(resource, CONNECTION_STRING_PROPERTY)?;
    let answered = match call(
        ctx,
        region,
        CREATE_CONNECTION_ALIAS,
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) => return Err(mapped_collision(resource, &connection_string, refusal)),
    };
    let alias_id = answered_identifier(&answered, ALIAS_ID_ATTRIBUTE, CREATE_CONNECTION_ALIAS)?;
    let mut attributes = BTreeMap::new();
    attributes.insert(ALIAS_ID_ATTRIBUTE.to_string(), alias_id.clone());
    // The state that service reports a created alias in, which is the type's other published
    // return value: the create answers the identifier alone, and the alias is settled at the
    // state a read issued after it reports ([`CONNECTION_ALIAS_CREATED_STATE`]).
    attributes.insert(
        CONNECTION_ALIAS_STATE_ATTRIBUTE.to_string(),
        CONNECTION_ALIAS_CREATED_STATE.to_string(),
    );
    Ok(Created {
        physical_resource_id: Some(alias_id),
        attributes,
    })
}

/// Create the group an `AWS::WorkSpaces::WorkspaceIpGroup` declares.
///
/// `GroupName` is required by the type and by the call alike; `GroupDesc` and the rule list
/// travel only when the declaration states them, so a group this stack made is exactly the one
/// its template asked for.
async fn create_ip_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        GROUP_NAME_PROPERTY.to_string(),
        Value::String(declared_text(resource, GROUP_NAME_PROPERTY)?),
    );
    if let Some(description) = stated(&resource.properties, GROUP_DESC_PROPERTY) {
        request.insert(GROUP_DESC_PROPERTY.to_string(), description.clone());
    }
    if let Some(rules) = stated(&resource.properties, IP_GROUP_RULES_PROPERTY) {
        request.insert(IP_GROUP_RULES_PROPERTY.to_string(), api_rules(rules));
    }
    insert_tags(&mut request, &resource.properties, propagated);
    let group_name = declared_text(resource, GROUP_NAME_PROPERTY)?;
    let answered = match call(ctx, region, CREATE_IP_GROUP, &Value::Object(request)).await {
        Ok(answered) => answered,
        Err(refusal) => return Err(mapped_collision(resource, &group_name, refusal)),
    };
    let group_id = answered_identifier(&answered, GROUP_ID_MEMBER, CREATE_IP_GROUP)?;
    let arn = ip_group_arn(region, &group_id);
    let mut attributes = BTreeMap::new();
    attributes.insert(IP_GROUP_ID_ATTRIBUTE.to_string(), group_id);
    attributes.insert(IP_GROUP_ARN_ATTRIBUTE.to_string(), arn.clone());
    Ok(Created {
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// The rule list a declaration states, as the `IpRuleList` Amazon WorkSpaces takes: each rule's
/// members re-cased with their initial LOWER-cased ([`lower_camel`]), which is the one rule that
/// turns a resource type's property name into the API member it is — a declared `IpRule` and
/// `RuleDesc` being that model's `ipRule` and `ruleDesc`.
///
/// A value that is not a list of objects travels as written: what the type admits there is the
/// owning service's to judge, and a declaration it refuses is reported as its own refusal.
fn api_rules(declared: &Value) -> Value {
    let Value::Array(rules) = declared else {
        return declared.clone();
    };
    Value::Array(
        rules
            .iter()
            .map(|rule| match rule {
                Value::Object(members) => Value::Object(
                    members
                        .iter()
                        .map(|(member, value)| (lower_camel(member), value.clone()))
                        .collect(),
                ),
                other => other.clone(),
            })
            .collect(),
    )
}

/// A refusal the create answered, with the one class these providers MAP re-raised as the/// resource-provider plugin's own already-exists failure.
///
/// Amazon WorkSpaces answers `ResourceAlreadyExistsException` when the identity the declaration
/// asked the resource to be created under is one the account already holds — a connection string
/// already bound to an alias, a group name already held by a group. A provider written against
/// that plugin re-raises such a refusal as the plugin's already-exists exception, whose sentence
/// names the TYPE and the identifier the create was asked for
/// ([`crate::state::early_validation::already_exists`], the one wording of it this crate has) and
/// whose class is the one a client reads as a name to change rather than as a fault in the
/// request. A refusal of any other class is passed on exactly as that service worded it.
fn mapped_collision(resource: &StoredResource, identifier: &str, refusal: Refusal) -> Refusal {
    if refusal.code != ALREADY_EXISTS_EXCEPTION {
        return refusal;
    }
    Refusal {
        code: ALREADY_EXISTS.to_string(),
        message: crate::state::early_validation::already_exists(
            &resource.resource_type,
            identifier,
        ),
    }
}

/// The tag set a create carries, in the `[{Key, Value}]` list that model spells a `Tag` with.
/// Nothing is sent for a resource with no tags at all, the member being optional on both creates.
fn insert_tags(
    request: &mut Map<String, Value>,
    properties: &Value,
    propagated: &[(String, String)],
) {
    let tags = wanted_tags(properties, propagated);
    if tags.is_empty() {
        return;
    }
    request.insert(TAGS_PROPERTY.to_string(), key_value_tag_list(&tags));
}

/// The tag set a resource of either type is to end up carrying: the tags the declaration asks for
/// beside the ones CloudFormation propagates to it, less every key in the RESERVED namespace.
///
/// Amazon WorkSpaces refuses that namespace to every caller — its tagging surface is the one a
/// client calls, and "you cannot edit or delete the `aws:` tags" — so these providers leave the
/// three records CloudFormation keeps about a resource it provisioned off rather than sending
/// them to be refused, exactly as the layer's own reading of the rule does
/// ([`super::applicable_tags`]).
fn wanted_tags(properties: &Value, propagated: &[(String, String)]) -> Vec<(String, String)> {
    crate::state::provisioner::tags_of(properties, propagated)
        .into_iter()
        .filter(|(key, _)| !is_reserved_tag_key(key))
        .collect()
}

/// Whether Amazon WorkSpaces reports the created resource ready.
///
/// Both creates answer the resource as it exists — a `DescribeIpGroups` issued straight after a
/// create reports the group, and an alias is settled at the state that service reports a created
/// one in — so neither waits for anything.
pub(super) fn readiness() -> Readiness {
    Readiness::Ready
}

/// The attributes Amazon WorkSpaces publishes for a resource it now reports up: none beyond what
/// the create already answered, which is each type's published roster.
pub(super) fn ready_attributes() -> BTreeMap<String, String> {
    BTreeMap::new()
}

/// Whether Amazon WorkSpaces has finished removing a deleted resource.
///
/// `DeleteIpGroup` takes the group away as it answers, so there is nothing to wait for there. A
/// connection alias is the one that has a removal to come out of: `DeleteConnectionAlias` puts
/// the alias in the state that service reports a deletion in flight in and the alias stops
/// existing when the deletion is due, so this asks that service's own read and reports the state
/// it answers until it holds no alias at all.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    if kind == Kind::IpGroup {
        return Ok(Removal::Gone);
    }
    match described(ctx, region, kind, physical_resource_id).await? {
        Some(alias) => Ok(Removal::Pending(
            alias
                .get(ALIAS_STATE_MEMBER)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        )),
        None => Ok(Removal::Gone),
    }
}

/// Apply a CHANGED declaration to the resource the stack already has, through the one call
/// Amazon WorkSpaces publishes for changing a resource of this family — so the resource keeps
/// the identifier that service minted and nothing is replaced.
///
/// A GROUP takes its rules anew: `UpdateRulesOfIpGroup` "replaces the current rules of the
/// specified IP access control group with the specified rules", and a declaration that states
/// none asks for a group with no rules at all, which is that same call with an empty list.
/// `Ok(None)` is a change no call of that API can make: an ALIAS is the connection string it
/// redirects and that service publishes no update of one, so a changed declaration replaces it
/// instead.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    // The DECLARED document, not the record's: by the time this is reached the resource carries
    // the properties it was CREATED with, so a property the new declaration introduces is only
    // in `declared`.
    refuse_unapplied_properties(declared, &resource.resource_type, kind)?;
    if kind == Kind::ConnectionAlias {
        return Ok(None);
    }
    let mut request = Map::new();
    request.insert(
        GROUP_ID_MEMBER.to_string(),
        Value::String(addressed_group(resource)),
    );
    request.insert(
        IP_GROUP_RULES_PROPERTY.to_string(),
        stated(declared, IP_GROUP_RULES_PROPERTY)
            .map(api_rules)
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    call(
        ctx,
        region,
        UPDATE_RULES_OF_IP_GROUP,
        &Value::Object(request),
    )
    .await?;
    // The group keeps the identifier its create published, so the update reports none anew.
    Ok(Some(Created::default()))
}

/// Bring a resource the stack already has back to the tag set this deployment gives it, through
/// Amazon WorkSpaces' own tagging calls — the only surface that changes the tags of a resource
/// that exists, each create's `Tags` member applying to the resource that call creates.
///
/// The set to end up with is the declaration's own tags beside the ones CloudFormation propagates
/// ([`wanted_tags`]), and what the resource CARRIES is read off that service's own
/// `DescribeTags` rather than off the stack's record, so it ends up with the declared set whatever
/// else touched it — and the arithmetic of the two halves is the one every re-tagging arm asks
/// ([`crate::state::provisioner::tag_delta`]), which is what makes this idempotent.
///
/// Only a key CloudFormation itself gave the resource before this deployment (`applied_before`) is
/// taken away: every other key was written through that service's own `CreateTags` and is none of
/// a deployment's to remove. A resource that service no longer holds has no tag set to reconcile.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &BTreeSet<String>,
) -> Result<(), Refusal> {
    if resource.physical_resource_id.is_empty() {
        return Ok(());
    }
    // The identifier that service's TAG plane addresses the resource by, which is the handle
    // every call of that API on it takes: a group's `GroupId` rather than the ARN its `Ref`
    // returns.
    let resource_id = match kind {
        Kind::ConnectionAlias => resource.physical_resource_id.clone(),
        Kind::IpGroup => addressed_group(resource),
    };
    let wanted = wanted_tags(declared, propagated);
    let Some(held) = described_tags(ctx, region, &resource_id).await? else {
        return Ok(());
    };
    let (added, removed) = crate::state::provisioner::tag_delta(&held, &wanted);
    let removed: Vec<String> = removed
        .into_iter()
        .filter(|key| applied_before.contains(key))
        .collect();
    if !added.is_empty() {
        let mut request = Map::new();
        request.insert(
            RESOURCE_ID_MEMBER.to_string(),
            Value::String(resource_id.clone()),
        );
        request.insert(TAGS_PROPERTY.to_string(), key_value_tag_list(&added));
        call(ctx, region, CREATE_TAGS, &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = Map::new();
        request.insert(
            RESOURCE_ID_MEMBER.to_string(),
            Value::String(resource_id),
        );
        request.insert(
            TAG_KEYS_MEMBER.to_string(),
            Value::Array(removed.into_iter().map(Value::String).collect()),
        );
        call(ctx, region, DELETE_TAGS, &Value::Object(request)).await?;
    }
    Ok(())
}

/// The tags Amazon WorkSpaces reports the resource `resource_id` carrying, or `None` where it no
/// longer holds the resource — judged on the one not-found CODE that read answers.
async fn described_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_id: &str,
) -> Result<Option<Vec<(String, String)>>, Refusal> {
    let mut request = Map::new();
    request.insert(
        RESOURCE_ID_MEMBER.to_string(),
        Value::String(resource_id.to_string()),
    );
    let answered = match call(ctx, region, DESCRIBE_TAGS, &Value::Object(request)).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let held = answered
        .get(TAG_LIST_MEMBER)
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(|tag| {
                    let key = tag.get("Key").and_then(Value::as_str)?;
                    let value = tag.get("Value").and_then(Value::as_str).unwrap_or_default();
                    Some((key.to_string(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Some(held))
}

/// Delete the resource a stack created, addressed by the identifier Amazon WorkSpaces minted for
/// it.
///
/// A resource that service no longer holds is already in the state the delete asks for, judged on
/// the one not-found CODE its deletes answer and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (operation, identifier_member, identifier) = match kind {
        Kind::ConnectionAlias => (
            DELETE_CONNECTION_ALIAS,
            ALIAS_ID_ATTRIBUTE,
            resource.physical_resource_id.clone(),
        ),
        Kind::IpGroup => (DELETE_IP_GROUP, GROUP_ID_MEMBER, addressed_group(resource)),
    };
    let mut request = Map::new();
    request.insert(identifier_member.to_string(), Value::String(identifier));
    match call(ctx, region, operation, &Value::Object(request)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Amazon WorkSpaces reports it, for drift detection.
///
/// Each read takes the identifiers it is asked about and reports the resources it holds among
/// them, so an answer carrying none says that service no longer holds the resource — which is
/// what `None` says ([`super::ActualConfiguration::read`]).
pub(super) async fn actual_configuration(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let identifier = match kind {
        Kind::ConnectionAlias => resource.physical_resource_id.clone(),
        Kind::IpGroup => addressed_group(resource),
    };
    let Some(read) = described(ctx, region, kind, &identifier).await? else {
        return Ok(None);
    };
    Ok(Some(reported_configuration(kind, &read)))
}

/// The resource Amazon WorkSpaces reports for `identifier`, or `None` where it holds no such
/// resource.
///
/// Each read takes the identifiers it is asked about and reports the resources it holds among
/// them, so an answer carrying none is that service answering that it no longer holds this one.
async fn described(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    identifier: &str,
) -> Result<Option<Value>, Refusal> {
    let (operation, identifiers_member, reported_member) = match kind {
        Kind::ConnectionAlias => (
            DESCRIBE_CONNECTION_ALIASES,
            ALIAS_IDS_MEMBER,
            CONNECTION_ALIASES_MEMBER,
        ),
        Kind::IpGroup => (DESCRIBE_IP_GROUPS, GROUP_IDS_MEMBER, IP_GROUPS_MEMBER),
    };
    let mut request = Map::new();
    request.insert(
        identifiers_member.to_string(),
        Value::Array(vec![Value::String(identifier.to_string())]),
    );
    let answered = match call(ctx, region, operation, &Value::Object(request)).await {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == NOT_FOUND => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(read) = answered
        .get(reported_member)
        .and_then(Value::as_array)
        .and_then(|reported| reported.first())
    else {
        return Ok(None);
    };
    Ok(Some(read.clone()))
}

/// The resource Amazon WorkSpaces reports, in the property vocabulary: each property of the type
/// whose member the answer carries, under that property's own name. An `AWS::WorkSpaces::
/// ConnectionAlias` reports its connection string under the same name on both sides; a group's
/// own values are reported in that model's lower-camel member names and are read back onto the
/// properties they are — the rules inside the reported list member by member
/// ([`declared_rules`]), the inverse of the re-casing the create carried them out under.
fn reported_configuration(kind: Kind, read: &Value) -> Value {
    let mut configuration = Map::new();
    let members: &[(&str, &str)] = match kind {
        Kind::ConnectionAlias => &[(CONNECTION_STRING_PROPERTY, CONNECTION_STRING_PROPERTY)],
        Kind::IpGroup => &[
            (GROUP_NAME_PROPERTY, REPORTED_GROUP_NAME_MEMBER),
            (GROUP_DESC_PROPERTY, REPORTED_GROUP_DESC_MEMBER),
            (IP_GROUP_RULES_PROPERTY, REPORTED_USER_RULES_MEMBER),
        ],
    };
    for (property, member) in members {
        if let Some(value) = read.get(*member) {
            let value = if *property == IP_GROUP_RULES_PROPERTY {
                declared_rules(value)
            } else {
                value.clone()
            };
            configuration.insert((*property).to_string(), value);
        }
    }
    Value::Object(configuration)
}

/// The rule list Amazon WorkSpaces reports, in the property vocabulary: each rule's members
/// re-cased with their initial UPPER-cased ([`super::upper_camel`]), which is how an answer that
/// service gave in its own member names reads back as the properties a declaration states.
fn declared_rules(reported: &Value) -> Value {
    let Value::Array(rules) = reported else {
        return reported.clone();
    };
    Value::Array(
        rules
            .iter()
            .map(|rule| match rule {
                Value::Object(members) => Value::Object(
                    members
                        .iter()
                        .map(|(member, value)| (super::upper_camel(member), value.clone()))
                        .collect(),
                ),
                other => other.clone(),
            })
            .collect(),
    )
}

/// Every property one of the two types publishes, which is what these arms apply.
fn published_properties(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::ConnectionAlias => &[CONNECTION_STRING_PROPERTY, TAGS_PROPERTY],
        Kind::IpGroup => &[
            GROUP_DESC_PROPERTY,
            GROUP_NAME_PROPERTY,
            IP_GROUP_RULES_PROPERTY,
            TAGS_PROPERTY,
        ],
    }
}

/// One call to Amazon WorkSpaces on the `awsJson1_1` wire its model declares, named as the
/// operation it is ([`super::call_json_rpc_named`]) so a refusal a failed resource carries is
/// the one that service's own SDK would raise.
///
/// The refusal travels exactly as that service worded it: its resource providers report its own
/// message ([`super::Owner::handler_message`]), so nothing is added around it here either.
async fn call(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    super::call_json_rpc_named(
        ctx,
        WORKSPACES_SIGNING_NAME,
        region,
        super::AWS_JSON_1_1,
        &format!("{WORKSPACES_TARGET_PREFIX}.{operation}"),
        operation,
        request,
    )
    .await
}

/// One property of the declaration whose value states something at all: a property declared as
/// `null` states no value, so it is read as absent rather than as a null member.
fn stated<'a>(properties: &'a Value, property: &str) -> Option<&'a Value> {
    properties.get(property).filter(|value| !value.is_null())
}

/// The text a declaration states for a property every call here REQUIRES.
///
/// A declaration stating none is refused naming that property rather than sent without it: the
/// member is required by the call that makes the resource, so a resource reported created
/// without it would be one nothing created.
fn declared_text(resource: &StoredResource, property: &str) -> Result<String, Refusal> {
    stated(&resource.properties, property)
        .and_then(Value::as_str)
        .filter(|declared| !declared.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY.to_string(),
            message: format!("{} declares no {property}", resource.resource_type),
        })
}

/// The identifier Amazon WorkSpaces minted for the resource it answered with.
///
/// An answer carrying none would leave no handle a client could call that API with and nothing
/// for the stack to publish, so it is a failed create rather than a created resource.
fn answered_identifier(answered: &Value, member: &str, operation: &str) -> Result<String, Refusal> {
    answered
        .get(member)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!("Amazon WorkSpaces answered {operation} without a {member}"),
        })
}

/// The refusal for the declared properties this module does not apply, naming EVERY one of them:
/// refusing is what keeps a resource from being reported as created — or as updated — with less
/// than its declaration asked for, and naming them all means one deployment tells the caller
/// about every property rather than one per attempt.
fn refuse_unapplied_properties(
    properties: &Value,
    resource_type: &str,
    kind: Kind,
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    let published = published_properties(kind);
    let unapplied: BTreeSet<&str> = properties
        .keys()
        .map(String::as_str)
        .filter(|property| !published.contains(property))
        .collect();
    if unapplied.is_empty() {
        return Ok(());
    }
    let named = unapplied.iter().copied().collect::<Vec<&str>>().join(", ");
    let noun = if unapplied.len() == 1 {
        "property"
    } else {
        "properties"
    };
    Err(Refusal {
        code: NOT_IMPLEMENTED.to_string(),
        message: format!("this emulator does not apply the {named} {noun} of {resource_type}"),
    })
}
