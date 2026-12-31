// SPDX-License-Identifier: CC0-1.0

//! How the store RESOLVES one stored record from the identifiers a request addresses it
//! by, lists a collection of them in creation order, and mints the identifier a new one
//! is stored under.
//!
//! Moved out of the parent module verbatim, so every name still reaches a handler as
//! `crate::state::…`: the parent declares the records, and this is the one place a request's
//! identifiers are turned into a borrow of the record they name.

use super::*;

impl ComAmazonawsApigatewayBackplanecontrolserviceState {
    /// Mint a fresh id of the shape API Gateway assigns a record the ACCOUNT holds under a
    /// name of the whole service's — a `RestApi`, an `ApiKey`, and the root resource a
    /// `RestApi` is created with — ten lowercase alphanumeric characters.
    ///
    /// Every id is DRAWN character by character ([`identifier::drawn_id`]), so it is a
    /// function of nothing a caller can see: not of this record, not of how many records
    /// were created before it. The caller keeps it by storing it with the record.
    pub fn mint_id(&mut self) -> String {
        identifier::drawn_id(identifier::ACCOUNT_RECORD_ID_LEN)
    }

    /// Mint a fresh id of the shape API Gateway assigns a record it addresses by that record's
    /// own SHORT handle — a `Resource`, a `Model`, a `Deployment`, an `Authorizer`, a
    /// `RequestValidator` or a `DocumentationPart` of one REST API, and a `ClientCertificate`
    /// or a `UsagePlan` of the account — six lowercase alphanumeric characters; see
    /// [`Self::mint_id`] for how an id is drawn.
    ///
    /// The width belongs to the record KIND, not to the operation that creates it or to the
    /// parent it hangs under: a model an import materialises is minted here exactly as
    /// `CreateModel` mints one, and a usage plan — which the account holds, not one API — is
    /// minted here because that is the width API Gateway publishes a usage plan's id at.
    pub fn mint_sub_resource_id(&mut self) -> String {
        identifier::drawn_id(identifier::SUB_RESOURCE_ID_LEN)
    }

    /// The next creation rank. Stamped on a record when it is created, so a listing
    /// reports creation order even though the records are keyed by id.
    pub fn next_sequence(&mut self) -> u64 {
        self.sequence_counter = self.sequence_counter.wrapping_add(1);
        self.sequence_counter
    }

    /// Mint `count` ids for records the ACCOUNT holds at once, the way
    /// [`Self::reserve_sub_resource_ids`] mints a batch for records held under a parent:
    /// each id in the batch names one of those records, so they are drawn distinct from one
    /// another; see [`Self::mint_id`] for the width.
    pub fn reserve_ids(&mut self, count: usize) -> Vec<String> {
        identifier::drawn_distinct_ids(identifier::ACCOUNT_RECORD_ID_LEN, count)
    }

    /// Mint `count` ids for records held UNDER an existing parent at once, so a handler that
    /// needs several can take the store lock once and then do its work — building a cloned
    /// resource tree, say — with the lock released; see [`Self::mint_sub_resource_id`].
    ///
    /// Each id in the batch names ONE of those records: the ids are drawn distinct from one
    /// another ([`identifier::drawn_distinct_ids`]), because two records handed the same id
    /// would be stored as one. A batch the draw could not fill comes back short, which the
    /// caller answers as a state it cannot serve.
    pub fn reserve_sub_resource_ids(&mut self, count: usize) -> Vec<String> {
        identifier::drawn_distinct_ids(identifier::SUB_RESOURCE_ID_LEN, count)
    }

    /// Drop every usage plan association that names `key_id`, answering how many plans
    /// stopped metering it.
    ///
    /// Called when an API key is DELETED: a key that no longer exists is metered by no
    /// plan, so its associations go with it rather than sitting in the plans for the life
    /// of the process. This is what keeps the association count bounded by the stores it
    /// joins ([`MAX_API_KEYS`] x [`MAX_USAGE_PLANS`]) rather than by request count.
    pub fn forget_api_key(&mut self, key_id: &str) -> usize {
        let mut unmetered = 0;
        for plan in self.usage_plans.values_mut() {
            if plan.keys.remove(key_id).is_some() {
                unmetered += 1;
            }
        }
        // The throttle accounting goes with the association: a key no plan meters has no
        // request rate to keep, and a key created later must not inherit this one's. The
        // quota accounting goes for the same reason: the requests a deleted key sent are
        // counted against no plan, and a key created later starts its periods empty.
        let metered_by_this_key = format!("/{key_id}");
        self.throttle_buckets
            .retain(|key, _| !key.ends_with(&metered_by_this_key));
        self.usage_logs
            .retain(|key, _| !key.ends_with(&metered_by_this_key));
        unmetered
    }

    /// Whether the usage plan `usage_plan_id`'s throttle admits one more request from the
    /// API key `key_id` at `now`, RECORDING the request it admits.
    ///
    /// This is the one place a usage plan's throttle is accounted, so the data plane and
    /// anything else that meters a request share one bucket per pair; a plan whose
    /// `throttle` declares no positive limit ([`declared_throttle_limits`]) is not metered
    /// at all and admits every request.
    pub fn throttle_admits(
        &mut self,
        usage_plan_id: &str,
        key_id: &str,
        limits: ThrottleLimits,
        now: ::std::time::Instant,
    ) -> bool {
        self.throttle_buckets
            .entry(metering_key(usage_plan_id, key_id))
            .or_insert_with(|| ThrottleBucket::full(limits, now))
            .admits(limits, now)
    }

    /// The documentation version a `(restApiId, documentationVersion)` pair addresses, or
    /// the message that pair is refused with.
    ///
    /// The pair is resolved as ONE lookup for the snapshot the request addresses, so the
    /// refusal reports the DOCUMENTATION VERSION — the record the URI's leaf label names —
    /// whether the snapshot is missing from a stored API or the API that would hold it is
    /// not stored either: a snapshot cannot exist without its API, so an unresolvable
    /// `restApiId` leaves the addressed version unresolvable too and is not reported as an
    /// API identifier failure. One copy for every operation addressed by that label, so the
    /// read, the update and the delete say the same thing about the same pair.
    pub fn documentation_version(
        &self,
        rest_api_id: &str,
        documentation_version: &str,
    ) -> Result<&DocumentationVersionEntry, String> {
        self.rest_apis
            .get(rest_api_id)
            .and_then(|api| api.documentation_versions.get(documentation_version))
            .ok_or_else(|| NO_SUCH_DOCUMENTATION_VERSION.to_string())
    }

    /// The stage a `(restApiId, stageName)` pair addresses, with the API that holds it, or
    /// the message that pair is refused with.
    ///
    /// The pair is resolved as ONE lookup for the stage the request addresses, the way
    /// [`Self::documentation_version`] resolves a snapshot: a stage cannot exist without
    /// its API, so an unresolvable `restApiId` leaves the addressed stage unresolvable too
    /// and the refusal reports the STAGE ([`NO_SUCH_STAGE`]) rather than the API identifier.
    /// The API is handed back beside the stage because a stage alone renders nothing: what
    /// a stage serves is a deployment of that API.
    pub fn api_and_stage(
        &self,
        rest_api_id: &str,
        stage_name: &str,
    ) -> Result<(&RestApiEntry, &StageEntry), String> {
        self.rest_apis
            .get(rest_api_id)
            .and_then(|api| api.stages.get(stage_name).map(|stage| (api, stage)))
            .ok_or_else(|| NO_SUCH_STAGE.to_string())
    }

    /// The same lookup as [`Self::api_and_stage`], for a call that WRITES on the stage it
    /// addresses — a cache flush, a patch.
    pub fn stage_mut(
        &mut self,
        rest_api_id: &str,
        stage_name: &str,
    ) -> Result<&mut StageEntry, String> {
        self.rest_apis
            .get_mut(rest_api_id)
            .and_then(|api| api.stages.get_mut(stage_name))
            .ok_or_else(|| NO_SUCH_STAGE.to_string())
    }

    /// The API a call addressed by a RESOURCE of it — or by a record hanging off that
    /// resource — names, or the message that address is refused with.
    ///
    /// A resource cannot exist without its API, so a `restApiId` that resolves to nothing
    /// leaves the resource the call addresses unresolvable too: the refusal reports the
    /// RESOURCE ([`NO_SUCH_RESOURCE`]) rather than the API identifier, the way a
    /// stage-addressed call reports the stage ([`Self::api_and_stage`]) and a snapshot's
    /// lookup reports the snapshot. The account-qualified identifier sentence
    /// ([`no_such_rest_api`]) belongs to a call whose own target IS the API — the record
    /// itself, a collection of it, or an API an input member references.
    ///
    /// The API is what is handed back, rather than the resource, because the records UNDER
    /// one — a method, its integration, their responses — are addressed through the same
    /// pair, and several of those calls read api-level state beside the resource.
    pub fn resource_api(&self, rest_api_id: &str) -> Result<&RestApiEntry, String> {
        self.rest_apis
            .get(rest_api_id)
            .ok_or_else(|| NO_SUCH_RESOURCE.to_string())
    }

    /// The same lookup as [`Self::resource_api`], for a call that WRITES under the resource
    /// it addresses.
    pub fn resource_api_mut(&mut self, rest_api_id: &str) -> Result<&mut RestApiEntry, String> {
        self.rest_apis
            .get_mut(rest_api_id)
            .ok_or_else(|| NO_SUCH_RESOURCE.to_string())
    }

    /// The resource a `(restApiId, resourceId)` pair addresses, or the message that pair is
    /// refused with.
    ///
    /// The pair is resolved as ONE lookup for the resource the request addresses — see
    /// [`Self::resource_api`] — so the refusal reports the RESOURCE whichever half of the
    /// pair resolves to nothing.
    pub fn resource(&self, rest_api_id: &str, resource_id: &str) -> Result<&ResourceEntry, String> {
        self.resource_api(rest_api_id)?
            .resources
            .get(resource_id)
            .ok_or_else(|| NO_SUCH_RESOURCE.to_string())
    }

    /// The same lookup as [`Self::resource`], for a call that WRITES under the resource it
    /// addresses — a method put on it, a child resource created under it.
    pub fn resource_mut(
        &mut self,
        rest_api_id: &str,
        resource_id: &str,
    ) -> Result<&mut ResourceEntry, String> {
        self.resource_api_mut(rest_api_id)?
            .resources
            .get_mut(resource_id)
            .ok_or_else(|| NO_SUCH_RESOURCE.to_string())
    }

    /// The API a call addressed by a DEPLOYMENT of it names, or the message that address is
    /// refused with.
    ///
    /// The same rule as [`Self::resource_api`]: a deployment cannot exist without its API, so
    /// a `restApiId` that resolves to nothing leaves the deployment the call addresses
    /// unresolvable too and the refusal reports the DEPLOYMENT
    /// ([`NO_SUCH_DEPLOYMENT`]) rather than the API identifier.
    pub fn deployment_api(&self, rest_api_id: &str) -> Result<&RestApiEntry, String> {
        self.rest_apis
            .get(rest_api_id)
            .ok_or_else(|| NO_SUCH_DEPLOYMENT.to_string())
    }

    /// The same lookup as [`Self::deployment_api`], for a call that WRITES on the deployment
    /// it addresses — a patch of it, its removal.
    pub fn deployment_api_mut(&mut self, rest_api_id: &str) -> Result<&mut RestApiEntry, String> {
        self.rest_apis
            .get_mut(rest_api_id)
            .ok_or_else(|| NO_SUCH_DEPLOYMENT.to_string())
    }

    /// The deployment a `(restApiId, deploymentId)` pair addresses, or the message that pair
    /// is refused with — resolved as ONE lookup, so the refusal reports the DEPLOYMENT
    /// whichever half of the pair resolves to nothing.
    pub fn deployment(
        &self,
        rest_api_id: &str,
        deployment_id: &str,
    ) -> Result<&DeploymentEntry, String> {
        self.deployment_api(rest_api_id)?
            .deployments
            .get(deployment_id)
            .ok_or_else(|| NO_SUCH_DEPLOYMENT.to_string())
    }

    /// The `UsagePlanKey` a `(usagePlanId, keyId)` pair addresses: the association held
    /// on the plan, paired with the API key record whose name and value the
    /// `UsagePlanKey` body reports.
    ///
    /// `None` when the plan holds no association for that key id, AND when it holds one
    /// whose API key is no longer stored. `DeleteApiKey` drops those associations itself
    /// (see [`ComAmazonawsApigatewayBackplanecontrolserviceState::forget_api_key`]), so
    /// the join is the invariant rather than the reclamation: no read can report a key
    /// that no longer exists. The two records are returned together because neither alone
    /// renders a `UsagePlanKey`.
    pub fn usage_plan_key(
        &self,
        usage_plan_id: &str,
        key_id: &str,
    ) -> Option<(&UsagePlanKeyEntry, &ApiKeyEntry)> {
        let entry = self.usage_plans.get(usage_plan_id)?.keys.get(key_id)?;
        let api_key = self.api_keys.get(&entry.key_id)?;
        Some((entry, api_key))
    }

    /// The ids of every stored API key in creation order, the stable sequence
    /// [`page_of`] cuts a `GetApiKeys` page out of.
    ///
    /// The sequence is fixed when each key is created — by the creation rank
    /// [`ComAmazonawsApigatewayBackplanecontrolserviceState::next_sequence`] stamps on the
    /// record, with the key's own id breaking a tie — so nothing a caller can change
    /// moves a key in the collection: renaming, describing, enabling or disabling a key
    /// leaves it where it was, and the `position` cursor a page handed back keeps naming
    /// the same point in the sequence.
    pub fn api_key_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&ApiKeyEntry> = self.api_keys.values().collect();
        ordered.sort_by_key(|key| (key.sequence, key.id.clone()));
        ordered.into_iter().map(|key| key.id.clone()).collect()
    }

    /// The ids of every stored usage plan in creation order, the stable sequence
    /// [`page_of`] cuts a `GetUsagePlans` page out of.
    pub fn usage_plan_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&UsagePlanEntry> = self.usage_plans.values().collect();
        ordered.sort_by_key(|plan| (plan.sequence, plan.id.clone()));
        ordered.into_iter().map(|plan| plan.id.clone()).collect()
    }

    /// The ids of every stored VPC link in creation order, the stable sequence
    /// [`page_of`] cuts a `GetVpcLinks` page out of.
    ///
    /// The rank is fixed when each link is created, with the link's own id breaking a
    /// tie, so nothing a caller can change moves a link in the collection: renaming,
    /// describing or retargeting a link leaves it where it was, and the `position` cursor
    /// a page handed back keeps naming the same point in the sequence.
    pub fn vpc_link_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&VpcLinkEntry> = self.vpc_links.values().collect();
        ordered.sort_by_key(|link| (link.sequence, link.id.clone()));
        ordered.into_iter().map(|link| link.id.clone()).collect()
    }

    /// The ids of every stored API in creation order, the stable sequence [`page_of`]
    /// cuts a `GetRestApis` page out of.
    pub fn rest_api_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&RestApiEntry> = self.rest_apis.values().collect();
        ordered.sort_by_key(|api| (api.sequence, api.id.clone()));
        ordered.into_iter().map(|api| api.id.clone()).collect()
    }

    /// The keys of every stored custom domain name in creation order, the stable
    /// sequence [`page_of`] cuts a `GetDomainNames` page out of. See
    /// [`domain_name_key`] for what one key is.
    pub fn domain_name_keys_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&DomainNameEntry> = self.domain_names.values().collect();
        ordered.sort_by_key(|domain| (domain.sequence, domain.key()));
        ordered.into_iter().map(DomainNameEntry::key).collect()
    }

    /// The ids of every stored domain name access association in creation order, the
    /// stable sequence [`page_of`] cuts a `GetDomainNameAccessAssociations` page out of.
    pub fn domain_name_access_association_ids_in_creation_order(&self) -> Vec<String> {
        let mut ordered: Vec<&DomainNameAccessAssociationEntry> =
            self.domain_name_access_associations.values().collect();
        ordered.sort_by_key(|association| (association.sequence, association.id.clone()));
        ordered
            .into_iter()
            .map(|association| association.id.clone())
            .collect()
    }

    /// The stored access association of `access_association_source` with the domain name
    /// `domain_name_arn`, if this account already has one.
    ///
    /// An access association IS that pair — it is what lets one source invoke one private
    /// custom domain name — so the pair is what identifies an existing association, and
    /// this is the one lookup that decides whether a create would duplicate one.
    pub fn access_association_of(
        &self,
        domain_name_arn: &str,
        access_association_source: &str,
    ) -> Option<&DomainNameAccessAssociationEntry> {
        self.domain_name_access_associations
            .values()
            .find(|association| {
                association.domain_name_arn == domain_name_arn
                    && association.access_association_source == access_association_source
            })
    }

    /// The custom domain names whose `BasePathMapping`s still route to the API
    /// `rest_api_id` — to the stage `stage_name` of it when one is named, or to the API at
    /// all when none is — each once and in creation order; empty when none does.
    ///
    /// A `BasePathMapping` names "the string identifier of the associated RestApi" and
    /// "the name of the associated stage", so a mapping carrying those is a REFERENCE to
    /// that API and that stage — the same kind of reference
    /// [`Self::integration_referencing_vpc_link`] finds for a VPC link. A mapping is a
    /// record of a custom domain name and a domain name belongs to the ACCOUNT, so the
    /// walk covers every stored domain name.
    ///
    /// What the refusal of such a delete NAMES is the domain names the caller has to
    /// remove mappings from ([`stage_in_use_by_base_path_mapping`]), so that is what
    /// this reports: the records are walked in creation order, with the key breaking a
    /// tie, so one set of records always yields one list — and a domain name holding
    /// several mappings of the API appears once, because the refusal asks for "all base
    /// path mappings" of it.
    ///
    /// A mapping whose `stage` is absent, or is the `(none)` spelling that leaves the
    /// stage to the caller, names no stage and so references none — while still
    /// referencing its API.
    pub fn domain_names_mapping_rest_api(
        &self,
        rest_api_id: &str,
        stage_name: Option<&str>,
    ) -> Vec<String> {
        let mut referencing: Vec<&DomainNameEntry> = self
            .domain_names
            .values()
            .filter(|domain| {
                domain.base_path_mappings.values().any(|mapping| {
                    mapping.rest_api_id == rest_api_id
                        && stage_name.is_none_or(|stage| mapping.stage.as_deref() == Some(stage))
                })
            })
            .collect();
        referencing.sort_by_key(|domain| (domain.sequence, domain.key()));
        let mut names: Vec<String> = Vec::new();
        for domain in referencing {
            if !names.contains(&domain.domain_name) {
                names.push(domain.domain_name.clone());
            }
        }
        names
    }

    /// The method whose integration still reaches the VPC link `vpc_link_id`, with the
    /// id of the API that method belongs to, or `None` when none does.
    ///
    /// An `Integration` names the link it reaches a VPC through in its `connectionId`
    /// ("The ID of the VpcLink used for the integration when `connectionType=VPC_LINK`"),
    /// so an integration carrying that identifier is a reference to the link. A VPC link
    /// belongs to the ACCOUNT rather than to one API, so the walk covers every stored API
    /// — the same kind of reference [`RestApiEntry::method_referencing_authorizer`] finds
    /// inside one API. The APIs are walked in id order and each one's methods in the
    /// order that lookup fixes, so a refusal NAMES the same reference on every call for
    /// one set of records.
    pub fn integration_referencing_vpc_link(
        &self,
        vpc_link_id: &str,
    ) -> Option<(String, MethodReference)> {
        self.rest_apis.values().find_map(|api| {
            api.referencing_method(|method| {
                method
                    .integration
                    .as_ref()
                    .and_then(|integration| integration.connection_id.as_deref())
                    == Some(vpc_link_id)
            })
            .map(|reference| (api.id.clone(), reference))
        })
    }

    /// The tag collection stored on the resource a `resourceArn` named, as
    /// [`parse_tagged_resource`] read it.
    ///
    /// One lookup for every tag operation, so what a tag read reports and what a tag
    /// write edits can never be two different records. `Err` carries the
    /// `NotFoundException` message for an ARN that is well formed and that no stored
    /// record answers to, naming the record the ARN NAMES — which for a stage ARN is the
    /// stage, reported with the pair the ARN spelled
    /// ([`tagged_stage_not_found`]) rather than as the API half of its resource portion:
    /// only an ARN whose own record IS the API reports the API identifier.
    pub fn tags_of(&self, resource: &TaggedResource) -> Result<&BTreeMap<String, String>, String> {
        match resource {
            TaggedResource::RestApi { rest_api_id } => self
                .rest_apis
                .get(rest_api_id)
                .map(|api| &api.tags)
                .ok_or_else(|| no_such_rest_api(rest_api_id)),
            TaggedResource::Stage {
                rest_api_id,
                stage_name,
            } => self
                .rest_apis
                .get(rest_api_id)
                .and_then(|api| api.stages.get(stage_name))
                .map(|stage| &stage.tags)
                .ok_or_else(|| tagged_stage_not_found(rest_api_id, stage_name)),
            TaggedResource::ApiKey { api_key_id } => self
                .api_keys
                .get(api_key_id)
                .map(|key| &key.tags)
                .ok_or_else(|| NO_SUCH_API_KEY.to_string()),
            TaggedResource::VpcLink { vpc_link_id } => self
                .vpc_links
                .get(vpc_link_id)
                .map(|link| &link.tags)
                .ok_or_else(|| NO_SUCH_VPC_LINK.to_string()),
            TaggedResource::UsagePlan { usage_plan_id } => self
                .usage_plans
                .get(usage_plan_id)
                .map(|plan| &plan.tags)
                .ok_or_else(|| tagged_usage_plan_not_found(usage_plan_id)),
            TaggedResource::DomainName { domain_name_key } => self
                .domain_names
                .get(domain_name_key)
                .map(|domain| &domain.tags)
                .ok_or_else(|| NO_SUCH_DOMAIN_NAME.to_string()),
            TaggedResource::DomainNameAccessAssociation {
                access_association_path,
            } => self
                .access_association_at(access_association_path)
                .map(|association| &association.tags)
                .ok_or_else(|| NO_SUCH_ACCESS_ASSOCIATION.to_string()),
            TaggedResource::ClientCertificate {
                client_certificate_id,
            } => self
                .client_certificates
                .get(client_certificate_id)
                .map(|certificate| &certificate.tags)
                .ok_or_else(|| NO_SUCH_CLIENT_CERTIFICATE.to_string()),
        }
    }

    /// Whether this emulator HOLDS the record `resource` names, for an operation that
    /// resolves an ARN without reading its tags (`RejectDomainNameAccessAssociation`).
    ///
    /// Reached through [`Self::tags_of`], the one lookup that resolves an ARN to a stored
    /// record, so an operation that resolves an ARN can never disagree with the tag
    /// operations about whether that ARN names anything. `Err` carries the same
    /// `NotFoundException` message those operations answer with.
    pub fn holds(&self, resource: &TaggedResource) -> Result<(), String> {
        self.tags_of(resource).map(|_| ())
    }

    /// The same collection for WRITING, so `TagResource` and `UntagResource` edit the
    /// very record [`Self::tags_of`] reports; see there for the failure.
    pub fn tags_of_mut(
        &mut self,
        resource: &TaggedResource,
    ) -> Result<&mut BTreeMap<String, String>, String> {
        match resource {
            TaggedResource::RestApi { rest_api_id } => self
                .rest_apis
                .get_mut(rest_api_id)
                .map(|api| &mut api.tags)
                .ok_or_else(|| no_such_rest_api(rest_api_id)),
            TaggedResource::Stage {
                rest_api_id,
                stage_name,
            } => self
                .rest_apis
                .get_mut(rest_api_id)
                .and_then(|api| api.stages.get_mut(stage_name))
                .map(|stage| &mut stage.tags)
                .ok_or_else(|| tagged_stage_not_found(rest_api_id, stage_name)),
            TaggedResource::ApiKey { api_key_id } => self
                .api_keys
                .get_mut(api_key_id)
                .map(|key| &mut key.tags)
                .ok_or_else(|| NO_SUCH_API_KEY.to_string()),
            TaggedResource::VpcLink { vpc_link_id } => self
                .vpc_links
                .get_mut(vpc_link_id)
                .map(|link| &mut link.tags)
                .ok_or_else(|| NO_SUCH_VPC_LINK.to_string()),
            TaggedResource::UsagePlan { usage_plan_id } => self
                .usage_plans
                .get_mut(usage_plan_id)
                .map(|plan| &mut plan.tags)
                .ok_or_else(|| tagged_usage_plan_not_found(usage_plan_id)),
            TaggedResource::DomainName { domain_name_key } => self
                .domain_names
                .get_mut(domain_name_key)
                .map(|domain| &mut domain.tags)
                .ok_or_else(|| NO_SUCH_DOMAIN_NAME.to_string()),
            TaggedResource::DomainNameAccessAssociation {
                access_association_path,
            } => self
                .access_association_at_mut(access_association_path)
                .map(|association| &mut association.tags)
                .ok_or_else(|| NO_SUCH_ACCESS_ASSOCIATION.to_string()),
            TaggedResource::ClientCertificate {
                client_certificate_id,
            } => self
                .client_certificates
                .get_mut(client_certificate_id)
                .map(|certificate| &mut certificate.tags)
                .ok_or_else(|| NO_SUCH_CLIENT_CERTIFICATE.to_string()),
        }
    }
}
