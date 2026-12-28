// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon CloudWatch Internet Monitor's own control plane: the
//! monitor an `AWS::InternetMonitor::Monitor` declares. One file of [`super`]'s per-type arms,
//! dispatched to by its `Provisioner`.
//!
//! ## Why the resource is really created
//!
//! `CreateMonitor` takes the monitor's NAME, the application resources it observes, the
//! city-network and traffic-percentage caps, the log delivery it publishes measurements through,
//! its health-event thresholds and its tags, and answers the ARN that service minted beside the
//! configuration state the monitor is in. Every later call of that service on a monitor —
//! `GetMonitor`, `UpdateMonitor`, `DeleteMonitor`, the health-event reads — binds the monitor's
//! own NAME as its URI label, so the name the naming rules settled on is the resource's physical
//! id and nothing about the identity is that service's to mint. A stack that reported the
//! resource created while nothing created it would publish a name and an ARN resolving to
//! nothing: no monitor for `GetMonitor` to read, no measurements published and no tag on it.
//!
//! ## The properties
//!
//! That service speaks `restJson1` with PascalCase members, so the type's properties ARE the
//! members of its own calls, spelled identically ([`MONITOR_CREATE_MEMBERS`],
//! [`MONITOR_UPDATABLE_MEMBERS`]) — nested structures included. Two are carried differently:
//!
//! * `Status` is no member of `CreateMonitor` at all. `UpdateMonitor` is the one call that sets
//!   a monitor's configuration state, so a declared state is applied to the monitor the create
//!   has just made ([`apply_declared_status`]).
//! * `Resources` is declared as the WHOLE set a monitor observes, while `UpdateMonitor` takes
//!   the DIFFERENCE (`ResourcesToAdd`/`ResourcesToRemove`), so a changed declaration is carried
//!   as that difference ([`resource_delta`]).
//!
//! `Tags` travel as the `TagMap` the create's own member takes ([`tags_of`], [`tags_as_map`]) and
//! are reconciled afterwards through that service's own `TagResource`/`UntagResource`
//! ([`retag_internetmonitor_monitor`]), which address a monitor by the ARN it minted rather than
//! by its name.
//!
//! A declared property no arm carries is REFUSED rather than dropped
//! ([`refuse_unmapped_properties`]): a monitor reported created without the resources or the caps
//! its declaration asked for is the shallow success this arm exists to avoid.
//!
//! ## What the resource publishes
//!
//! The ARN that service minted, the two instants of its own clock and the processing state it
//! reports for the monitor's measurement pipeline, all read off its own report of the monitor
//! ([`reported_attributes_of`]) rather than computed here — exactly as an
//! `AWS::Braket::SpendingLimit`'s `CreatedAt` is ([`super::braket_spending_limits`]).
//!
//! ## When the resource is finished
//!
//! `CreateMonitor` answers the monitor `PENDING` — the state it is in while that service builds
//! it, in which it publishes no measurement — so the resource is held open until that service
//! reports it settled ([`internetmonitor_monitor_readiness`]).
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a name already
//! taken in the account is its conflict, a resource set past its published limit and a tag set
//! past the per-monitor maximum are its refusals, and a configuration state no update may set is
//! refused by `UpdateMonitor` itself. Each of those refusals is what fails the resource and rolls
//! the stack back, which is what a client calling that service directly would see.

use super::*;

/// The `AWS::<cloudFormationName>::<Resource>` type of an Amazon CloudWatch Internet Monitor
/// MONITOR, as the "AWS resource and property types reference" publishes it (that model's own
/// `awsService.cloudFormationName` is `InternetMonitor`).
pub(crate) const INTERNETMONITOR_MONITOR: &str = "AWS::InternetMonitor::Monitor";

/// Internet Monitor's signing name, from its model (`sigv4Name: internetmonitor`, which is also
/// its `awsService.arnNamespace`), and it speaks `restJson1` — so its calls ride on
/// [`call_rest_json_named`], each on the URI its own operation's `@http` binding declares, naming
/// the operation so a refusal is reported the way that service's own SDK raises it.
pub(crate) const INTERNETMONITOR_SIGNING_NAME: &str = "internetmonitor";

/// The resource path a monitor's ARN carries before the monitor's own name — the form that
/// service itself mints (`monitor_arn` in its own state module), under the same namespace.
pub(crate) const MONITOR_ARN_PATH: &str = "monitor";

/// The collection `CreateMonitor` is bound to (`POST /v20210603/Monitors`). ONE monitor is
/// addressed under it by its own name (`GET`/`PATCH`/`DELETE /v20210603/Monitors/{MonitorName}`),
/// and the tag plane addresses one by the ARN that service minted, under its own collection
/// (`/tags/{ResourceArn}`).
const MONITORS_URI: &str = "/v20210603/Monitors";
const TAGS_URI: &str = "/tags";

/// The operations this module calls, as that service's own model names them.
const CREATE_MONITOR: &str = "CreateMonitor";
const GET_MONITOR: &str = "GetMonitor";
const UPDATE_MONITOR: &str = "UpdateMonitor";
const DELETE_MONITOR: &str = "DeleteMonitor";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a monitor it does not hold, and the one its TAG plane
/// answers for the same (`NotFoundException`, the modelled 404 of `ListTagsForResource`,
/// `TagResource` and `UntagResource`). Judged on the CODE and never on a message, which carries
/// the request's own values.
const MONITOR_NOT_FOUND: &str = "ResourceNotFoundException";
const TAGGED_RESOURCE_NOT_FOUND: &str = "NotFoundException";

/// The member every call of that service binds the monitor's own name as, and the member its tag
/// map travels in on the create and on `TagResource`.
const MONITOR_NAME_MEMBER: &str = "MonitorName";
const TAGS_MEMBER: &str = "Tags";

/// The `@idempotencyToken` both the create and the update carry, and how many characters the
/// token this provisioner sends holds.
///
/// The create's is derived from the resource's own computed physical id — a function of the stack
/// and the resource's logical id — so a retry of the same deployment of the same declaration asks
/// for the monitor that create already made rather than conflicting with it; the update's is
/// derived from the resource AND the change ([`change_token`]), so one monitor's successive
/// changes are successive tokens rather than a replay of the first. Derived rather than sent as
/// that id: the member is "a unique, case-sensitive string of up to 64 ASCII characters" while a
/// monitor's name admits 255.
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";
const CLIENT_TOKEN_CHARS: usize = 32;

/// Every property of the type this arm carries onto the owning API, so a declaration stating one
/// outside the set is REFUSED rather than reported as created without it.
const MONITOR_MAPPED_PROPERTIES: &[&str] = &[
    "HealthEventsConfig",
    "InternetMeasurementsLogDelivery",
    "MaxCityNetworksToMonitor",
    MONITOR_NAME_MEMBER,
    RESOURCES_PROPERTY,
    STATUS_PROPERTY,
    TAGS_MEMBER,
    "TrafficPercentageToMonitor",
];

/// The properties `CreateMonitor` takes as members of the same name: that service's wire spells
/// every member of this operation exactly as the type spells the property, nested structures
/// included (`smithy_query(query="operation", operation="CreateMonitor")` of the
/// `com-amazonaws-internetmonitor-internetmonitor20210603` model), so each is copied across
/// unchanged.
const MONITOR_CREATE_MEMBERS: &[(&str, &str)] = &[
    ("HealthEventsConfig", "HealthEventsConfig"),
    (
        "InternetMeasurementsLogDelivery",
        "InternetMeasurementsLogDelivery",
    ),
    ("MaxCityNetworksToMonitor", "MaxCityNetworksToMonitor"),
    (RESOURCES_PROPERTY, RESOURCES_PROPERTY),
    ("TrafficPercentageToMonitor", "TrafficPercentageToMonitor"),
];

/// The members `UpdateMonitor` takes of those: the two caps, the log delivery, the health-event
/// thresholds and the configuration state, each spelled as the type spells the property. The
/// monitor's own NAME is its URI label rather than a changeable member, and its `Resources` reach
/// that call as the DIFFERENCE two declarations state ([`resource_delta`]).
const MONITOR_UPDATABLE_MEMBERS: &[(&str, &str)] = &[
    ("HealthEventsConfig", "HealthEventsConfig"),
    (
        "InternetMeasurementsLogDelivery",
        "InternetMeasurementsLogDelivery",
    ),
    ("MaxCityNetworksToMonitor", "MaxCityNetworksToMonitor"),
    (STATUS_PROPERTY, STATUS_PROPERTY),
    ("TrafficPercentageToMonitor", "TrafficPercentageToMonitor"),
];

/// The property a declaration states the monitor's configuration state in, which is a member of
/// `UpdateMonitor` alone, and the property it states the application resources it observes in.
const STATUS_PROPERTY: &str = "Status";
const RESOURCES_PROPERTY: &str = "Resources";

/// The two members `UpdateMonitor` takes a change to the observed set as: "the resources to
/// include in a monitor" and "the resources to remove from a monitor", since that call states a
/// difference where the declaration states the whole set.
const RESOURCES_TO_ADD_MEMBER: &str = "ResourcesToAdd";
const RESOURCES_TO_REMOVE_MEMBER: &str = "ResourcesToRemove";

/// The configuration states a monitor SETTLES in, and the one it is in while that service builds
/// it (`MonitorConfigState`: `PENDING`, `ACTIVE`, `INACTIVE`, `ERROR`). A created monitor is
/// answered `PENDING` and reaches `ACTIVE` — or the state a declaration asked for — which is what
/// [`internetmonitor_monitor_readiness`] waits for; `ERROR` is the state no wait brings a monitor
/// out of.
const MONITOR_PENDING: &str = "PENDING";
const MONITOR_ACTIVE: &str = "ACTIVE";
const MONITOR_INACTIVE: &str = "INACTIVE";

/// The attribute NAMES an [`INTERNETMONITOR_MONITOR`] publishes — what the stand-in table reads
/// ([`super::template::published_attribute_names`]), in the SORTED order a resource's own
/// attribute map holds them in.
///
/// Source: the type's own "Return values" section — the ARN of the monitor, the two instants of
/// that service's clock and the state it reports for the monitor's measurement pipeline beside the
/// sentence that goes with it. All but the ARN are values only that service produces, so each
/// reaches the resource off its own report of the monitor ([`reported_attributes_of`]) rather than
/// being computed here.
pub(crate) const MONITOR_ATTRIBUTE_NAMES: &[&str] = &[
    CREATED_AT_ATTRIBUTE,
    MODIFIED_AT_ATTRIBUTE,
    MONITOR_ARN_ATTRIBUTE,
    PROCESSING_STATUS_ATTRIBUTE,
    PROCESSING_STATUS_INFO_ATTRIBUTE,
];

/// The attribute of [`MONITOR_ATTRIBUTE_NAMES`] that carries the monitor's ARN, which is also the
/// handle that service's own tag plane addresses a monitor by.
pub(crate) const MONITOR_ARN_ATTRIBUTE: &str = "MonitorArn";
const CREATED_AT_ATTRIBUTE: &str = "CreatedAt";
const MODIFIED_AT_ATTRIBUTE: &str = "ModifiedAt";
const PROCESSING_STATUS_ATTRIBUTE: &str = "ProcessingStatus";
const PROCESSING_STATUS_INFO_ATTRIBUTE: &str = "ProcessingStatusInfo";

/// The TEXT members `GetMonitor` reports the attributes above in, each named identically on both
/// sides. The two INSTANTS are read apart from these ([`reported_attributes_of`]): a
/// `@timestampFormat("date-time")` member is an instant on the wire, so it is published as the
/// text [`instant_text`] renders rather than as whatever the answer carried.
const REPORTED_TEXT_ATTRIBUTES: &[&str] = &[
    MONITOR_ARN_ATTRIBUTE,
    PROCESSING_STATUS_ATTRIBUTE,
    PROCESSING_STATUS_INFO_ATTRIBUTE,
];

/// The INSTANT members of the same report, under the attributes the type publishes them as.
const REPORTED_INSTANT_ATTRIBUTES: &[&str] = &[CREATED_AT_ATTRIBUTE, MODIFIED_AT_ATTRIBUTE];

/// The scalar members a read of a monitor reports under the properties the type declares them as,
/// for drift detection. The health-event configuration and the log delivery are STRUCTURES on the
/// wire, which is the position every arm whose property is not a scalar is in, and the tags are
/// reconciled by [`retag_internetmonitor_monitor`] instead.
const MONITOR_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("MaxCityNetworksToMonitor", "MaxCityNetworksToMonitor"),
    (MONITOR_NAME_MEMBER, MONITOR_NAME_MEMBER),
    (RESOURCES_PROPERTY, RESOURCES_PROPERTY),
    (STATUS_PROPERTY, STATUS_PROPERTY),
    ("TrafficPercentageToMonitor", "TrafficPercentageToMonitor"),
];

/// What `Ref` returns for the monitor an [`INTERNETMONITOR_MONITOR`] declares, and what
/// `Fn::GetAtt` reads off it — this type's row of the return-value table
/// ([`super::template::return_values`]), carried HERE beside the arms that provision the resource
/// so the one spelling of the monitor's ARN serves both.
///
/// "Ref returns the monitor name", which is the `MonitorName` every call of that service on a
/// monitor binds as its URI label, so the physical id is that name. `Fn::GetAtt MonitorArn` reads
/// the ARN Internet Monitor holds the monitor under, which is `monitor/<name>` in that service's
/// own namespace — the same ARN it mints, since both are built from the one account id this
/// emulator mints and the monitor's name — and [`super::provisioning`] re-points it at what that
/// service really answered ([`create_internetmonitor_monitor`]).
///
/// The other four published attributes are not computed here: the two instants are that service's
/// clock and the two processing values its report of the measurement pipeline, so each stands as
/// the document a not-yet-created resource publishes
/// ([`template::service_assigned_document`]) until [`create_internetmonitor_monitor`] reports
/// what that service really answered.
pub(crate) fn row(
    region: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    for attribute in MONITOR_ATTRIBUTE_NAMES {
        attributes.insert(
            (*attribute).to_string(),
            template::service_assigned_document(name, attribute),
        );
    }
    attributes.insert(
        MONITOR_ARN_ATTRIBUTE.to_string(),
        ::emulator_server::emulator_arn(
            INTERNETMONITOR_SIGNING_NAME,
            region,
            &format!("{MONITOR_ARN_PATH}/{name}"),
        ),
    );
    (name.to_string(), attributes)
}

/// Create the monitor an `AWS::InternetMonitor::Monitor` declares, in Amazon CloudWatch Internet
/// Monitor itself — so a client that deployed the stack reads it back through that service's own
/// `GetMonitor` under the name the stack published, finds it in `ListMonitors` and can read the
/// tags off the ARN the stack published.
///
/// The declaration IS the request: every property but the configuration state is a member of that
/// create spelled identically, the monitor is created under the name the naming rules settled on,
/// and the declared tags travel beside the ones CloudFormation gives the resource as the `TagMap`
/// its own `Tags` member takes. The declared state is applied afterwards, through the one call
/// that sets it ([`apply_declared_status`]).
///
/// What the resource PUBLISHES is read off that service's own report of the monitor it has just
/// made, never recomputed here.
pub(super) async fn create_internetmonitor_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, MONITOR_MAPPED_PROPERTIES)?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let name = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert(MONITOR_NAME_MEMBER.to_string(), Value::String(name.clone()));
    copy_members(&properties, MONITOR_CREATE_MEMBERS, &mut request);
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        CREATE_MONITOR,
        "POST",
        MONITORS_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    apply_declared_status(ctx, region, &name, &resource.properties).await?;
    let reported = reported_monitor(ctx, region, &name).await?;
    // The identity is the declaration's own name, which the naming rules already computed.
    Ok(Created::attributes(reported_attributes_of(reported.as_ref())))
}

/// Whether Internet Monitor has finished building the monitor a stack created.
///
/// A created monitor is answered [`MONITOR_PENDING`] — "the status of a monitor" while that
/// service builds it, in which it publishes no internet measurement — so the resource's creation
/// is finished once it reports the monitor settled, which is [`MONITOR_ACTIVE`] for a monitor
/// gathering measurements and [`MONITOR_INACTIVE`] for one a declaration asked to be stopped.
/// Every other state is one no wait brings a NEW monitor into, and a monitor that service no
/// longer holds is in the same position, nothing being left to create it.
pub(super) async fn internetmonitor_monitor_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(reported) = reported_monitor(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon CloudWatch Internet Monitor holds no monitor {physical_resource_id}"
        )));
    };
    let status = reported_text(&reported, STATUS_PROPERTY).unwrap_or_default();
    if status == MONITOR_ACTIVE || status == MONITOR_INACTIVE {
        return Ok(Readiness::Ready);
    }
    if status == MONITOR_PENDING {
        return Ok(Readiness::Pending(status));
    }
    Ok(Readiness::Failed(format!(
        "Amazon CloudWatch Internet Monitor reports the monitor {physical_resource_id} in status \
         {status}"
    )))
}

/// The attributes Internet Monitor publishes for a monitor it now reports settled: its own report
/// of the monitor, read the one way [`reported_attributes_of`] reads one.
///
/// A monitor's processing state is `COLLECTING_DATA` while it is being built and its `ModifiedAt`
/// moves with every change that service makes to it, so the attributes are read again once it
/// reports the monitor settled rather than left as the create's read carried them.
pub(super) async fn internetmonitor_monitor_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(reported_attributes_of(
        reported_monitor(ctx, region, physical_resource_id)
            .await?
            .as_ref(),
    ))
}

/// Apply a CHANGED declaration to the monitor the stack already created, through `UpdateMonitor`
/// — the one call that changes a monitor that exists.
///
/// It takes the two caps, the log delivery, the health-event thresholds and the configuration
/// state as members of the same name, and the change to the observed resource set as the
/// difference between the two declarations ([`resource_delta`]) rather than as the whole set. The
/// monitor's NAME is its URI label, so a declaration stating another name replaces the resource
/// ([`super::template::name_is_create_only`]) instead of reaching here.
pub(super) async fn update_internetmonitor_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(&resource.resource_type, declared, MONITOR_MAPPED_PROPERTIES)?;
    let properties = declared.as_object().cloned().unwrap_or_else(Map::new);
    let mut request = Map::new();
    copy_members(&properties, MONITOR_UPDATABLE_MEMBERS, &mut request);
    let (added, removed) = resource_delta(&resource.properties, declared);
    if !added.is_empty() {
        request.insert(RESOURCES_TO_ADD_MEMBER.to_string(), text_list(&added));
    }
    if !removed.is_empty() {
        request.insert(RESOURCES_TO_REMOVE_MEMBER.to_string(), text_list(&removed));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(change_token(resource, &Value::Object(request.clone()))),
    );
    call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        UPDATE_MONITOR,
        "PATCH",
        &monitor_uri(&resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    // The update answers only the ARN and the state, so what the resource now reports is read off
    // that service's own report of the monitor.
    let reported = reported_monitor(ctx, region, &resource.physical_resource_id).await?;
    Ok(Created::attributes(reported_attributes_of(reported.as_ref())))
}

/// Bring the tags of the monitor a resource record names to the ones this deployment gives it,
/// through that service's own `TagResource` and `UntagResource`.
///
/// The set is the declaration's own `Tags` beside the ones CloudFormation propagates
/// ([`tags_of`]) — the same set the CREATE applied — so a key outside it is one this deployment no
/// longer gives the resource and is removed, and one in it with another value is re-valued. Where
/// the two already agree nothing is called at all, which is what makes this safe to ask on every
/// deployment; a monitor that service no longer holds has no tags to reconcile.
///
/// The tag plane addresses a monitor by the ARN that service minted rather than by its name, so
/// the ARN is read off its own report of the monitor rather than rebuilt here.
pub(super) async fn retag_internetmonitor_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let Some(reported) = reported_monitor(ctx, region, &resource.physical_resource_id).await?
    else {
        return Ok(());
    };
    let Some(arn) = reported_text(&reported, MONITOR_ARN_ATTRIBUTE) else {
        return Ok(());
    };
    let uri = tags_uri(&arn);
    let answered = match call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &uri,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == TAGGED_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That read answers the tags as a MAP of key to value, which is the shape its own
    // `TagResource` takes them in too.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        call_rest_json_named(
            ctx,
            INTERNETMONITOR_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &uri,
            Some(&Value::Object(
                [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                    .into_iter()
                    .collect(),
            )),
        )
        .await?;
    }
    if !removed.is_empty() {
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per key
        // rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_rest_json_named(
            ctx,
            INTERNETMONITOR_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &format!("{uri}?{keys}"),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Delete the monitor a stack created, by the name it was created under — this resource's
/// physical id. One that service no longer holds ([`MONITOR_NOT_FOUND`], judged on the CODE) is
/// already in the state the delete asks for.
pub(super) async fn delete_internetmonitor_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        DELETE_MONITOR,
        "DELETE",
        &monitor_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == MONITOR_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The monitor's configuration as Internet Monitor reports it, for drift detection: that service's
/// own `GetMonitor`, addressed by the name that is this resource's physical id. A monitor it no
/// longer holds was deleted, which for a READ is what [`Provisioner::actual_configuration`]
/// reports as `DELETED`.
pub(super) async fn describe_internetmonitor_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(reported_monitor(ctx, region, physical_resource_id)
        .await?
        .map(|monitor| reported_as_properties(&monitor, MONITOR_REPORTED_PROPERTIES)))
}

/// Set the configuration state a declaration asks for on the monitor the create has just made,
/// through `UpdateMonitor` — the one call of that service that takes a monitor's `Status`, since
/// `CreateMonitor` has no such member at all.
///
/// A declaration stating none asks for nothing: the monitor settles in the state that service
/// brings a new one into. A state that call will not set is ITS refusal, which fails the resource
/// rather than being reported as applied by nothing.
async fn apply_declared_status(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    name: &str,
    properties: &Value,
) -> Result<(), Refusal> {
    let Some(status) = properties.get(STATUS_PROPERTY) else {
        return Ok(());
    };
    let mut request = Map::new();
    request.insert(STATUS_PROPERTY.to_string(), status.clone());
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(crate::state::stable_identifier_digits(
            &format!("{name}/{STATUS_PROPERTY}/{status}"),
            CLIENT_TOKEN_CHARS,
        )),
    );
    call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        UPDATE_MONITOR,
        "PATCH",
        &monitor_uri(name),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// The monitor that service holds under `monitor_name`, or `None` where it holds none
/// ([`MONITOR_NOT_FOUND`], judged on the CODE).
async fn reported_monitor(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    monitor_name: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        INTERNETMONITOR_SIGNING_NAME,
        region,
        GET_MONITOR,
        "GET",
        &monitor_uri(monitor_name),
        None,
    )
    .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == MONITOR_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes one report of the monitor gives the resource: the ARN that service holds it
/// under, the two instants of its clock and the state of its measurement pipeline beside the
/// sentence that goes with it.
///
/// A monitor that service reports nothing about gives none, so the resource keeps what the naming
/// rules computed rather than taking an empty value.
fn reported_attributes_of(reported: Option<&Value>) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    let Some(reported) = reported else {
        return attributes;
    };
    for attribute in REPORTED_TEXT_ATTRIBUTES {
        if let Some(value) = reported_text(reported, attribute) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    for attribute in REPORTED_INSTANT_ATTRIBUTES {
        if let Some(value) = reported.get(*attribute).and_then(instant_text) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    attributes
}

/// The difference between the resource set a monitor was last deployed with and the one this
/// declaration states: what `UpdateMonitor` has to ADD and what it has to REMOVE.
///
/// The type declares the WHOLE set a monitor observes while that call takes a difference, so a
/// declaration that drops an ARN takes it off the live monitor rather than leaving it observed;
/// the order is the declaration's own, so the same pair of declarations builds the same request
/// however the documents behind them happen to iterate.
fn resource_delta(held: &Value, declared: &Value) -> (Vec<String>, Vec<String>) {
    let held = declared_text_list(held.get(RESOURCES_PROPERTY));
    let wanted = declared_text_list(declared.get(RESOURCES_PROPERTY));
    let added = wanted
        .iter()
        .filter(|resource| !held.contains(resource))
        .cloned()
        .collect();
    let removed = held
        .iter()
        .filter(|resource| !wanted.contains(resource))
        .cloned()
        .collect();
    (added, removed)
}

/// One declared list of ARNs as the texts it states, in declaration order. A declaration stating
/// none states the empty set, and an element that is not text is read as the text it is
/// ([`attribute_text`]), since `SetOfARNs` is a list of strings on that wire.
fn declared_text_list(declared: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(elements)) = declared else {
        return Vec::new();
    };
    elements.iter().map(attribute_text).collect()
}

/// A list of texts as the JSON array of strings the member it travels in takes.
fn text_list(texts: &[String]) -> Value {
    Value::Array(
        texts
            .iter()
            .map(|text| Value::String(text.clone()))
            .collect(),
    )
}

/// The URI ONE monitor is addressed at: the collection, then the monitor's own name as a single
/// path segment ([`percent_encoded`]) so a name reaches that operation's `@httpLabel` as ONE value
/// rather than as extra URI structure.
fn monitor_uri(monitor_name: &str) -> String {
    format!("{MONITORS_URI}/{}", percent_encoded(monitor_name))
}

/// The URI the tags of ONE resource of that service are addressed at: its own collection and the
/// `ResourceArn` label escaped the same way, so an ARN's own `:` and `/` address one monitor
/// rather than another path.
fn tags_uri(resource_arn: &str) -> String {
    format!("{TAGS_URI}/{}", percent_encoded(resource_arn))
}

/// The `@idempotencyToken` the CREATE of this resource carries: [`CLIENT_TOKEN_CHARS`] characters
/// derived from the resource's own computed physical id, which is a function of the stack and the
/// resource's logical id — so the same declaration of the same stack asks for the same monitor
/// rather than conflicting with the one it already created.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// The `@idempotencyToken` one CHANGE to this resource carries: the same derivation over the
/// resource AND the members the change asks for, so two changes to one monitor are two tokens
/// while a repeat of the same change is one.
fn change_token(resource: &StoredResource, change: &Value) -> String {
    crate::state::stable_identifier_digits(
        &format!("{}/{change}", resource.physical_resource_id),
        CLIENT_TOKEN_CHARS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published attribute NAMES of the type are exactly the attributes a read of that
    /// service's own report of a monitor fills.
    ///
    /// The two halves are read by different callers — the names by the stand-in table, the values
    /// by the arms here — so a name missing from one half or invented in the other would make what
    /// a stack publishes for a resource disagree with what the type publishes.
    #[test]
    fn every_published_attribute_is_read_off_the_owning_service() {
        let reported = serde_json::json!({
            MONITOR_ARN_ATTRIBUTE: "arn:aws:internetmonitor:us-east-1:000000000000:monitor/acme",
            CREATED_AT_ATTRIBUTE: "2026-01-02T03:04:05Z",
            MODIFIED_AT_ATTRIBUTE: 1_767_323_045.0,
            PROCESSING_STATUS_ATTRIBUTE: "COLLECTING_DATA",
            PROCESSING_STATUS_INFO_ATTRIBUTE: "Data is being collected",
        });
        let attributes = reported_attributes_of(Some(&reported));
        for attribute in MONITOR_ATTRIBUTE_NAMES {
            assert!(
                attributes.contains_key(*attribute),
                "case {INTERNETMONITOR_MONITOR:?}: expected {attribute:?} to be read off the \
                 report, got {attributes:?}"
            );
        }
        // An instant carried as a NUMBER is published as the instant it names, not as the number.
        assert_eq!(
            attributes.get(MODIFIED_AT_ATTRIBUTE).map(String::as_str),
            Some("2026-01-02T03:04:05Z"),
            "case \"instant as a number\": expected the rendered instant, got {attributes:?}"
        );
        assert!(
            reported_attributes_of(None).is_empty(),
            "case \"no report\": expected no attribute at all, got {:?}",
            reported_attributes_of(None)
        );
    }

    /// A changed `Resources` declaration reaches `UpdateMonitor` as the DIFFERENCE it states: the
    /// ARNs the new declaration adds and the ones it no longer names, and nothing for a set the
    /// two declarations state identically (however they order it).
    #[test]
    fn a_changed_resource_set_is_carried_as_its_difference() {
        let held = serde_json::json!({ RESOURCES_PROPERTY: ["arn:a", "arn:b"] });
        let cases: &[(&str, serde_json::Value, &[&str], &[&str])] = &[
            ("unchanged", serde_json::json!({ RESOURCES_PROPERTY: ["arn:a", "arn:b"] }), &[], &[]),
            ("reordered", serde_json::json!({ RESOURCES_PROPERTY: ["arn:b", "arn:a"] }), &[], &[]),
            ("added", serde_json::json!({ RESOURCES_PROPERTY: ["arn:a", "arn:b", "arn:c"] }), &["arn:c"], &[]),
            ("removed", serde_json::json!({ RESOURCES_PROPERTY: ["arn:a"] }), &[], &["arn:b"]),
            ("replaced", serde_json::json!({ RESOURCES_PROPERTY: ["arn:c"] }), &["arn:c"], &["arn:a", "arn:b"]),
            ("cleared", serde_json::json!({}), &[], &["arn:a", "arn:b"]),
        ];
        for (case, declared, expected_added, expected_removed) in cases {
            let (added, removed) = resource_delta(&held, declared);
            assert_eq!(
                added, *expected_added,
                "case {case:?}: expected {expected_added:?} added, got {added:?}"
            );
            assert_eq!(
                removed, *expected_removed,
                "case {case:?}: expected {expected_removed:?} removed, got {removed:?}"
            );
        }
    }
}
