// SPDX-License-Identifier: CC0-1.0

//! The stack's identity and the TEMPLATE it deploys: how a record is first stored, which body
//! and processed stage it carries, and the pass that computes the resources and outputs a
//! deployment of that body installs.
//!
//! Moved out of [`super`] whole, so this one concern reads on its own and the module it hangs
//! off stays inside the length the build holds every file to. Nothing about the behaviour
//! changes with the move.

use super::*;

impl StoredStack {
    /// A stack as `CreateStack` first stores it: the identity and the template, with every
    /// optional member at its default. The caller fills in what the request supplied and
    /// then opens the create transition.
    ///
    /// Computes the template's processed stage, so a HANDLER uses
    /// [`Self::new_processed`] instead: the expansion is caller-sized work and must not be
    /// done while the store lock is held.
    pub fn new(
        stack_id: String,
        stack_name: String,
        template_body: Option<String>,
        now: SystemTime,
    ) -> Self {
        let processed_template = template_body
            .as_deref()
            .map(template::process)
            .unwrap_or(template::Processed::Same);
        Self::new_processed(stack_id, stack_name, template_body, processed_template, now)
    }

    /// [`Self::new`] for a caller that computed the template's processed stage already —
    /// off the store lock.
    pub fn new_processed(
        stack_id: String,
        stack_name: String,
        template_body: Option<String>,
        processed_template: template::Processed,
        now: SystemTime,
    ) -> Self {
        Self {
            stack_id,
            stack_name,
            // An alias is assigned by `SetAlias` after the stack exists, never by the call
            // that creates it: a new stack carries none.
            alias: None,
            region: DEFAULT_REGION.to_string(),
            template_description: template_body.as_deref().and_then(template::description),
            processed_template,
            template_body,
            processed_template_body: None,
            change_set_id: None,
            parameters: Vec::new(),
            capabilities: Vec::new(),
            tags: Vec::new(),
            notification_arns: Vec::new(),
            role_arn: None,
            timeout_in_minutes: None,
            disable_rollback: false,
            on_failure: None,
            enable_termination_protection: false,
            retain_except_on_create: None,
            deployment_config: None,
            rollback_configuration: None,
            deletion_mode: None,
            stack_policy_body: None,
            resource_types: Vec::new(),
            status: status::CREATE_IN_PROGRESS.to_string(),
            status_reason: None,
            // Nothing has settled yet, so the stack has no stable state to go back to.
            last_stable_status: None,
            pending: None,
            resources: Vec::new(),
            outputs: Vec::new(),
            pending_deployment: None,
            resource_dependencies: BTreeMap::new(),
            resource_timeline: None,
            wait_conditions: Vec::new(),
            stabilisations: Vec::new(),
            held_provider_responses: Vec::new(),
            teardown_refusals: BTreeSet::new(),
            rollback_plan: None,
            held_failure: None,
            owed_rollback: None,
            superseded: Vec::new(),
            previous_configuration: None,
            unreverted_rollback: None,
            operations: ::std::collections::VecDeque::new(),
            creation_time: now,
            last_updated_time: None,
            deletion_time: None,
            client_request_token: None,
            client_request_tokens: ::std::collections::VecDeque::new(),
            events: ::std::collections::VecDeque::new(),
            cleanup_phase_reported_for: None,
            rollback_skipped_resources_for: None,
            retained_event_properties_bytes: 0,
            signals: ::std::collections::VecDeque::new(),
            rolling_updates: Vec::new(),
            group_update_policies: Vec::new(),
            withheld_group_launches: BTreeSet::new(),
            imports: BTreeMap::new(),
            stack_outputs: super::stack_outputs::Values::new(),
            availability_zones: None,
            adopted: BTreeMap::new(),
            drift_status: DRIFT_STATUS_NOT_CHECKED.to_string(),
            drift_last_check: None,
        }
    }

    /// Replace the stored template body with one whose processed stage was computed
    /// already — off the store lock.
    ///
    /// The only way a body reaches a stored stack: there is deliberately no variant that
    /// computes the stage itself, so no handler can expand a caller-sized template while
    /// holding the store lock.
    pub fn set_template_body(
        &mut self,
        template_body: String,
        processed_template: template::Processed,
    ) {
        self.template_description = template::description(&template_body);
        self.processed_template = processed_template;
        self.template_body = Some(template_body);
        // The spliced body belonged to the body that was there: a new one has not been
        // through that processing yet, and the operation that submitted it is what records
        // it ([`Self::set_processed_template_body`]).
        self.processed_template_body = None;
    }

    /// Record the template as CloudFormation processed it, which is the one this stack
    /// deploys from. Called by the operation that submitted the body, once the snippets its
    /// transforms name have been read ([`include::process`]).
    pub fn set_processed_template_body(&mut self, processed: String) {
        self.processed_template_body = Some(processed);
    }

    /// Record that this deployment deploys NOTHING: its template could not be processed, so
    /// no resource was computed from it and none is asked of any owning service.
    ///
    /// The stack is left owning no resources and no outputs rather than the ones an
    /// unprocessed template would have declared — "CloudFormation processes the template
    /// fragments" first, so a template whose processing failed never reached the stage that
    /// provisions anything.
    pub fn deploy_nothing(&mut self) {
        self.pending_deployment = Some(PendingDeployment::default());
    }

    /// The body the stack's DECLARED transforms are applied to: the submitted body with
    /// the `AWS::Include` snippets the operation read spliced into it, and the submitted
    /// body itself for a template that names no such transform.
    pub fn included_template_body(&self) -> Option<&str> {
        self.processed_template_body
            .as_deref()
            .or(self.template_body.as_deref())
    }

    /// The body `GetTemplate(TemplateStage=Processed)` serves, or `None` when the stack has
    /// no template at all or this service could not process the transforms it declares.
    pub fn processed_stage_body(&self) -> Option<&str> {
        self.processed_template.body(self.included_template_body()?)
    }

    /// Materialise what the stored template declares: one record per declared resource,
    /// with its properties evaluated, the stack's outputs evaluated against those
    /// resources, the stack's parameters and the pseudo parameters, and what the operation
    /// does to each resource.
    ///
    /// What is deployed is the template's PROCESSED stage — the document CloudFormation
    /// deploys — so a transform's expansion is part of what the stack provisions.
    ///
    /// Called by the operation that DEPLOYS the template (`CreateStack`, `UpdateStack`,
    /// `ExecuteChangeSet`), never by a read: the values are a function of the template body
    /// and the parameters in force, so they are computed once where those change and read
    /// back unchanged afterwards. Creating each declared resource in the service that OWNS
    /// it is [`provisioning::reconcile`], which the deploying operation calls with these
    /// records once the store is unlocked.
    ///
    /// The result is held as the operation's PENDING deployment and takes effect when
    /// [`Self::settle`] completes that operation — a stack reports the resources and
    /// outputs of the template that finished deploying, so a caller reading a stack whose
    /// create is still in progress sees none, and one reading mid-update still sees the
    /// values in force rather than the ones the update is about to install.
    ///
    /// `Err(reason)` when this service cannot deploy that template AT ALL: its PROCESSED
    /// stage is one the transform section cannot compute, or its body is one the reader
    /// will not read. Nothing is deployed then, and the caller (the handler that opened the
    /// operation) ends the operation in the service's modelled FAILURE state with that
    /// reason — never in a completion reporting work nothing performed. A stack with no
    /// template at all is not such a case: there is nothing to deploy, which is what a
    /// stack a `CREATE` change set created is for.
    /// `exports` is the exported output values in force in the account and Region this
    /// deployment runs in, keyed by export name: what its template's `Fn::ImportValue`
    /// references resolve against. The deployment keeps the ones it really imported, which
    /// is the stack's entry in the index `ListImports` reports.
    /// `stack_outputs` is the other half of the cross-stack relation: every output value a
    /// template deployed in that Region can read with an `Fn::GetStackOutput`
    /// ([`super::stack_outputs::Values`]). The deployment keeps the ones it really read, so
    /// the stack reports them as of its own deployment.
    pub fn deploy_template(
        &mut self,
        exports: &BTreeMap<String, String>,
        stack_outputs: &super::stack_outputs::Values,
    ) -> Result<(), String> {
        self.deploy_template_adopting(exports, stack_outputs, &BTreeMap::new())
    }

    /// [`Self::deploy_template`] for a deployment that ADOPTS resources that already exist:
    /// `adopting` is the identifier each of them exists under, keyed by logical id
    /// ([`resource_import::adopted_identifiers`]).
    ///
    /// Such a resource is not created, so the identity in force for it is the one it already
    /// carries rather than the one the naming rules computed
    /// ([`resource_import::adopt_identifier`]) — which is what makes the deployment reconcile
    /// against the resource that is really there instead of creating a second one, and what
    /// the stack's `Ref` to it and the outputs built from it report. The stack REMEMBERS it
    /// ([`Self::adopted`]), so every later deployment of the same declaration keeps that
    /// identity instead of recomputing one for a resource CloudFormation never created.
    pub fn deploy_template_adopting(
        &mut self,
        exports: &BTreeMap<String, String>,
        stack_output_values: &super::stack_outputs::Values,
        adopting: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        for (logical_id, identifier) in adopting {
            self.adopted
                .insert(logical_id.clone(), identifier.clone());
        }
        if self.template_body.is_none() {
            // No template to deploy: the stack a CREATE change set created, which carries
            // no resources until that change set is executed.
            self.pending_deployment = Some(PendingDeployment::default());
            return Ok(());
        }
        if self.processed_stage_body().is_none() {
            // The template's PROCESSED stage is unavailable, so what it declares is
            // UNKNOWN rather than empty: nothing is deployed, and the resources and
            // outputs in force are left alone.
            let reason = self
                .processed_template
                .unavailable_reason()
                .unwrap_or("the template's processed stage is unavailable")
                .to_string();
            self.pending_deployment = None;
            return Err(reason);
        }
        let Some((declared, parameters)) = self.template_scope() else {
            // A template this service will not read — a body it cannot parse, or one past a
            // documented per-template quota: the stack is left with no resources and no
            // outputs rather than with invented ones, and the operation fails.
            self.pending_deployment = None;
            return Err(
                "the template is not one this service can read: it is malformed, or past a \
                 documented per-template quota"
                    .to_string(),
            );
        };
        let stack = template::StackScope {
            region: &self.region,
            stack_name: &self.stack_name,
            stack_id: &self.stack_id,
            notification_arns: &self.notification_arns,
        };
        // ONE budget for the whole deployment: the resource names and every output are
        // evaluated out of it, so the total work one request can ask for is bounded.
        let mut budget = template::Budget::new();
        let no_resources = BTreeMap::new();
        let parameter_types = ssm_parameters::parameter_types_in_force(&declared);
        // The deployment's scope with no resource resolved yet, which is what
        // `provision` turns into the stack's resources.
        let scope = template::Scope {
            stack,
            parameters: &parameters,
            parameter_types: &parameter_types,
            resources: &no_resources,
            mappings: &declared.mappings,
            conditions: &declared.conditions,
            imports: exports,
            stack_outputs: stack_output_values,
            availability_zones: self.availability_zones.as_deref(),
        };
        let mut resources = template::provision(&declared, &scope, &mut budget);
        // The PROCESSED stage is the document CloudFormation deploys, so a resource ATTRIBUTE
        // written as an intrinsic function carries the value it resolved to there — the same
        // value the records above carry, resolved out of the same scope, so what
        // `GetTemplate(TemplateStage=Processed)` serves and what the teardown reads cannot
        // disagree. A template whose attributes are all written out carries the stage it had,
        // down to the bytes it was submitted in, so nothing is installed for it below.
        let resolved_attributes = match self.processed_stage_body() {
            Some(stage) => template::resolved_resource_attributes(stage, &scope, &mut budget),
            None => None,
        };
        let by_logical_id: BTreeMap<String, StoredResource> = resources
            .iter()
            .map(|resource| (resource.logical_id.clone(), resource.clone()))
            .collect();
        // Everything resolved against the whole set, now that every resource's identity
        // is known.
        let resolved = template::Scope {
            resources: &by_logical_id,
            ..scope
        };
        // A second pass: each resource's properties are evaluated against the whole set,
        // so a property naming another resource (a stream's `RoleARN` from an
        // `Fn::GetAtt`) carries that resource's value. This is the request the service
        // that owns the resource is asked to create it with, and the properties blob its
        // events report.
        template::resolve_properties(&declared, &mut resources, &resolved, &mut budget);
        // A resource this stack ALREADY created in the service that owns it, and that this
        // template declares again unchanged, is still that same created resource: the
        // record carries forward both the fact that it exists there and what that service
        // reported about it, so a later deletion still deletes it. Creating what is new
        // and deleting what this deployment replaced is
        // [`provisioning::reconcile`](provisioning::reconcile), which the deploying
        // operation calls with these records.
        let already_created = self.current_resources();
        // The identifier each resource this stack ADOPTED already exists under: the ones this
        // deployment adopts and the ones an earlier one did ([`Self::adopted`]). Read out
        // here so the walk below only reads it.
        let adopted_in_force = self.adopted.clone();
        // What each declared resource DEPENDS ON: read here, before the passes below, because
        // a declaration that references another resource is the only one whose identity those
        // passes can change ([`template::renamed_against_identities_in_force`]). The
        // deployment's own walk is ordered by the same relation ([`timeline`]), so it is built
        // once.
        let dependencies = template::direct_dependencies(&declared);
        // The identities in force are taken over, and the declarations resolved against them
        // again, until a pass takes over nothing new.
        //
        // One pass settles the records whose identity can be judged from the properties as
        // they stand ([`adopt_identities_in_force`]), and the re-resolution below gives every
        // reference to one of them the identity that record now carries. That is what the
        // NEXT pass needs: a resource whose create-only property NAMES another resource of
        // the stack (an api's integration, whose `ApiId` is the api it lives in) is the same
        // resource as the one the stack has only if that property names the same resource,
        // and a reference still carrying the stand-in the naming rules computed would read as
        // naming a different one. Each pass therefore settles one more level of that nesting,
        // and the walk stops as soon as a pass changes no identity — so a template that
        // declares no such chain pays for one pass.
        for _ in 0..MAX_IDENTITY_PASSES {
            if !adopt_identities_in_force(&mut resources, &already_created, &adopted_in_force) {
                break;
            }
            // A resource whose own NAME is composed out of a value another resource of this
            // stack carries was named around the stand-in the naming rules computed for that
            // value, because `provision` runs before any identity is in force. Its identity is
            // re-evaluated against the records the pass above has just settled, so a redeploy
            // addresses the resource under the name its declaration really resolves to rather
            // than reading as a rename of it — which would create it again under a name no
            // reader of that identifier can build and take the real one down with it.
            //
            // The records whose identity is not this deployment's to compute are left alone:
            // the ones an owning service, a provider or CloudFormation itself assigned, and a
            // resource the stack ADOPTED whose declaration names it nowhere — the very records
            // the pass above has just carried forward.
            {
                let keeps_its_identity = |resource: &StoredResource| {
                    identity_is_assigned_elsewhere(&resource.resource_type)
                        || (adopted_in_force.contains_key(&resource.logical_id)
                            && declared_name(resource).is_none())
                };
                let in_force: BTreeMap<String, StoredResource> = resources
                    .iter()
                    .map(|resource| (resource.logical_id.clone(), resource.clone()))
                    .collect();
                template::renamed_against_identities_in_force(
                    &declared,
                    &mut resources,
                    &dependencies,
                    &template::Scope {
                        resources: &in_force,
                        ..scope
                    },
                    &keeps_its_identity,
                    &mut budget,
                );
            }
            // A property naming a resource whose identity its owning service MINTED was
            // resolved against the stand-in the naming rules recomputed above, not against the
            // identity now in force, so those properties are resolved ONCE MORE against the
            // records as they stand. Only a deployment that really took such an identifier over
            // pays for the second pass; without it a re-deploy of the same template would read
            // as a CHANGED configuration of every resource that names one.
            let in_force: BTreeMap<String, StoredResource> = resources
                .iter()
                .map(|resource| (resource.logical_id.clone(), resource.clone()))
                .collect();
            let resolved_before: Vec<::serde_json::Value> = resources
                .iter()
                .map(|resource| resource.properties.clone())
                .collect();
            template::resolve_properties(
                &declared,
                &mut resources,
                &template::Scope {
                    resources: &in_force,
                    ..scope
                },
                &mut budget,
            );
            // ...and an attribute a record publishes STRAIGHT FROM one of those properties
            // moves with it ([`republish_declared_attributes`]): the value the deployment
            // publishes for it is the one the property resolves to now.
            for (resource, before) in resources.iter_mut().zip(&resolved_before) {
                republish_declared_attributes(resource, before);
            }
        }
        // ...and a resource an `UpdatePolicy` asks this deployment to REPLACE rather than
        // change takes a physical name of its own, now that the identities in force are
        // settled: the walk then creates the replacement beside the resource the stack has and
        // takes the old one down afterwards, which is what that attribute asks for
        // ([`super::replacing_update`]).
        super::replacing_update::rename_replacements(&declared, &mut resources, &already_created);
        // The outputs are evaluated against the identities now in force, which is why this
        // is after the carry-forward above: a resource whose id the owning service assigned
        // carries the one it minted, and an output naming that resource must report THAT.
        let outputs = self.evaluated_outputs(&declared, scope, &resources, &mut budget);
        // The wait conditions the template declares, with the resources whose creation
        // waits on each: computed HERE, where the template is already parsed and the store
        // is not locked, and charged to the SAME budget as every other evaluation of this
        // deployment, so what one request can ask for stays bounded in total.
        let wait_conditions =
            wait_conditions::declared(&declared, &resources, Some(&resolved), &mut budget);
        // ...and the Auto Scaling groups whose `UpdatePolicy` asks for their instances to be
        // replaced a batch at a time, read from the same parsed template and for the same
        // reason ([`rolling_update::declared`]).
        let rolling_updates = rolling_update::declared(&declared);
        // ...and the Lambda aliases whose `UpdatePolicy` hands their traffic shift to a
        // CodeDeploy deployment, read from the same parsed template, evaluated in the same
        // scope and charged to the same budget
        // ([`super::codedeploy_alias_update::declared`]).
        let alias_updates =
            super::codedeploy_alias_update::declared(&declared, Some(&resolved), &mut budget);
        // ...and the Auto Scaling groups whose `UpdatePolicy` states what the update of the
        // group itself does about its instances — the instance refresh it starts, and the
        // bound its batched replacement's own percentage is held to — read from the same
        // parsed template, evaluated in the same scope and charged to the same budget
        // ([`super::group_update_policy::declared`]).
        let group_updates =
            super::group_update_policy::declared(&declared, Some(&resolved), &mut budget);
        // ...and those policies are the stack's OWN record as well, restored with the rest of
        // its configuration when a failed update is rolled back: the put-back of a group starts
        // the refresh the revision being put back declared
        // ([`super::StoredStack::group_update_policies`]).
        self.group_update_policies = group_updates.clone();
        // Which exports this template really IMPORTS, resolved against the same scope its
        // resources and outputs were: only those names belong on the stack, and they are
        // what makes each exporting stack's export in use.
        let imported = template::imported_export_names(&declared, &scope, &mut budget);
        let mut unresolved_imports = Vec::new();
        let mut imports = BTreeMap::new();
        for name in imported {
            match exports.get(&name) {
                Some(value) => {
                    imports.insert(name, value.clone());
                }
                // "Fn::ImportValue returns the value of an output exported by another
                // stack": no live stack of this account and Region exports that name, so
                // there is no value to import and the deployment cannot be carried out
                // ([`Self::unresolved_cross_stack_failure`]).
                None => {
                    unresolved_imports.push(name);
                }
            }
        }
        // Which outputs of OTHER stacks this template really reads, resolved against the
        // same scope: only those belong on the stack, and the stack KEEPS them, so what it
        // reports is the value as of its own deployment.
        let read = template::stack_output_reads(&declared, &scope, &mut budget);
        let mut unresolved_stack_outputs = Vec::new();
        let mut read_stack_outputs = super::stack_outputs::Values::new();
        for reference in read {
            match stack_output_values.get(&reference) {
                Some(value) => {
                    read_stack_outputs.insert(reference, value.clone());
                }
                // No live stack of this account and Region carries that output, so there is
                // no value to read and the deployment cannot be carried out
                // ([`Self::unresolved_cross_stack_failure`]).
                None => unresolved_stack_outputs.push(reference),
            }
        }
        // ...and the template error this deployment's own evaluation finds: an `Fn::Select`
        // reading past the end of the zones listed for it selects nothing, so the declaration
        // carrying it has no value and the deployment cannot be carried out
        // ([`Self::template_evaluation_failure`]). Judged against the same scope every other
        // expression of this deployment was, out of the same budget.
        let template_error = template::zone_selection_failure(&declared, &scope, &mut budget)
            .map(super::template_validation::cannot_select_nonexistent_value);
        // An adoption is the stack's record of a resource's identity only while the stack
        // still MANAGES that resource: a deployment whose template no longer declares the
        // logical id stops managing it, so the entry goes with it and a later declaration of
        // that id creates a resource of its own.
        self.adopted
            .retain(|logical_id, _| resources.iter().any(|resource| resource.logical_id == *logical_id));
        // The stage with its resource attributes resolved, installed now that nothing is
        // reading the scope it was resolved out of.
        if let Some(resolved) = resolved_attributes {
            self.processed_template = template::Processed::Applied(resolved);
        }
        self.pending_deployment = Some(PendingDeployment {
            resources,
            outputs,
            imports,
            unresolved_imports,
            stack_outputs: read_stack_outputs,
            unresolved_stack_outputs,
            template_error,
            wait_conditions,
            rolling_updates,
            alias_updates,
            group_updates,
            // Nothing has been acted on yet: this deployment has not started.
            attempted: BTreeSet::new(),
            dependencies,
            // The declarations as the TEMPLATE wrote them, beside the documents resolved out
            // of them: a value an intrinsic produced and a value the template wrote out are
            // the same string once resolved, and the deployment walk has to tell them apart
            // ([`provisioning::StackProvenance::declarations`]).
            declarations: declared
                .resources
                .iter()
                .map(|resource| (resource.logical_id.clone(), resource.properties.clone()))
                .collect(),
        });
        Ok(())
    }
}
