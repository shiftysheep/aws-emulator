// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-codeartifact-codeartifactcontrolplaneservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. THIS SERVICE answers a modelled request with the same operation the
//!   generated table resolves, served behind this crate's own pre-handler wrapper
//!   ([`stated_constraints`]) so a constraint refusal quotes the value the caller submitted
//!   rather than the framework's elision of it and states a map's value constraint at the map
//!   member, and a repository endpoint's own traffic with the operation that serves it.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. THIS SERVICE words every boundary input-constraint refusal
//!   through [`request_validation`]. See the inline note on that method.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.
//!
//! Two things this service needs that the model does not express live in modules beside
//! this one:
//!
//! - [`npm_registry`] — the npm REGISTRY a repository's npm endpoint serves. The URL
//!   `GetRepositoryEndpoint` hands out names the DOMAIN's own host and speaks a package
//!   manager's protocol, not this API's, so the front door could resolve no service for it
//!   and answered `404 UnknownService` for the one address this service told the client to
//!   use. [`can_handle`](Service::can_handle) also claims a request addressed to a
//!   repository endpoint this service holds, and
//!   [`override_operation`](Service::override_operation) resolves it to the one operation
//!   that serves it ([`npm_registry::NpmRegistryEndpoint`]), out of the same package and
//!   asset records the control plane writes.
//! - [`pypi_registry`] — the same for a repository's `pypi` endpoint, which speaks the PyPI
//!   upload API and the Simple Repository API (PEP 503 and PEP 691) instead
//!   ([`pypi_registry::PypiRegistryEndpoint`]).
//! - [`ruby_registry`] — the same for a repository's `ruby` endpoint, which speaks the
//!   RubyGems compact index a `gem` or `bundler` client resolves from
//!   ([`ruby_registry::RubyRegistryEndpoint`]).
//! - [`repository_data_plane`] — what those two planes share: how a request addresses a
//!   repository endpoint, which credential authenticates it, what the repository's own
//!   policy says about it, and how an answer is rendered.
//! - [`npm_manifest`] — the one reading of an npm metadata document, which is where every
//!   member this service reports off one comes from.
//! - [`npm_readme`] — the one reading of the README an npm publish carried, which is what
//!   `GetPackageVersionReadme` reports for a version published over the npm endpoint.
//! - [`authorization`] — whether IAM lets the caller perform a CodeArtifact action on a
//!   repository, the decision every control-plane operation addressing one takes before it
//!   answers.
//! - [`token_authorization`] — whether IAM lets the caller mint a repository bearer
//!   credential, which `GetAuthorizationToken` takes before anything is minted.
//! - [`wire`] — the media type every successful answer of this service declares, which the
//!   generic `restJson1` serializer types off the body's own target shape instead.
//! - [`request_validation`] — how this service states a request the boundary refused for
//!   breaking a modelled constraint: the order its clauses are stated in, the name each one
//!   gives the offending input, and the requirements of its own it states beside them.

pub mod authorization;

pub mod npm_manifest;

pub mod npm_readme;

pub mod npm_registry;

pub mod pypi_registry;

pub mod request_validation;

pub mod stated_constraints;

pub mod repository_data_plane;

pub mod ruby_registry;

pub mod token_authorization;

pub mod wire;

use smithy_server_runtime::{
    http, ErasedOperation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

use stated_constraints::StatedConstraints;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each served behind
/// [`StatedConstraints`] and keyed by its operation shape name — the routing key
/// `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by.
///
/// [`StatedConstraints`] states the submitted value at every position the shared walk can
/// render one for, which is what this service's refusals do: the only values its model
/// declares a `@length` maximum for are scalars, and the longest (`PolicyDocument`, 7168) is
/// inside the shared ceiling, so no member of this model needs a ceiling of its own. It also
/// states a constraint one of a MAP's VALUES broke at the map member, which is the other half
/// a seam handed the violations alone cannot word (see that module).
macro_rules! wrap_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(StatedConstraints::new(
                    crate::ops::$module::$operation::new(::std::sync::Arc::clone(&$engine)),
                )) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// The `com-amazonaws-codeartifact-codeartifactcontrolplaneservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The SAME shared engine the generated entry threads into every operation.
    ///
    /// Held here because a repository ENDPOINT's own traffic ([`npm_registry`]) is claimed
    /// by `can_handle`, which is not an operation with a `self.engine` of its own and must
    /// read the one store the control-plane operations write, not a second copy.
    engine: Arc<Eng>,
    /// The one operation a repository endpoint's own traffic is served as
    /// ([`npm_registry::NpmRegistryEndpoint`]), built from that same engine and resolved by
    /// [`override_operation`](Service::override_operation).
    npm_registry_endpoint: npm_registry::NpmRegistryEndpoint<Eng>,
    /// The same for a `pypi` endpoint's traffic
    /// ([`pypi_registry::PypiRegistryEndpoint`]), which speaks the PyPI protocols over the
    /// same records.
    pypi_registry_endpoint: pypi_registry::PypiRegistryEndpoint<Eng>,
    /// The same for a `ruby` endpoint's traffic
    /// ([`ruby_registry::RubyRegistryEndpoint`]), which speaks the RubyGems compact index
    /// over the same records.
    ruby_registry_endpoint: ruby_registry::RubyRegistryEndpoint<Eng>,
    /// The same modelled operations the generated table holds, each served behind
    /// [`StatedConstraints`] so a constraint refusal quotes the value the caller submitted
    /// and states a map's value constraint at the map member.
    /// Keyed by the routing key the protocol resolves — the key the generated table uses —
    /// and built from the SAME shared engine, so a wrapped operation reads and writes the one
    /// store.
    submitted_values: OperationRoutingTable,
    /// This service's wire protocol: the model's own `restJson1`, answering with the media
    /// type of [`wire`]. Built once here because
    /// [`override_protocol`](Service::override_protocol) hands back a borrow of it.
    protocol: wire::JsonMediaTypeRestJson,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        let mut submitted_values = OperationRoutingTable::new();
        wrap_operations!(
            submitted_values,
            engine,
            associate_external_connection::AssociateExternalConnection,
            copy_package_versions::CopyPackageVersions,
            create_domain::CreateDomain,
            create_package_group::CreatePackageGroup,
            create_repository::CreateRepository,
            delete_domain::DeleteDomain,
            delete_domain_permissions_policy::DeleteDomainPermissionsPolicy,
            delete_package::DeletePackage,
            delete_package_group::DeletePackageGroup,
            delete_package_versions::DeletePackageVersions,
            delete_repository::DeleteRepository,
            delete_repository_permissions_policy::DeleteRepositoryPermissionsPolicy,
            describe_domain::DescribeDomain,
            describe_package::DescribePackage,
            describe_package_group::DescribePackageGroup,
            describe_package_version::DescribePackageVersion,
            describe_repository::DescribeRepository,
            disassociate_external_connection::DisassociateExternalConnection,
            dispose_package_versions::DisposePackageVersions,
            get_associated_package_group::GetAssociatedPackageGroup,
            get_authorization_token::GetAuthorizationToken,
            get_domain_permissions_policy::GetDomainPermissionsPolicy,
            get_package_version_asset::GetPackageVersionAsset,
            get_package_version_readme::GetPackageVersionReadme,
            get_repository_endpoint::GetRepositoryEndpoint,
            get_repository_permissions_policy::GetRepositoryPermissionsPolicy,
            list_allowed_repositories_for_group::ListAllowedRepositoriesForGroup,
            list_associated_packages::ListAssociatedPackages,
            list_domains::ListDomains,
            list_package_groups::ListPackageGroups,
            list_package_version_assets::ListPackageVersionAssets,
            list_package_version_dependencies::ListPackageVersionDependencies,
            list_package_versions::ListPackageVersions,
            list_packages::ListPackages,
            list_repositories::ListRepositories,
            list_repositories_in_domain::ListRepositoriesInDomain,
            list_sub_package_groups::ListSubPackageGroups,
            list_tags_for_resource::ListTagsForResource,
            publish_package_version::PublishPackageVersion,
            put_domain_permissions_policy::PutDomainPermissionsPolicy,
            put_package_origin_configuration::PutPackageOriginConfiguration,
            put_repository_permissions_policy::PutRepositoryPermissionsPolicy,
            tag_resource::TagResource,
            untag_resource::UntagResource,
            update_package_group::UpdatePackageGroup,
            update_package_group_origin_configuration::UpdatePackageGroupOriginConfiguration,
            update_package_versions_status::UpdatePackageVersionsStatus,
            update_repository::UpdateRepository,
        );
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            npm_registry_endpoint: npm_registry::NpmRegistryEndpoint::new(Arc::clone(&engine)),
            pypi_registry_endpoint: pypi_registry::PypiRegistryEndpoint::new(Arc::clone(&engine)),
            ruby_registry_endpoint: ruby_registry::RubyRegistryEndpoint::new(Arc::clone(&engine)),
            protocol: wire::JsonMediaTypeRestJson::new(),
            submitted_values,
            engine,
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) if key == self.entry.identity().signing_name() => true,
            // And a repository ENDPOINT's own traffic: a request addressed to a repository
            // endpoint this service holds a record for ([`npm_registry::claims_parts`],
            // [`pypi_registry::claims_parts`]). Such a request names no modelled operation
            // and carries no credential scope naming this service — its host is the
            // DOMAIN's published endpoint host, whose first label names no service — so the
            // front door could resolve no target service for it and answered
            // `404 UnknownService`, for the one address `GetRepositoryEndpoint` told the
            // client to use.
            //
            // The claim is narrowed to a repository this service HOLDS, read from the one
            // shared store, rather than to a host or a path shape alone, so one request
            // keeps one claimant; the two planes claim disjoint paths, because the format
            // is the first segment of the endpoint path each is published under.
            _ => {
                npm_registry::claims_parts(&*self.engine, parts)
                    || pypi_registry::claims_parts(&*self.engine, parts)
                    || ruby_registry::claims_parts(&*self.engine, parts)
            }
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // A repository ENDPOINT's own traffic is exactly such a request: it addresses the
        // DOMAIN's published host and speaks npm's protocol, so no modelled operation's
        // route can name it. It is resolved to the one operation that serves it, which is
        // what gives that plane an operation's own callback into this emulator (the
        // package version state changes a publish or a retention commits are announced on
        // the account's default event bus) and its own auth schemes — the credential it
        // carries is the repository's bearer token, not a SigV4 signature.
        if npm_registry::claims_request(&*self.engine, req) {
            return Some(&self.npm_registry_endpoint);
        }
        if pypi_registry::claims_request(&*self.engine, req) {
            return Some(&self.pypi_registry_endpoint);
        }
        if ruby_registry::claims_request(&*self.engine, req) {
            return Some(&self.ruby_registry_endpoint);
        }
        // Every OTHER request is served by the operation the generated table resolves for
        // it — NOT a re-route: the key is the one that table's own protocol reads, and the
        // operation it names is the one served, behind [`StatedConstraints`] so a constraint
        // refusal quotes the value the caller submitted rather than the framework's elision
        // of it. A key the model does not name resolves to `None` here exactly as it does in
        // the generated table, so the router's routing-error path is unchanged.
        let key = self.entry.protocol().routing_key(req).ok()?;
        self.submitted_values.get(key)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) so this service can state
        // it the way the emulated service does. Both halves travel together: a client
        // branches on the code, so a message without its matching code is worse than
        // leaving both alone.
        //
        // The words are [`request_validation`]'s, and the shared pre-handler layer that
        // serves every modelled operation renders through this same seam — it re-reads the
        // request so a clause can quote the value the caller submitted whole, then asks this
        // method for the wording — so a refusal reads the same whichever of the two answered
        // it.
        //
        // An authentication refusal keeps the framework's wording: it is not an
        // input-constraint failure.
        request_validation::stated(refusal)
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501).
        //
        // A repository endpoint's own traffic does not reach here: `override_operation`
        // resolves it to the operation that serves it, ahead of the generated routing
        // table and of authentication.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }

    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // The model's own restJson1 codec, with the ONE difference the generic renderer
        // cannot express: a successful answer declares this service's own media type for
        // the whole response, so a package version's asset bytes are served the way every
        // other answer of this service is (see [`wire`]). Borrowed from the field built in
        // `new`, never constructed per request.
        //
        // This seam drives the MODELLED sequence only. A framework-level refusal still
        // renders in the generated entry's envelope, which is correct: that answer is a
        // JSON document already.
        Some(&self.protocol)
    }
}
