// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AMAZON WEB SERVICES RESOURCE EXPLORER's own control
//! plane: the Region's INDEX an `AWS::ResourceExplorer2::Index` declares, a VIEW of that index
//! an `AWS::ResourceExplorer2::View` declares, and the Region's DEFAULT-VIEW ASSOCIATION an
//! `AWS::ResourceExplorer2::DefaultViewAssociation` declares. One file of [`super`]'s per-type
//! arms, dispatched to by its `Provisioner::ResourceExplorer` variant, which carries which of
//! the three the declaration is ([`Resource`]).
//!
//! ## Why the resources are really created
//!
//! Turning Resource Explorer on in a Region is `CreateIndex`, and every flow a client runs
//! afterwards begins with that service's own read of what the Region holds: `GetIndex` answers
//! the index's ARN, type and state, `GetView` answers one view's filters and included
//! properties, and `GetDefaultView` answers which view a `Search` that names none uses. A stack
//! that reported any of the three created while nothing created it would publish an ARN that
//! resolves to nothing: no index for `GetIndex` to report, no view for `Search` to query
//! through, and a Region whose default view nothing points at.
//!
//! ## What identifies each of them
//!
//! * an INDEX is identified by the ARN that service MINTS for it
//!   (`index/<uuid>`), which is what the type's `Ref` returns and the `Arn`
//!   `UpdateIndexType` and `DeleteIndex` each take — so the identity is that service's
//!   ([`super::super::template::identity_is_service_assigned`] names the type) and the ARN
//!   `CreateIndex` answered replaces the stand-in the naming rules computed;
//! * a VIEW is identified by the `ViewArn` that service mints (`view/<name>/<uuid>`), which is
//!   what the type's `Ref` returns and the handle `GetView`, `UpdateView`, `DeleteView` and
//!   `AssociateDefaultView` each take — the `ViewName` the declaration states is only the name
//!   inside it, so the identity is that service's too;
//! * a DEFAULT-VIEW ASSOCIATION is identified by the principal the view is the default FOR,
//!   which is the account this emulator mints — "Ref returns the AssociatedAwsPrincipal" — so
//!   nothing about it is that service's to assign.
//!
//! ## The properties
//!
//! That service speaks `restJson1` with PascalCase members, so each type's properties ARE the
//! members of the calls that write them, spelled identically:
//!
//! * the index's `Type` is `UpdateIndexType`'s own member — `CreateIndex` "creates only a local
//!   index", so a declaration asking for `AGGREGATOR` is that create followed by the one call
//!   that promotes one ([`apply_declared_index_type`]), which is also how a CHANGED declaration
//!   reaches the index that exists;
//! * the view's `Filters`, `IncludedProperties` and `Scope` are `CreateView`'s own members and
//!   its `ViewName` travels from the resource's own declared name; `UpdateView` takes the
//!   filters and the included properties, so a change to either is applied in place while a
//!   changed `Scope` or `ViewName` replaces the view
//!   ([`super::super::template::replacement_properties`]);
//! * the association's `ViewArn` is `AssociateDefaultView`'s one member, and that call MOVES
//!   the Region's pointer rather than creating anything, so a changed declaration is the same
//!   call again.
//!
//! `Tags` travel as the `TagMap` each create's own member takes and are reconciled afterwards
//! through that service's own `TagResource`/`UntagResource`, which address an index or a view
//! by its ARN ([`retag_resource_explorer_resource`]). A declared property no arm carries is
//! REFUSED rather than dropped ([`refuse_unmapped_properties`]).
//!
//! ## When a resource is finished
//!
//! `CreateIndex` answers the index `CREATING` — the state it is in while that service builds it
//! — so the resource is held open until it reports the index `ACTIVE`
//! ([`resource_explorer_readiness`]). A view and a default-view association carry no such
//! state: each is usable as its call answers.
//!
//! ## What a declaration that service refuses does
//!
//! Nothing here checks a declared value: every constraint is that service's own — a filter
//! string carrying free-form text, an `IncludedProperties` name outside its catalogue, a view
//! name the Region already holds, a view set past the per-Region quota and the account's
//! one-aggregator rule are all its refusals, and each fails the RESOURCE and rolls the stack
//! back, which is what a client calling that service directly would see.

use super::*;

/// Which of the three Resource Explorer resources a declaration is, carried by the one
/// `Provisioner` variant these arms are reached through so the three share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::ResourceExplorer2::Index`.
    Index,
    /// `AWS::ResourceExplorer2::View`.
    View,
    /// `AWS::ResourceExplorer2::DefaultViewAssociation`.
    DefaultViewAssociation,
}

/// The Region's INDEX: what turning Resource Explorer on in a Region creates.
pub(in crate::state) const RESOURCE_EXPLORER_INDEX: &str = "AWS::ResourceExplorer2::Index";

/// One VIEW of that index: the filters that decide "which information from the index is visible
/// to the users of the view".
pub(in crate::state) const RESOURCE_EXPLORER_VIEW: &str = "AWS::ResourceExplorer2::View";

/// The Region's DEFAULT-VIEW ASSOCIATION: which view a `Search` that names none queries
/// through.
pub(in crate::state) const RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION: &str =
    "AWS::ResourceExplorer2::DefaultViewAssociation";

/// Which of the three a resource type is, or `None` for a type that is not one of this
/// family's — the catalogue [`super::provisioner_for`] falls through to.
///
/// The ONE reading of those names, so the registry of recognised types, the return-value
/// catalogue and the provisioning arms cannot disagree about which type is which resource.
pub(in crate::state) fn resource_of(resource_type: &str) -> Option<Resource> {
    match resource_type {
        RESOURCE_EXPLORER_INDEX => Some(Resource::Index),
        RESOURCE_EXPLORER_VIEW => Some(Resource::View),
        RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION => Some(Resource::DefaultViewAssociation),
        _ => None,
    }
}

/// Every `AWS::ResourceExplorer2::*` type a template may declare, in one list: the catalogue of
/// recognised types ([`crate::state::resource_types`]) and the catalogue of the types this
/// emulator publishes return values for
/// ([`crate::state::template::IMPLEMENTED_RESOURCE_TYPES`]) are each checked against it, so a
/// type this file registers is recognised at submit AND provisioned.
#[cfg(test)]
const EVERY_RESOURCE_EXPLORER_TYPE: &[&str] = &[
    RESOURCE_EXPLORER_INDEX,
    RESOURCE_EXPLORER_VIEW,
    RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION,
];

/// Resource Explorer's signing name, from its own model (`sigv4Name: resource-explorer-2`,
/// which is also its `awsService.arnNamespace` and its endpoint prefix). It speaks `restJson1`,
/// so its calls ride on [`call_rest_json_named`], each on the URI its own operation's `@http`
/// binding declares, naming the operation so a refusal is reported the way that service's own
/// SDK raises it.
pub(in crate::state) const RESOURCE_EXPLORER_SIGNING_NAME: &str = "resource-explorer-2";

/// The `<type>` segment each resource's ARN carries, as that service builds one
/// (`index/<uuid>`, `view/<name>/<uuid>`).
pub(in crate::state) const INDEX_ARN_PATH: &str = "index";
pub(in crate::state) const VIEW_ARN_PATH: &str = "view";

/// The URI bindings of the calls these arms make, each the `@http` binding of that service's
/// own operation (`smithy_query(query="digest")` of its model): every one of them a `POST` on a
/// collection named after the operation, beside the tag plane's own `/tags/{resourceArn}`.
const CREATE_INDEX_URI: &str = "/CreateIndex";
const GET_INDEX_URI: &str = "/GetIndex";
const DELETE_INDEX_URI: &str = "/DeleteIndex";
const UPDATE_INDEX_TYPE_URI: &str = "/UpdateIndexType";
const CREATE_VIEW_URI: &str = "/CreateView";
const GET_VIEW_URI: &str = "/GetView";
const UPDATE_VIEW_URI: &str = "/UpdateView";
const DELETE_VIEW_URI: &str = "/DeleteView";
const ASSOCIATE_DEFAULT_VIEW_URI: &str = "/AssociateDefaultView";
const DISASSOCIATE_DEFAULT_VIEW_URI: &str = "/DisassociateDefaultView";
const GET_DEFAULT_VIEW_URI: &str = "/GetDefaultView";
const TAGS_URI: &str = "/tags";

/// The operations these arms call, as Resource Explorer's own model names them.
const CREATE_INDEX: &str = "CreateIndex";
const GET_INDEX: &str = "GetIndex";
const DELETE_INDEX: &str = "DeleteIndex";
const UPDATE_INDEX_TYPE: &str = "UpdateIndexType";
const CREATE_VIEW: &str = "CreateView";
const GET_VIEW: &str = "GetView";
const UPDATE_VIEW: &str = "UpdateView";
const DELETE_VIEW: &str = "DeleteView";
const ASSOCIATE_DEFAULT_VIEW: &str = "AssociateDefaultView";
const DISASSOCIATE_DEFAULT_VIEW: &str = "DisassociateDefaultView";
const GET_DEFAULT_VIEW: &str = "GetDefaultView";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The error code that service answers for a resource it does not hold — the modelled 404 of
/// `GetIndex`, `GetView`, `DeleteIndex` and `DeleteView` — and the one it answers for an index
/// the Region already has, the modelled 409 of `CreateIndex`. Both judged on the CODE and never
/// on a message carrying the request's own values.
const RESOURCE_EXPLORER_NOT_FOUND: &str = "ResourceNotFoundException";
const RESOURCE_EXPLORER_CONFLICT: &str = "ConflictException";

/// The members these calls carry, each spelled as that service's own model spells it.
const ARN_MEMBER: &str = "Arn";
const TYPE_MEMBER: &str = "Type";
const STATE_MEMBER: &str = "State";
const TAGS_MEMBER: &str = "Tags";
const VIEW_MEMBER: &str = "View";
const VIEW_ARN_MEMBER: &str = "ViewArn";
const VIEW_NAME_MEMBER: &str = "ViewName";
const SCOPE_MEMBER: &str = "Scope";
const FILTERS_MEMBER: &str = "Filters";
const INCLUDED_PROPERTIES_MEMBER: &str = "IncludedProperties";
const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// How many characters the `@idempotencyToken` these creates carry holds, derived from the
/// resource's own computed physical id so a retry of the same deployment of the same
/// declaration asks for the resource that create already made rather than conflicting with it.
const CLIENT_TOKEN_CHARS: usize = 32;

/// The `IndexState` values these arms read: the one an index is usable in, the two it is
/// still settling in, and the two a torn-down index is in.
const INDEX_ACTIVE: &str = "ACTIVE";
const INDEX_CREATING: &str = "CREATING";
const INDEX_UPDATING: &str = "UPDATING";

/// The `IndexType` an index is in when nothing has promoted it: "this operation creates only a
/// local index" (`CreateIndex`'s own documentation), which is also the type a declaration that
/// states none leaves it at.
pub(in crate::state) const LOCAL_INDEX_TYPE: &str = "LOCAL";

/// The attribute `Ref` resolves to for an INDEX and the state it publishes beside it, as that
/// type's own "Return values" section publishes them — in the SORTED order a resource's own
/// attribute map holds them in.
const INDEX_ATTRIBUTES: &[&str] = &[ARN_MEMBER, INDEX_STATE_ATTRIBUTE];

/// The attribute an index publishes that service's own `IndexState` under. It is NOT the member
/// name on the wire (`State`), so the two are read apart.
const INDEX_STATE_ATTRIBUTE: &str = "IndexState";

/// The one attribute a VIEW publishes: the `ViewArn` that service minted, which is also what
/// the type's `Ref` returns.
const VIEW_ATTRIBUTES: &[&str] = &[VIEW_ARN_MEMBER];

/// The one attribute a DEFAULT-VIEW ASSOCIATION publishes: "the unique identifier of the
/// principal for which the specified view is the default", which is the account this emulator
/// mints — and what that type's `Ref` returns.
const ASSOCIATED_PRINCIPAL_ATTRIBUTE: &str = "AssociatedAwsPrincipal";
const DEFAULT_VIEW_ASSOCIATION_ATTRIBUTES: &[&str] = &[ASSOCIATED_PRINCIPAL_ATTRIBUTE];

/// The attribute names a resource of `resource` publishes.
pub(in crate::state) fn published_attributes(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Index => INDEX_ATTRIBUTES,
        Resource::View => VIEW_ATTRIBUTES,
        Resource::DefaultViewAssociation => DEFAULT_VIEW_ASSOCIATION_ATTRIBUTES,
    }
}

/// [`published_attributes`] keyed by the resource TYPE, for the catalogue of what each
/// published type's schema declares ([`crate::state::template::published_attribute_names`]):
/// `None` for a type that is not one of this family's, which is the answer that catalogue falls
/// through on.
pub(in crate::state) fn resource_explorer_attribute_names(
    resource_type: &str,
) -> Option<&'static [&'static str]> {
    resource_of(resource_type).map(published_attributes)
}

/// The declared properties this layer applies, per type: a property no arm maps onto the owning
/// call's request is refused rather than dropped silently ([`refuse_unmapped_properties`]).
fn published_properties(resource: Resource) -> &'static [&'static str] {
    match resource {
        Resource::Index => &[TYPE_MEMBER, TAGS_MEMBER],
        Resource::View => &[
            VIEW_NAME_MEMBER,
            FILTERS_MEMBER,
            INCLUDED_PROPERTIES_MEMBER,
            SCOPE_MEMBER,
            TAGS_MEMBER,
        ],
        Resource::DefaultViewAssociation => &[VIEW_ARN_MEMBER],
    }
}

/// The properties `CreateView` takes as members of the same name — every published property but
/// the view's own NAME, which travels from the resource's identity, and its tags, which travel
/// as the map that call's `Tags` member takes.
const VIEW_CREATE_MEMBERS: &[(&str, &str)] = &[
    (FILTERS_MEMBER, FILTERS_MEMBER),
    (INCLUDED_PROPERTIES_MEMBER, INCLUDED_PROPERTIES_MEMBER),
    (SCOPE_MEMBER, SCOPE_MEMBER),
];

/// The members `UpdateView` takes of those: the filter document and the included properties.
/// A view's `Scope` is no member of that call at all, and neither is its name, so a declaration
/// that changes either replaces the view.
const VIEW_UPDATABLE_MEMBERS: &[(&str, &str)] = &[
    (FILTERS_MEMBER, FILTERS_MEMBER),
    (INCLUDED_PROPERTIES_MEMBER, INCLUDED_PROPERTIES_MEMBER),
];

/// The ARN of the Region's index, as that service mints one, with `resource_id` standing in for
/// the identifier only it can assign.
pub(in crate::state) fn index_arn(region: &str, resource_id: &str) -> String {
    ::emulator_server::emulator_arn(
        RESOURCE_EXPLORER_SIGNING_NAME,
        region,
        &format!("{INDEX_ARN_PATH}/{resource_id}"),
    )
}

/// The ARN of one view, as that service mints one: the view's own NAME and then the identifier
/// only it can assign.
pub(in crate::state) fn view_arn(region: &str, name: &str, resource_id: &str) -> String {
    ::emulator_server::emulator_arn(
        RESOURCE_EXPLORER_SIGNING_NAME,
        region,
        &format!("{VIEW_ARN_PATH}/{name}/{resource_id}"),
    )
}

/// The NAME a view's ARN carries: the segment between the `view/` path and the identifier that
/// service assigned.
///
/// Read off the identifier rather than off the declaration, so the create, the update and the
/// drift read all address the same view. An identifier carrying no such path is passed through
/// as it came, which the owning operation's own validation is what refuses.
fn view_name_of(view_arn: &str) -> &str {
    let path = view_arn.rsplit(':').next().unwrap_or(view_arn);
    match path.strip_prefix(&format!("{VIEW_ARN_PATH}/")) {
        Some(rest) => rest.split('/').next().unwrap_or(rest),
        None => path,
    }
}

/// Create the resource one of these three types declares, in Resource Explorer itself — so a
/// client that deployed the stack reads the index back through that service's own `GetIndex`,
/// the view through its `GetView`, and the Region's default through its `GetDefaultView`.
///
/// Each declaration IS the request: the index's tags are `CreateIndex`'s own `Tags` map beside
/// the ones CloudFormation gives the resource, the view's filters, included properties and
/// scope are `CreateView`'s own members under the same names, and the association's `ViewArn`
/// is `AssociateDefaultView`'s one member. What identifies the index and the view is read off
/// that service's own answer, never recomputed here.
pub(super) async fn create_resource_explorer_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, published_properties(resource_kind))?;
    match resource_kind {
        Resource::Index => create_index(ctx, region, resource, propagated).await,
        Resource::View => create_view(ctx, region, resource, propagated).await,
        Resource::DefaultViewAssociation => associate_default_view(ctx, region, resource).await,
    }
}

/// Turn Resource Explorer on in the Region the stack is deploying into, through that service's
/// own `CreateIndex`, and promote the index where the declaration asks for an `AGGREGATOR`.
///
/// "You can create only one index in a Region", so a Region that already holds one answers that
/// create's modelled conflict — and the index the declaration asks for is that one: this arm
/// adopts it rather than failing the resource, exactly as a client that found the Region already
/// turned on would go on using the index it has. An adopted index carries whatever tags it
/// already had, so the set this deployment gives the resource is reconciled onto it through that
/// service's own tag plane ([`reconcile_tags`]), which is the same set the create's own `Tags`
/// member would have applied. The ARN is read off whichever of the two answers carried it, since
/// only that service can assign it.
async fn create_index(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    let desired = tags_of(&resource.properties, propagated);
    let tags = tags_as_map(&desired);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let (answered, adopted) = match call_resource_explorer(
        ctx,
        region,
        CREATE_INDEX,
        CREATE_INDEX_URI,
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(answered) => (answered, false),
        // The Region already holds its one index, which is the index this declaration names.
        Err(refusal) if refusal.code == RESOURCE_EXPLORER_CONFLICT => {
            match reported_index(ctx, region).await? {
                Some(index) => (index, true),
                None => return Err(refusal),
            }
        }
        Err(refusal) => return Err(refusal),
    };
    let Some(arn) = reported_text(&answered, ARN_MEMBER) else {
        // The create answered 2xx without the ARN its output models. Nothing addresses an index
        // by an identity nothing assigned, so this is reported as a failure rather than
        // recorded as a resource with a physical id this module invented.
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_INDEX} answered no {ARN_MEMBER}"),
        });
    };
    if adopted {
        reconcile_tags(
            ctx,
            region,
            &arn,
            &reported_tag_map(&answered, TAGS_MEMBER),
            &desired,
        )
        .await?;
    }
    // `CreateIndex` "creates only a local index" and answers no type member at all, so a fresh
    // create is LOCAL; an ADOPTED index is whatever that service reports it as.
    let held = if adopted {
        reported_text(&answered, TYPE_MEMBER)
    } else {
        Some(LOCAL_INDEX_TYPE.to_string())
    };
    apply_declared_index_type(ctx, region, &arn, held.as_deref(), &resource.properties).await?;
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: index_attributes(&arn, reported_index(ctx, region).await?.as_ref()),
    })
}

/// Set the `Type` a declaration asks for on the index that exists, through `UpdateIndexType` —
/// the one call that switches an index between `LOCAL` and `AGGREGATOR`, since `CreateIndex`
/// "creates only a local index" and takes no type member at all.
///
/// `held` is the type that service reports for the index now, so nothing is asked of it for an
/// index that is already the type the declaration states — which is the whole of what a `LOCAL`
/// declaration asks of a freshly created index — while an index this arm ADOPTED is brought to
/// the declared type like any other. A declaration stating none asks for nothing at all. The
/// account's one-aggregator rule and the documented wait after a demotion are that service's own
/// refusals, which fail the resource rather than being reported as applied by nothing.
async fn apply_declared_index_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    held: Option<&str>,
    properties: &Value,
) -> Result<(), Refusal> {
    let Some(declared) = properties.get(TYPE_MEMBER).and_then(Value::as_str) else {
        return Ok(());
    };
    if held == Some(declared) {
        return Ok(());
    }
    update_index_type(ctx, region, arn, declared).await
}

/// `UpdateIndexType` on the index at `arn`, asking for `index_type`.
async fn update_index_type(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    index_type: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(ARN_MEMBER.to_string(), Value::String(arn.to_string()));
    request.insert(
        TYPE_MEMBER.to_string(),
        Value::String(index_type.to_string()),
    );
    call_resource_explorer(
        ctx,
        region,
        UPDATE_INDEX_TYPE,
        UPDATE_INDEX_TYPE_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(())
}

/// Create the view an `AWS::ResourceExplorer2::View` declares, through that service's own
/// `CreateView`.
///
/// The view is created under the name the naming rules settled on — the declaration's own
/// `ViewName`, which this resource's stand-in identity carries inside it ([`view_name_of`]) —
/// with the filter document, the included properties and the scope the declaration states, and
/// the tags CloudFormation gives the resource beside the declaration's own. What identifies it
/// is the `ViewArn` that service minted, read off its own answer.
async fn create_view(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = Map::new();
    request.insert(
        VIEW_NAME_MEMBER.to_string(),
        Value::String(view_name_of(&resource.physical_resource_id).to_string()),
    );
    if let Some(properties) = resource.properties.as_object() {
        copy_members(properties, VIEW_CREATE_MEMBERS, &mut request);
    }
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }
    request.insert(
        CLIENT_TOKEN_MEMBER.to_string(),
        Value::String(client_token(resource)),
    );
    let answered = call_resource_explorer(
        ctx,
        region,
        CREATE_VIEW,
        CREATE_VIEW_URI,
        Some(&Value::Object(request)),
    )
    .await?;
    let Some(arn) = answered
        .get(VIEW_MEMBER)
        .and_then(|view| reported_text(view, VIEW_ARN_MEMBER))
    else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!("{CREATE_VIEW} answered no {VIEW_ARN_MEMBER}"),
        });
    };
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: [(VIEW_ARN_MEMBER.to_string(), arn)].into_iter().collect(),
    })
}

/// Point the Region's default view at the view an `AWS::ResourceExplorer2::DefaultViewAssociation`
/// declares, through that service's own `AssociateDefaultView`.
///
/// That call MOVES the Region's one pointer rather than creating a resource of its own, so the
/// resource's identity is the principal the view is the default for — the account this emulator
/// mints — which is what the type's `Ref` returns. A view that service does not hold, or one in
/// another Region, is its own refusal.
async fn associate_default_view(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    let Some(declared) = declared_view_arn(&resource.properties) else {
        return Err(Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "{RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION} declares no {VIEW_ARN_MEMBER}"
            ),
        });
    };
    call_resource_explorer(
        ctx,
        region,
        ASSOCIATE_DEFAULT_VIEW,
        ASSOCIATE_DEFAULT_VIEW_URI,
        Some(&view_handle(&declared)),
    )
    .await?;
    let principal = ::emulator_server::emulator_account_id().to_string();
    Ok(Created {
        physical_resource_id: Some(principal.clone()),
        attributes: [(ASSOCIATED_PRINCIPAL_ATTRIBUTE.to_string(), principal)]
            .into_iter()
            .collect(),
    })
}

/// Whether Resource Explorer has finished building the resource a stack created.
///
/// Only an INDEX has work to wait on: `CreateIndex` answers it `CREATING` — "Resource Explorer
/// is creating the index" (`IndexState$CREATING`), the state in which it has not finished
/// discovering the Region's resources — and a promotion to `AGGREGATOR` answers it `UPDATING`,
/// so the resource is held open until that service reports it [`INDEX_ACTIVE`]. An index that
/// service no longer holds is in the position nothing is left to create it in, and a state
/// outside the three is one no wait brings a NEW index into.
///
/// A view and a default-view association report no state at all and are usable as their calls
/// answer, so nothing is asked of that service for either.
pub(super) async fn resource_explorer_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    if resource_kind != Resource::Index {
        return Ok(Readiness::Ready);
    }
    let Some(index) = reported_index(ctx, region).await? else {
        return Ok(Readiness::Failed(format!(
            "Resource Explorer holds no index {physical_resource_id} in Region {region}"
        )));
    };
    let state = reported_text(&index, STATE_MEMBER).unwrap_or_default();
    if state == INDEX_ACTIVE {
        return Ok(Readiness::Ready);
    }
    if state == INDEX_CREATING || state == INDEX_UPDATING {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "Resource Explorer reports the index {physical_resource_id} in state {state}"
    )))
}

/// The attributes Resource Explorer publishes for the resource NOW THAT IT IS UP: an index's
/// own state, which its create answered as `CREATING` and a promotion as `UPDATING`, read off
/// that service's own report of the index. The other two types publish only values their own
/// calls already answered, so neither has anything to read again.
pub(super) async fn resource_explorer_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    if resource_kind != Resource::Index {
        return Ok(BTreeMap::new());
    }
    Ok(index_attributes(
        physical_resource_id,
        reported_index(ctx, region).await?.as_ref(),
    ))
}

/// Apply a CHANGED declaration to the resource the stack already created, through the one call
/// of that service that changes a resource of the type where it stands:
///
/// * an index's `Type` is `UpdateIndexType`, the one call that switches an index between
///   `LOCAL` and `AGGREGATOR`;
/// * a view's `Filters` and `IncludedProperties` are `UpdateView`, which "modifies some of the
///   details of a view"; its `Scope` and its name are members of neither call, so a declaration
///   that changes either replaces the view instead of reaching here;
/// * an association's `ViewArn` is `AssociateDefaultView` again, which MOVES the Region's
///   pointer — the same call that put it where it is.
pub(super) async fn update_resource_explorer_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties_of(
        &resource.resource_type,
        declared,
        published_properties(resource_kind),
    )?;
    match resource_kind {
        Resource::Index => {
            // The index's `Type` is its one changeable property: a deployment that changed only
            // the tags asks nothing of `UpdateIndexType`, since the index is already the type the
            // declaration states, and the tags are reconciled through the tag plane
            // ([`retag_resource_explorer_resource`]).
            let held = reported_index(ctx, region).await?;
            apply_declared_index_type(
                ctx,
                region,
                &resource.physical_resource_id,
                held.as_ref()
                    .and_then(|index| reported_text(index, TYPE_MEMBER))
                    .as_deref(),
                declared,
            )
            .await?;
            Ok(Created::attributes(index_attributes(
                &resource.physical_resource_id,
                reported_index(ctx, region).await?.as_ref(),
            )))
        }
        Resource::View => {
            let mut request = Map::new();
            request.insert(
                VIEW_ARN_MEMBER.to_string(),
                Value::String(resource.physical_resource_id.clone()),
            );
            if let Some(properties) = declared.as_object() {
                copy_members(properties, VIEW_UPDATABLE_MEMBERS, &mut request);
            }
            call_resource_explorer(
                ctx,
                region,
                UPDATE_VIEW,
                UPDATE_VIEW_URI,
                Some(&Value::Object(request)),
            )
            .await?;
            Ok(Created::attributes(
                [(
                    VIEW_ARN_MEMBER.to_string(),
                    resource.physical_resource_id.clone(),
                )]
                .into_iter()
                .collect(),
            ))
        }
        Resource::DefaultViewAssociation => {
            let Some(view) = declared_view_arn(declared) else {
                return Err(Refusal {
                    code: UNIDENTIFIED_FAILURE.to_string(),
                    message: format!(
                        "{RESOURCE_EXPLORER_DEFAULT_VIEW_ASSOCIATION} declares no \
                         {VIEW_ARN_MEMBER}"
                    ),
                });
            };
            call_resource_explorer(
                ctx,
                region,
                ASSOCIATE_DEFAULT_VIEW,
                ASSOCIATE_DEFAULT_VIEW_URI,
                Some(&view_handle(&view)),
            )
            .await?;
            Ok(Created::attributes(
                [(
                    ASSOCIATED_PRINCIPAL_ATTRIBUTE.to_string(),
                    resource.physical_resource_id.clone(),
                )]
                .into_iter()
                .collect(),
            ))
        }
    }
}

/// Bring the tags of the index or view a resource record names to the ones this deployment gives
/// it, through that service's own `TagResource` and `UntagResource`.
///
/// Each create's `Tags` map applies to the resource that call makes and to none that already
/// exists, and neither `UpdateIndexType` nor `UpdateView` carries a tag member at all — so this
/// is where the set either is to end up carrying is reconciled, and a key a later deployment no
/// longer declares comes off the live resource. Where the two already agree nothing is called,
/// which is what makes this safe to ask on every deployment.
///
/// A DEFAULT-VIEW ASSOCIATION publishes no `Tags` property: it is the Region's pointer rather
/// than a taggable resource, so nothing is asked of that service about one.
pub(super) async fn retag_resource_explorer_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    let held = match resource_kind {
        Resource::Index => match reported_index(ctx, region).await? {
            Some(index) => reported_tag_map(&index, TAGS_MEMBER),
            None => return Ok(()),
        },
        Resource::View => match reported_view(ctx, region, &resource.physical_resource_id).await? {
            Some(answered) => reported_tag_map(&answered, TAGS_MEMBER),
            None => return Ok(()),
        },
        Resource::DefaultViewAssociation => return Ok(()),
    };
    let desired = tags_of(declared, propagated);
    reconcile_tags(
        ctx,
        region,
        &resource.physical_resource_id,
        &held,
        &desired,
    )
    .await
}

/// Bring the tags of the Resource Explorer resource at `arn` from `held` to `desired`, through
/// that service's own `TagResource` and `UntagResource`.
///
/// The ONE place either half is applied, so the arm that reconciles a carried-forward resource
/// and the one that adopts the Region's existing index write the same two calls. Where the two
/// sets already agree nothing is called at all ([`tag_delta`] yields two empty halves), which is
/// what makes this safe to ask on every deployment.
async fn reconcile_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
    held: &[(String, String)],
    desired: &[(String, String)],
) -> Result<(), Refusal> {
    let (added, removed) = tag_delta(held, desired);
    let uri = tags_uri(arn);
    if !added.is_empty() {
        call_resource_explorer_on(
            ctx,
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
        // `tagKeys` is an `@httpQuery` LIST, which travels as the parameter repeated once per
        // key rather than as one joined value.
        let keys = removed
            .iter()
            .map(|key| format!("tagKeys={}", percent_encoded(key)))
            .collect::<Vec<String>>()
            .join("&");
        call_resource_explorer_on(
            ctx,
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

/// Remove the resource a stack created, by the identity it was created under:
///
/// * an index by the `Arn` `DeleteIndex` takes, which "deletes the specified index and turns off
///   Resource Explorer in the specified Amazon Web Services Region". That call ANSWERS the index
///   `DELETING` and Resource Explorer finishes dropping the Region's content on its own clock,
///   which is the state a client reads the index in straight after the stack is gone — so the
///   resource's deletion is reported as the call answers rather than held open on that service's
///   own tear-down;
/// * a view by the `ViewArn` `DeleteView` takes;
/// * a default-view association by CLEARING the Region's pointer with `DisassociateDefaultView`
///   — "after you call this operation, the affected Amazon Web Services Region no longer has a
///   default view" — and only while the pointer still names the view this resource associated,
///   so a stack whose association another one has since moved leaves that one where it is.
///
/// A resource that service no longer holds (its modelled 404, judged on the CODE) is already in
/// the state the delete asks for.
pub(super) async fn delete_resource_explorer_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let physical_resource_id = resource.physical_resource_id.as_str();
    let (operation, uri, body) = match resource_kind {
        Resource::Index => {
            let mut request = Map::new();
            request.insert(
                ARN_MEMBER.to_string(),
                Value::String(physical_resource_id.to_string()),
            );
            (DELETE_INDEX, DELETE_INDEX_URI, Some(Value::Object(request)))
        }
        Resource::View => (
            DELETE_VIEW,
            DELETE_VIEW_URI,
            Some(view_handle(physical_resource_id)),
        ),
        Resource::DefaultViewAssociation => {
            let declared = declared_view_arn(&resource.properties);
            let pointed_at = reported_default_view(ctx, region).await?;
            if declared.is_some() && declared != pointed_at {
                return Ok(());
            }
            (
                DISASSOCIATE_DEFAULT_VIEW,
                DISASSOCIATE_DEFAULT_VIEW_URI,
                None,
            )
        }
    };
    match call_resource_explorer(ctx, region, operation, uri, body.as_ref()).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_EXPLORER_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as Resource Explorer reports it, for drift detection: that
/// service's own read of the index, the view or the Region's default, each addressed the way
/// its own API addresses one. A resource that read no longer holds was deleted, which is what
/// `None` reports.
pub(super) async fn describe_resource_explorer_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match resource_kind {
        Resource::Index => {
            let Some(index) = reported_index(ctx, region).await? else {
                return Ok(None);
            };
            Ok(Some(reported_as_properties(
                &index,
                &[(TYPE_MEMBER, TYPE_MEMBER)],
            )))
        }
        Resource::View => {
            let Some(answered) = reported_view(ctx, region, physical_resource_id).await? else {
                return Ok(None);
            };
            let Some(view) = answered.get(VIEW_MEMBER) else {
                return Ok(Some(Value::Object(Map::new())));
            };
            Ok(Some(reported_as_properties(
                view,
                &[
                    (VIEW_NAME_MEMBER, VIEW_NAME_MEMBER),
                    (SCOPE_MEMBER, SCOPE_MEMBER),
                    (FILTERS_MEMBER, FILTERS_MEMBER),
                    (INCLUDED_PROPERTIES_MEMBER, INCLUDED_PROPERTIES_MEMBER),
                ],
            )))
        }
        // The Region's pointer is the whole of this resource: a Region that no longer has a
        // default view no longer holds it, and one that has another view's is the drift.
        Resource::DefaultViewAssociation => match reported_default_view(ctx, region).await? {
            Some(view) => Ok(Some(Value::Object(
                [(VIEW_ARN_MEMBER.to_string(), Value::String(view))]
                    .into_iter()
                    .collect(),
            ))),
            None => Ok(None),
        },
    }
}

/// What Resource Explorer reports for the Region's index, or `None` for a Region it holds none
/// in ([`RESOURCE_EXPLORER_NOT_FOUND`], judged on the CODE).
///
/// `GetIndex` takes no input at all: the index it reports is the one of "the Amazon Web Services
/// Region in which you invoke the operation", which is the Region this deployment is signing
/// for.
async fn reported_index(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<Value>, Refusal> {
    match call_resource_explorer(ctx, region, GET_INDEX, GET_INDEX_URI, None).await {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == RESOURCE_EXPLORER_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// What Resource Explorer answers for ONE view, by the `ViewArn` it minted, or `None` for a view
/// it no longer holds.
async fn reported_view(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    view_arn: &str,
) -> Result<Option<Value>, Refusal> {
    match call_resource_explorer(ctx, region, GET_VIEW, GET_VIEW_URI, Some(&view_handle(view_arn)))
        .await
    {
        Ok(answered) => Ok(Some(answered)),
        Err(refusal) if refusal.code == RESOURCE_EXPLORER_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The view the Region's default points at, or `None` for a Region whose pointer is clear.
///
/// `GetDefaultView` answers 200 with no `ViewArn` for a Region that has no default, so the
/// absence of the member is the answer rather than a refusal.
async fn reported_default_view(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Result<Option<String>, Refusal> {
    match call_resource_explorer(ctx, region, GET_DEFAULT_VIEW, GET_DEFAULT_VIEW_URI, None).await {
        Ok(answered) => Ok(reported_text(&answered, VIEW_ARN_MEMBER)),
        Err(refusal) if refusal.code == RESOURCE_EXPLORER_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The attributes an INDEX publishes: the ARN that service minted — the resource's own physical
/// id — and the state it reports the index in, read off its own report rather than recomputed.
///
/// A Region that service reports no index for gives only the ARN, so the resource keeps the
/// stand-in the naming rules computed for its state rather than taking an empty value.
fn index_attributes(arn: &str, reported: Option<&Value>) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(ARN_MEMBER.to_string(), arn.to_string());
    if let Some(state) = reported.and_then(|index| reported_text(index, STATE_MEMBER)) {
        attributes.insert(INDEX_STATE_ATTRIBUTE.to_string(), state);
    }
    attributes
}

/// The `ViewArn` a declaration states, as the text it states it as.
fn declared_view_arn(properties: &Value) -> Option<String> {
    properties
        .get(VIEW_ARN_MEMBER)
        .map(attribute_text)
        .filter(|declared| !declared.is_empty())
}

/// The request a call on one view is addressed by: the one member every such call takes.
fn view_handle(view_arn: &str) -> Value {
    Value::Object(
        [(
            VIEW_ARN_MEMBER.to_string(),
            Value::String(view_arn.to_string()),
        )]
        .into_iter()
        .collect(),
    )
}

/// The URI the tags of ONE Resource Explorer resource are addressed at: the tag plane's own
/// collection and the `resourceArn` label escaped as a single path segment, so an ARN's own `:`
/// and `/` address one resource rather than another path.
fn tags_uri(resource_arn: &str) -> String {
    format!("{TAGS_URI}/{}", percent_encoded(resource_arn))
}

/// The `@idempotencyToken` the CREATE of one of these resources carries:
/// [`CLIENT_TOKEN_CHARS`] characters derived from the resource's own computed physical id, which
/// is a function of the stack and the resource's logical id — so the same declaration of the
/// same stack asks for the resource that create already made rather than conflicting with it.
fn client_token(resource: &StoredResource) -> String {
    crate::state::stable_identifier_digits(&resource.physical_resource_id, CLIENT_TOKEN_CHARS)
}

/// Call one Resource Explorer operation in process, on the `restJson1` wire that service
/// publishes — every one of them a `POST` on the collection its `@http` binding names.
async fn call_resource_explorer(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_resource_explorer_on(ctx, region, operation, "POST", uri, body).await
}

/// [`call_resource_explorer`] for the tag plane, whose two writes bind a method of their own
/// (`POST`/`DELETE /tags/{resourceArn}`).
async fn call_resource_explorer_on(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    method: &'static str,
    uri: &str,
    body: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        RESOURCE_EXPLORER_SIGNING_NAME,
        region,
        operation,
        method,
        uri,
        body,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every type this file registers is BOTH recognised at submit and provisioned, so a
    /// template declaring one is admitted and the stack really creates it.
    #[test]
    fn every_registered_type_is_recognised_and_provisioned() {
        for resource_type in EVERY_RESOURCE_EXPLORER_TYPE {
            assert!(
                crate::state::resource_types::is_recognized(resource_type),
                "case {resource_type:?}: expected the catalogue of recognised types to publish \
                 it, got a type a template may not declare"
            );
            assert!(
                crate::state::template::IMPLEMENTED_RESOURCE_TYPES.contains(resource_type),
                "case {resource_type:?}: expected the catalogue of provisioned types to carry \
                 it, got a declared-only type"
            );
            assert!(
                resource_of(resource_type).is_some(),
                "case {resource_type:?}: expected this file to resolve it to a resource, got none"
            );
            assert!(
                crate::state::provisioner::provisioner_for(resource_type).is_some(),
                "case {resource_type:?}: expected an owning provisioner, got a declared-only type"
            );
        }
    }

    /// The names a type publishes are exactly the attributes these arms report, in the sorted
    /// order a resource's attribute map holds them — so the catalogue the registry serves and
    /// the attributes a resource really answers cannot drift apart.
    #[test]
    fn published_attributes_are_sorted() {
        for resource in [
            Resource::Index,
            Resource::View,
            Resource::DefaultViewAssociation,
        ] {
            let published = published_attributes(resource);
            let mut sorted = published.to_vec();
            sorted.sort_unstable();
            assert_eq!(
                published, sorted,
                "case {resource:?}: expected the sorted order a resource's attribute map holds \
                 them in, got {published:?}"
            );
        }
    }

    /// An index's state is the one that service reports, and a Region it reports no index for
    /// leaves the attribute alone rather than publishing an empty state.
    #[test]
    fn the_index_state_is_read_off_the_owning_service() {
        let arn = index_arn("us-west-2", "11111111-2222-8333-8444-555555555555");
        let rows: &[(&str, Option<Value>, Option<&str>)] = &[
            (
                "an index that service reports ACTIVE",
                Some(::serde_json::json!({ STATE_MEMBER: INDEX_ACTIVE })),
                Some(INDEX_ACTIVE),
            ),
            (
                "an index still CREATING",
                Some(::serde_json::json!({ STATE_MEMBER: INDEX_CREATING })),
                Some(INDEX_CREATING),
            ),
            ("no report at all", None, None),
            (
                "a report carrying no state",
                Some(::serde_json::json!({ ARN_MEMBER: "arn:aws:resource-explorer-2:::index/x" })),
                None,
            ),
        ];
        for (case, reported, expected) in rows {
            let attributes = index_attributes(&arn, reported.as_ref());
            assert_eq!(
                attributes.get(ARN_MEMBER).map(String::as_str),
                Some(arn.as_str()),
                "case {case:?}: expected the ARN that service minted, got {attributes:?}"
            );
            assert_eq!(
                attributes.get(INDEX_STATE_ATTRIBUTE).map(String::as_str),
                *expected,
                "case {case:?}: expected {expected:?}, got {attributes:?}"
            );
        }
    }

    /// A view's own name is read out of the ARN that service minted, whichever Region and
    /// identifier that ARN carries — and an identifier carrying no such path is passed through.
    #[test]
    fn the_view_name_is_read_out_of_the_identifier() {
        let rows: &[(&str, &str, &str)] = &[
            (
                "a view ARN",
                "arn:aws:resource-explorer-2:us-west-2:000000000000:view/team/\
                 11111111-2222-8333-8444-555555555555",
                "team",
            ),
            (
                "a view ARN in another Region",
                "arn:aws:resource-explorer-2:eu-west-1:000000000000:view/all-resources/\
                 99999999-2222-8333-8444-555555555555",
                "all-resources",
            ),
            ("an identifier carrying no resource path", "bare-name", "bare-name"),
        ];
        for (case, identifier, expected) in rows {
            let actual = view_name_of(identifier);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The ARN forms these arms build are the ones that service mints, for a Region and an
    /// identifier of either resource.
    #[test]
    fn the_arn_forms_are_the_ones_the_owning_service_mints() {
        let id = "11111111-2222-8333-8444-555555555555";
        let index = index_arn("us-west-2", id);
        assert!(
            index.ends_with(&format!(":{INDEX_ARN_PATH}/{id}")),
            "case \"an index ARN\": expected the index path and the identifier, got {index:?}"
        );
        let view = view_arn("us-west-2", "team", id);
        assert!(
            view.ends_with(&format!(":{VIEW_ARN_PATH}/team/{id}")),
            "case \"a view ARN\": expected the view path, the name and the identifier, got \
             {view:?}"
        );
        assert_eq!(
            view_name_of(&view),
            "team",
            "case \"round trip\": expected the name the ARN was built from, got {:?}",
            view_name_of(&view)
        );
    }
}
