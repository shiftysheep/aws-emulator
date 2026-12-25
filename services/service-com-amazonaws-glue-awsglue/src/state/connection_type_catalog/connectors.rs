// SPDX-License-Identifier: CC0-1.0

//! What ONE CONNECTOR publishes about itself, beside what every connector reached the same
//! way publishes.
//!
//! A catalog row states how a connection of its type REACHES its source
//! ([`ConnectionFamily`]), and that decides the keys every connector reached that way is
//! configured with. What it does NOT decide is the connector's own configuration: the
//! provider's authorization and token endpoints, the keys the provider's credential map is
//! keyed by, the tenant a request addresses, the versions of the provider's API a job may
//! read through and what each of those is. Those are published PER CONNECTOR, so a read of
//! one connection type answers that connector's own catalog and two connectors reached the
//! same way answer differently wherever their own catalogs differ.
//!
//! A connector's profile is recorded here as the DIFFERENCE from what its family publishes:
//! each descriptor either adds a key no connector of that family carries (the tenant keys of
//! a multi-tenant SaaS product, the options its own API takes) or states that connector's own
//! descriptor for a key the family publishes a shared one for (the prose, the values and the
//! default of its API version). What a descriptor records is everything the catalog publishes
//! about that key: beside the values and the default, the label it is published under, the
//! position it is presented at, the phase its value is due at, the form the value takes and
//! the page it is documented on. A connection type no profile is recorded for publishes its
//! family's shared descriptors alone, because the catalog holds nothing else about it.
//!
//! The AUTHENTICATION a connector takes follows the same rule: the grant its own authorization
//! flow obtains a token by — which every conditional requirement of its credentials names — and
//! its own descriptors for the members of its OAuth2 configuration, the address of each endpoint
//! of the provider, who writes that address and the form it is written in. So two connectors
//! authorized the same way still answer the grant, the endpoints and the forms their own
//! catalogs record.

use super::*;

/// Who supplies a property's value, which is what the property's own type says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppliedBy {
    /// The caller, as a plain value ([`PROPERTY_TYPE_USER_INPUT`]).
    Caller,
    /// The caller, as a credential — held on the connection or in the secret it names
    /// ([`PROPERTY_TYPE_SECRET`]).
    Credential,
    /// The service itself, which the caller reads rather than sets
    /// ([`PROPERTY_TYPE_READ_ONLY`]).
    Service,
}

/// One value a published property admits: the value as a request writes it, what that
/// value IS where the catalog publishes an account of it, and the label the catalog publishes
/// it under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedValue {
    /// The value itself.
    pub value: &'static str,
    /// What the value is, or `None` where the catalog publishes nothing but the value.
    pub description: Option<&'static str>,
    /// The label the catalog publishes the value under — the environment of the product it
    /// addresses, say — or `None` where the value AS WRITTEN is its only name.
    pub display_name: Option<&'static str>,
}

/// One value the catalog publishes no account of beyond the value itself.
pub const fn value(value: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: None,
        display_name: None,
    }
}

/// One value the catalog publishes an account of beside the value.
pub const fn described_value(value: &'static str, description: &'static str) -> PublishedValue {
    PublishedValue {
        value,
        description: Some(description),
        display_name: None,
    }
}

impl PublishedValue {
    /// The same value, under the label the catalog publishes it under: what the value
    /// addresses — the environment of the product, the version of the provider's API — rather
    /// than the value as written, which a client would otherwise have to render to a user.
    pub const fn named(mut self, display_name: &'static str) -> Self {
        self.display_name = Some(display_name);
        self
    }
}

/// One value a published property admits, as a reported document carries it: the value, what
/// it is, and the label the catalog publishes it under — the value as written where the
/// catalog publishes no other label.
#[must_use]
pub fn published_allowed_value(published: &PublishedValue) -> AllowedValue {
    let mut admitted = allowed_value(
        published.value,
        published.description.map(ToString::to_string),
    );
    if let Some(display_name) = published.display_name {
        admitted.display_name = Some(display_name.to_string());
    }
    admitted
}

/// One descriptor a connector publishes: the key a request addresses the value by, what the
/// value is, whether it has to be supplied, who supplies it, the phase it is supplied at, the
/// values it admits, the value it takes when none is supplied, the data operations it applies
/// to, the form its value takes and where it is documented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropertySpec {
    /// The key the value is addressed by, which is the descriptor's own name.
    pub name: &'static str,
    /// What the value is, as this connector's catalog publishes it.
    pub description: &'static str,
    /// Whether a create or a job has to supply the value.
    pub required: bool,
    /// Who supplies the value.
    pub supplied_by: SuppliedBy,
    /// The values the property admits, or the empty list for one admitting any value.
    pub allowed_values: &'static [PublishedValue],
    /// The value the property takes when none is supplied.
    pub default_value: Option<&'static str>,
    /// The data operations the property applies to, or the empty list for one that applies to
    /// every operation of the type.
    pub data_operation_scopes: &'static [&'static str],
    /// The label the catalog publishes the property under, or `None` where it publishes none
    /// of its own and the label is the one composed from the key.
    pub display_name: Option<&'static str>,
    /// The phase the value is supplied at, where the catalog records one for this property
    /// rather than leaving it to follow who supplies the value: a property the connector's
    /// AUTHORIZATION exchange itself consumes is due before the connection exists.
    pub phase: Option<&'static str>,
    /// The form the value must take, where the catalog publishes one: the pattern a client
    /// matches the value against, with what the pattern requires of it.
    pub validation: Option<PublishedForm>,
    /// Whether the catalog documents the property on the section of this service's own
    /// connection-properties documentation that describes the connection type
    /// ([`connection_properties_section_url`]).
    pub documented: bool,
}

/// The form a published property's value must take: the pattern the catalog publishes and
/// what that pattern requires of the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedForm {
    /// The pattern the value is matched against.
    pub pattern: &'static str,
    /// What the pattern requires of the value.
    pub description: &'static str,
}

impl PropertySpec {
    /// A descriptor of a value the caller supplies and may leave unset.
    pub const fn new(name: &'static str, description: &'static str) -> Self {
        Self {
            name,
            description,
            required: false,
            supplied_by: SuppliedBy::Caller,
            allowed_values: &[],
            default_value: None,
            data_operation_scopes: &[],
            display_name: None,
            phase: None,
            validation: None,
            documented: false,
        }
    }

    /// The same descriptor, of a value that has to be supplied.
    pub const fn required(mut self) -> Self {
        self.required = true;
        self
    }

    /// The same descriptor, of a CREDENTIAL — a value held on the connection or in the secret
    /// it names.
    pub const fn credential(mut self) -> Self {
        self.supplied_by = SuppliedBy::Credential;
        self
    }

    /// The same descriptor, of a value the SERVICE supplies and the caller reads.
    pub const fn published(mut self) -> Self {
        self.supplied_by = SuppliedBy::Service;
        self
    }

    /// The same descriptor, admitting these values and no other.
    pub const fn admitting(mut self, values: &'static [PublishedValue]) -> Self {
        self.allowed_values = values;
        self
    }

    /// The same descriptor, taking this value when none is supplied.
    pub const fn defaulting_to(mut self, default_value: &'static str) -> Self {
        self.default_value = Some(default_value);
        self
    }

    /// The same descriptor, narrowed to the data operations it applies to.
    pub const fn scoped_to(mut self, operations: &'static [&'static str]) -> Self {
        self.data_operation_scopes = operations;
        self
    }

    /// The same descriptor, under the label the catalog publishes the property under.
    pub const fn labelled(mut self, display_name: &'static str) -> Self {
        self.display_name = Some(display_name);
        self
    }

    /// The same descriptor, of a value the connector's AUTHORIZATION exchange itself consumes
    /// — the environment of the product it authorizes against, the tenant the provider's
    /// authorization URL is built from — and which is therefore due at that phase rather than
    /// when the connection is created.
    pub const fn supplied_at_authentication(mut self) -> Self {
        self.phase = Some(PHASE_AUTHENTICATION);
        self
    }

    /// The same descriptor, of a value stated when the CONNECTION IS CREATED, whoever
    /// supplies it: a value the SERVICE supplies is read in the authorization exchange
    /// unless the catalog records that the connection carries it from its creation, which
    /// is the phase such a descriptor then publishes.
    pub const fn supplied_at_connection_creation(mut self) -> Self {
        self.phase = Some(PHASE_CONNECTION_CREATION);
        self
    }

    /// The same descriptor, whose value takes this form: the pattern the catalog publishes
    /// for it and what that pattern requires.
    pub const fn matching(mut self, pattern: &'static str, description: &'static str) -> Self {
        self.validation = Some(PublishedForm {
            pattern,
            description,
        });
        self
    }

    /// The same descriptor, documented on the section of this service's own documentation
    /// that describes the connection type it belongs to.
    pub const fn documented(mut self) -> Self {
        self.documented = true;
        self
    }

    /// This descriptor as the document reports it: the property every catalog descriptor is
    /// built by ([`property`]), carrying the values, default and scopes recorded for it.
    ///
    /// `documentation_url` is where the catalog documents the connection type this descriptor
    /// belongs to, which is the page a property it records as documented names.
    #[must_use]
    pub fn property(&self, documentation_url: &str) -> Property {
        let mut reported = match self.supplied_by {
            SuppliedBy::Caller => property(
                self.name,
                self.description,
                self.required,
                PROPERTY_TYPE_USER_INPUT,
            ),
            SuppliedBy::Credential => {
                let mut credential = secret_property(self.name, self.description);
                credential.required = self.required;
                credential
            }
            SuppliedBy::Service => {
                let mut published = read_only_property(self.name, self.description);
                published.required = self.required;
                published
            }
        };
        if !self.allowed_values.is_empty() {
            reported.allowed_values = Some(
                self.allowed_values
                    .iter()
                    .map(published_allowed_value)
                    .collect(),
            );
        }
        // The data type published for a property is the type of its VALUE, so a descriptor
        // admitting the two boolean literals and nothing else publishes a boolean — decided
        // where every descriptor of the catalog decides it ([`admits_the_boolean_literals`]),
        // so a shared descriptor and a connector's own descriptor of the same kind of value
        // cannot name different types.
        let admitted: Vec<&str> = self
            .allowed_values
            .iter()
            .map(|admitted| admitted.value)
            .collect();
        if admits_the_boolean_literals(&admitted) {
            reported.data_type = Some(DATA_TYPE_BOOLEAN.to_string());
        }
        if let Some(default_value) = self.default_value {
            reported = defaulting(reported, default_value);
        }
        if !self.data_operation_scopes.is_empty() {
            reported = scoped(reported, self.data_operation_scopes);
        }
        if let Some(display_name) = self.display_name {
            reported = labelled(reported, display_name);
        }
        if let Some(phase) = self.phase {
            reported = supplied_at(reported, phase);
        }
        if let Some(form) = self.validation {
            reported.validations =
                Some(vec![regex_validation(form.pattern, form.description)]);
        }
        if let Some(documentation_url) = self.documented.then_some(documentation_url) {
            reported = documented(reported, documentation_url);
        }
        reported
    }
}

/// Everything ONE connector publishes about itself beyond its family's shared descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectorProfile {
    /// The connection type this profile is the connector's own catalog of.
    pub connection_type: &'static str,
    /// The create properties this connector publishes: the tenant its requests address, the
    /// environment of the product they are sent to, and its own descriptor for any key its
    /// family publishes a shared one for.
    pub connection_properties: &'static [PropertySpec],
    /// The script options this connector publishes, under the same rule.
    pub connection_options: &'static [PropertySpec],
    /// The keys the connector's own credential map is keyed by
    /// (`AuthenticationConfigurationInput$CustomAuthenticationCredentials`, whose keys "the
    /// connector itself defines"), each with what that credential is.
    pub credentials: &'static [PropertySpec],
    /// This connector's own descriptors for members of its OAuth2 configuration, under the
    /// same rule its create properties follow: a member the catalog records the connector's
    /// own descriptor of is published from that descriptor, over the one every connector
    /// authorized the same way publishes — the address of the provider's own token endpoint
    /// and who writes it, the form that address is written in, the values it admits.
    pub oauth2_properties: &'static [PropertySpec],
    /// This connector's own descriptors for the halves of an account's own credential
    /// (`AuthenticationConfigurationInput$BasicAuthenticationCredentials`), under the same
    /// rule: what the PROVIDER calls the user name and the password it issues, and what each
    /// of them is, where the catalog records the connector's own account of them.
    pub basic_authentication_properties: &'static [PropertySpec],
    /// The keys this connector's FAMILY publishes that its own catalog does not: a value it
    /// publishes under a key of its own instead, which would otherwise be published twice —
    /// once under the key every connector reached the same way states it under, and once under
    /// this connector's.
    pub replaced_family_properties: &'static [&'static str],
    /// The OAuth2 grant this connector's authorization flow obtains its token by, where the
    /// catalog records one other than the authorization-code grant: the grant every
    /// conditional requirement of its credentials names, because a credential only one grant
    /// calls for is due of a create that states THAT grant.
    pub grant: Option<&'static str>,
    /// The addresses of the provider's token endpoints, as the connector publishes them —
    /// one per environment of the product a connection may be created against.
    pub token_urls: &'static [PublishedValue],
    /// The addresses of the provider's authorization endpoints, under the same rule.
    pub authorization_code_urls: &'static [PublishedValue],
    /// The scopes this connector asks its access token for, as the provider names them.
    pub scope: Option<&'static str>,
    /// What the catalog publishes the CUSTOM authentication type as for this connector, where
    /// it records an account of its own: the credential this connector authenticates with,
    /// named as the kind of authentication it is, over the account every connector whose
    /// credentials its own connector defines the keys of carries.
    pub custom_authentication: Option<&'static str>,
    /// The port this connector's server listens on unless a create states another, where the
    /// catalog publishes one: the engine's own default port, which is what makes the create's
    /// port a property it may leave unset.
    pub default_port: Option<&'static str>,
    /// What this connector publishes about the compute environments it supports, one row per
    /// environment the catalog records anything of its own for ([`EnvironmentProfile`]).
    pub environments: &'static [EnvironmentProfile],
}

/// A profile recording nothing yet, which every row below states its own data over.
const fn profile(connection_type: &'static str) -> ConnectorProfile {
    ConnectorProfile {
        connection_type,
        connection_properties: &[],
        connection_options: &[],
        credentials: &[],
        oauth2_properties: &[],
        basic_authentication_properties: &[],
        replaced_family_properties: &[],
        grant: None,
        token_urls: &[],
        authorization_code_urls: &[],
        scope: None,
        custom_authentication: None,
        default_port: None,
        environments: &[],
    }
}

impl ConnectorProfile {
    /// The same profile, publishing these create properties.
    const fn properties(mut self, properties: &'static [PropertySpec]) -> Self {
        self.connection_properties = properties;
        self
    }

    /// The same profile, publishing these script options.
    const fn options(mut self, options: &'static [PropertySpec]) -> Self {
        self.connection_options = options;
        self
    }

    /// The same profile, whose connector defines these credential keys.
    const fn credentials(mut self, credentials: &'static [PropertySpec]) -> Self {
        self.credentials = credentials;
        self
    }

    /// The same profile, publishing these descriptors of its OAuth2 configuration.
    const fn oauth2(mut self, properties: &'static [PropertySpec]) -> Self {
        self.oauth2_properties = properties;
        self
    }

    /// The same profile, publishing these descriptors of an account's own credential.
    const fn basic_credentials(mut self, properties: &'static [PropertySpec]) -> Self {
        self.basic_authentication_properties = properties;
        self
    }

    /// The same profile, whose own create properties are published INSTEAD of these keys of
    /// its family's: the same values, under the keys this connector's own catalog states them
    /// under.
    const fn replacing(mut self, family_properties: &'static [&'static str]) -> Self {
        self.replaced_family_properties = family_properties;
        self
    }

    /// The same profile, whose connector obtains its access token by this grant.
    const fn granting(mut self, grant: &'static str) -> Self {
        self.grant = Some(grant);
        self
    }

    /// The same profile, publishing these token endpoints.
    const fn token_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.token_urls = urls;
        self
    }

    /// The same profile, publishing these authorization endpoints.
    const fn authorization_urls(mut self, urls: &'static [PublishedValue]) -> Self {
        self.authorization_code_urls = urls;
        self
    }

    /// The same profile, whose access token is asked for these scopes.
    const fn asking_for(mut self, scope: &'static str) -> Self {
        self.scope = Some(scope);
        self
    }

    /// The same profile, publishing this account of the credentials its own connector defines
    /// the keys of, as the kind of authentication the value stands for.
    const fn authenticating_with(mut self, custom_authentication: &'static str) -> Self {
        self.custom_authentication = Some(custom_authentication);
        self
    }

    /// The same profile, whose engine's server listens on this port unless a create states
    /// another.
    const fn listening_on(mut self, port: &'static str) -> Self {
        self.default_port = Some(port);
        self
    }

    /// The same profile, publishing its own configuration of these compute environments.
    const fn in_environments(mut self, environments: &'static [EnvironmentProfile]) -> Self {
        self.environments = environments;
        self
    }

    /// What this connector publishes about `environment`, or `None` where its catalog records
    /// nothing of its own for that environment.
    #[must_use]
    pub fn environment_profile(&self, environment: &str) -> Option<&EnvironmentProfile> {
        self.environments
            .iter()
            .find(|published| published.environment == environment)
    }

    /// The options the driver `published` is this connector's configuration of takes, over the
    /// ones the type publishes for every environment, in the order the catalog lists them.
    #[must_use]
    pub fn published_environment_options(
        &self,
        published: &EnvironmentProfile,
        shared_options: Vec<Property>,
    ) -> Vec<Property> {
        published.listed_connection_options(
            shared_options,
            &connection_properties_section_url(self.connection_type),
        )
    }

    /// The connection's properties as that same environment addresses them, under the keys its
    /// own driver takes them under, or `None` where the catalog records none for it.
    #[must_use]
    pub fn published_environment_properties(
        &self,
        published: &EnvironmentProfile,
    ) -> Option<HashMap<String, Property>> {
        published.published_connection_properties(&connection_properties_section_url(
            self.connection_type,
        ))
    }

    /// The create properties of this connector, over the ones its family publishes.
    #[must_use]
    pub fn published_connection_properties(
        &self,
        family_properties: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        let mut family_properties = family_properties;
        // A key this connector publishes a value of its own under is published once, under
        // that key: the family's key for the same value is not published beside it.
        for replaced in self.replaced_family_properties {
            family_properties.remove(*replaced);
        }
        let mut published = published_in_order(
            family_properties,
            self.connection_properties,
            &connection_properties_section_url(self.connection_type),
        );
        // The port the engine's own server listens on is published as the value the property
        // takes when a create states none; whether a create must state one is what the
        // family's own descriptor says, because an engine with a default port is reached on
        // the port the create states just the same.
        if let (Some(port), Some(descriptor)) = (self.default_port, published.get_mut(PORT_PROPERTY))
        {
            descriptor.default_value = Some(port.to_string());
        }
        published
    }

    /// The descriptors of this connector's OAuth2 configuration, over the ones every
    /// connector authorized through an OAuth2 authorization server publishes.
    ///
    /// The CASES a value has to be supplied in are published per member of the configuration
    /// — the grant a credential belongs to, the client application it is presented for — so a
    /// connector's own descriptor of such a member is published under the condition the shared
    /// descriptor of that member states, which already names this connector's own grant. What
    /// the connector's descriptor states nothing of stays as the shared descriptor publishes it
    /// — the addresses the member admits, the one it takes when a create states none, and the
    /// form its value is written in — since those are this connector's own recorded endpoints to
    /// begin with and the form every address of this document takes is published for one whose
    /// own catalog records no form of its own.
    #[must_use]
    pub fn published_oauth2_properties(
        &self,
        shared: HashMap<String, Property>,
    ) -> HashMap<String, Property> {
        let documentation_url = connection_properties_section_url(self.connection_type);
        let mut published = shared;
        for spec in self.oauth2_properties {
            let mut descriptor = spec.property(&documentation_url);
            if let Some(shared) = published.get(spec.name) {
                descriptor.conditionally_required = shared.conditionally_required.clone();
                if descriptor.allowed_values.is_none() {
                    descriptor.allowed_values = shared.allowed_values.clone();
                }
                if descriptor.default_value.is_none() {
                    descriptor.default_value = shared.default_value.clone();
                }
                // The form the value is written in is published for a value the CALLER writes:
                // a client matches what it is about to send against it. Where this connector
                // publishes the value ITSELF and the caller only reads it, there is nothing of
                // the caller's to match, so such a descriptor carries the form its own catalog
                // records and no form inherited from the shared descriptor of a member another
                // connector's caller writes.
                if spec.validation.is_none() && spec.supplied_by != SuppliedBy::Service {
                    descriptor.validations = shared.validations.clone();
                }
            }
            published.insert(spec.name.to_string(), descriptor);
        }
        published
    }

    /// The script options of this connector, over the ones its family publishes, in the order
    /// the catalog lists them.
    #[must_use]
    pub fn listed_connection_options(&self, family_options: Vec<Property>) -> Vec<Property> {
        published_over(
            family_options,
            self.connection_options,
            &connection_properties_section_url(self.connection_type),
        )
    }
}

/// The descriptors `published` state, over the ones `shared` lists: a key only `published`
/// names is added after them, and a key both name is the connector's own descriptor stated
/// where the shared list already holds it, because what the connector publishes about its own
/// key is what a read of that connector answers and the catalog lists a key once.
pub(super) fn published_over(
    mut shared: Vec<Property>,
    published: &[PropertySpec],
    documentation_url: &str,
) -> Vec<Property> {
    for spec in published {
        let stated = spec.property(documentation_url);
        match shared.iter_mut().find(|listed| listed.name == stated.name) {
            Some(listed) => *listed = stated,
            None => shared.push(stated),
        }
    }
    shared
}

/// The same descriptors, each published at the POSITION the connector's own catalog lists it
/// at, the first of them at `1`: the order the catalog records a connector's create
/// properties in is the order a client collects them in, which is what a console renders the
/// fields of its form in. A SCRIPT option is addressed by its key in a map a job writes, so
/// the catalog publishes no position for one.
fn published_in_order(
    mut shared: HashMap<String, Property>,
    published: &[PropertySpec],
    documentation_url: &str,
) -> HashMap<String, Property> {
    for (position, spec) in published.iter().enumerate() {
        let order = i32::try_from(position + 1).unwrap_or(i32::MAX);
        shared.insert(
            spec.name.to_string(),
            ordered(spec.property(documentation_url), order),
        );
    }
    shared
}

/// The catalog of `connection_type`'s own connector, or `None` where the catalog records
/// nothing about that connector beyond what its family publishes.
#[must_use]
pub fn connector_profile(connection_type: &str) -> Option<&'static ConnectorProfile> {
    CONNECTOR_PROFILES
        .iter()
        .find(|profile| profile.connection_type == connection_type)
}

/// What the API version option of a SaaS connector IS, as that connector's catalog publishes
/// it: the version of THAT product's API, named as the product names it.
const fn api_version(description: &'static str) -> PropertySpec {
    PropertySpec::new("API_VERSION", description)
}

/// What the ENTITY option of a SaaS connector IS, as that connector's catalog publishes it:
/// the entity of THAT product a job works on, named as the product names it, matched against
/// the form such a name is written in — a connector whose catalog records neither is published
/// with what every connector reached over a vendor's API states instead
/// ([`ConnectionFamily::listed_connection_options`]).
const fn entity_name(description: &'static str) -> PropertySpec {
    PropertySpec::new(ENTITY_NAME_OPTION, description)
        .required()
        .scoped_to(&[DATA_OPERATION_READ])
        .matching(ENTITY_NAME_PATTERN, ENTITY_NAME_VALIDATION)
}

/// The form the name of an entity of a SaaS product is written in: the name the product's own
/// API addresses the entity by, written as its words and the separators a nested one is
/// addressed through.
const ENTITY_NAME_PATTERN: &str = r"^[A-Za-z0-9_][A-Za-z0-9_./-]*$";

/// What that form requires of the value.
const ENTITY_NAME_VALIDATION: &str = "Entry must be in entity name format";

/// The create properties a relational engine this service ships both a runtime driver and a
/// FEDERATED-CATALOG connector for publishes: the server it runs on and the port it listens
/// on, the database a job reads or writes, whether the connection to it is encrypted, the
/// parameters the driver appends to the URL it connects with, and the casing a federated
/// catalog matches the engine's own object names by. Published in the order a client collects
/// them in.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]): none of it
/// follows from the engine's name, which is why it is recorded per connector.
const FEDERATED_JDBC_PROPERTIES: &[PropertySpec] = &[
    ENGINE_HOST,
    ENGINE_PORT,
    ENGINE_DATABASE,
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
    ENGINE_CATALOG_CASING,
];

/// The same, for an engine a connection reaches AS a database user of its own: the warehouse
/// runs a job's SQL as that user, so which user it is, is a property of the connection.
const FEDERATED_WAREHOUSE_PROPERTIES: &[PropertySpec] = &[
    ENGINE_HOST,
    ENGINE_PORT,
    ENGINE_DATABASE,
    ENGINE_DATABASE_USER,
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
    ENGINE_CATALOG_CASING,
];

/// The create properties a DOCUMENT STORE publishes beside the connection string its driver
/// connects with: the server and port the store is reached on where a connection states its
/// address in parts, the database the credentials are authenticated against, whether the
/// connection is encrypted, and the parameters the driver appends to the address it connects
/// with.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const DOCUMENT_STORE_PROPERTIES: &[PropertySpec] = &[
    PropertySpec::new(
        HOST_PROPERTY,
        "Enter the host name of the document store's server.",
    )
    .documented(),
    PropertySpec::new(
        PORT_PROPERTY,
        "Enter the port that server listens on.",
    )
    .matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
    .documented(),
    PropertySpec::new(
        "AUTHENTICATION_DATABASE",
        "Enter the database of the store this connection's credentials are authenticated \
         against.",
    )
    .documented(),
    ENGINE_ENCRYPTION,
    ENGINE_DRIVER_PARAMETERS,
];

/// The server a relational engine runs on, as its catalog publishes the descriptor.
const ENGINE_HOST: PropertySpec = PropertySpec::new(
    HOST_PROPERTY,
    "Enter the host name of the database server this connection reaches.",
)
.required()
.documented();

/// The port that server listens on; see [`ENGINE_HOST`].
const ENGINE_PORT: PropertySpec = PropertySpec::new(
    PORT_PROPERTY,
    "Enter the port that database server listens on.",
)
.required()
.matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
.documented();

/// The database of that engine a job reads or writes; see [`ENGINE_HOST`].
const ENGINE_DATABASE: PropertySpec = PropertySpec::new(
    DATABASE_PROPERTY,
    "Enter the name of the database a job reads or writes through this connection.",
)
.required()
.documented();

/// The database user a connection reaches such an engine as; see [`ENGINE_HOST`].
const ENGINE_DATABASE_USER: PropertySpec = PropertySpec::new(
    "DB_USER",
    "Enter the database user the engine runs a job's SQL as.",
)
.documented();

/// Whether the connection to the engine is encrypted; see [`ENGINE_HOST`].
const ENGINE_ENCRYPTION: PropertySpec = PropertySpec::new(
    ENGINE_ENCRYPTION_PROPERTY,
    "Select whether the connection to the data store is encrypted.",
)
.admitting(BOOLEAN_CHOICES)
.defaulting_to("false")
.documented();

/// The parameters the driver appends to the address it connects with; see [`ENGINE_HOST`].
const ENGINE_DRIVER_PARAMETERS: PropertySpec = PropertySpec::new(
    "JDBC_PARAMS",
    "Enter the parameters the driver appends to the URL it connects to the engine with.",
)
.documented();

/// The casing a federated catalog matches the engine's own object names by; see
/// [`ENGINE_HOST`].
const ENGINE_CATALOG_CASING: PropertySpec = PropertySpec::new(
    "CATALOG_CASING_FILTER",
    "Enter the casing a federated catalog matches this engine's catalog, schema and table \
     names by.",
)
.documented();

/// The form a port is written in: the number a server listens on, which is a whole number
/// between one and the highest port a TCP endpoint is served on.
const PORT_NUMBER_PATTERN: &str =
    r"^([1-9]\d{0,3}|[1-5]\d{4}|6[0-4]\d{3}|65[0-4]\d{2}|655[0-2]\d|6553[0-5])$";

/// What that form requires of the value.
const PORT_NUMBER_VALIDATION: &str = "Entry must be a port number";

/// The key a multi-tenant SaaS product's own subdomain is addressed by.
const SUBDOMAIN: &str = "SUBDOMAIN";

/// The key the identity provider's own catalog addresses the organization's subdomain by: the
/// provider names its keys itself, so this connector's are the provider's own names and not
/// the keyed names the catalog addresses a tenant by elsewhere ([`SUBDOMAIN`]).
const OKTA_SUBDOMAIN: &str = "yourOktaSubdomain";

/// The key that same catalog addresses the organization's own domain by; see
/// [`OKTA_SUBDOMAIN`].
const OKTA_DOMAIN: &str = "oktaDomain";

/// The key the address of a tenant's own instance of a product is addressed by.
const INSTANCE_URL: &str = "INSTANCE_URL";

/// The form a value admitting the two boolean literals is matched against where the
/// connector publishes the match rather than the pair of values: either literal, however it
/// is capitalised.
const BOOLEAN_LITERAL_PATTERN: &str = "^(?i)(true|false)$";

/// What that form requires of the value.
const BOOLEAN_LITERAL_VALIDATION: &str = "Entry must be true or false";

/// The environments of a product a connection may be created against, where the product runs
/// a separate one for the customer's own trials of it.
const PRODUCT_ENVIRONMENTS: &[PublishedValue] = &[
    described_value(
        PRODUCTION_ENVIRONMENT,
        "The production environment of the product.",
    ),
    described_value(
        SANDBOX_ENVIRONMENT,
        "The customer's own test environment of the product.",
    ),
];

/// The environment of a product its customers' own data lives in, as the catalog names it —
/// the name an environment is published under wherever the document names one: as a value the
/// environment selector admits, and as the label of the address of the authorization server
/// that environment is authorized against.
pub const PRODUCTION_ENVIRONMENT: &str = "Production";

/// The environment a customer tests against; see [`PRODUCTION_ENVIRONMENT`].
pub const SANDBOX_ENVIRONMENT: &str = "Sandbox";

/// The two values a property that takes a boolean admits, each under the label a console
/// renders it as, because the value as written is the literal a request sends rather than a
/// word a user reads.
pub(super) const BOOLEAN_CHOICES: &[PublishedValue] = &[
    described_value("true", "True").named("True"),
    described_value("false", "False").named("False"),
];

/// The form the short code of a Commerce Cloud realm is written in: the realm's own
/// identifier, which is written as letters, digits and separators and addresses the
/// provider's token endpoint.
const SHORT_CODE_PATTERN: &str = r"^[a-zA-Z0-9_-]+$";

/// The form the id of a Commerce Cloud organization is written in: the prefix the provider
/// writes such an id under, followed by the realm and instance it names.
const ORGANIZATION_ID_PATTERN: &str = r"^f_ecom_[a-zA-Z0-9_]+$";

/// The form the id of a Commerce Cloud site is written in: the site's own identifier.
const SITE_ID_PATTERN: &str = r"^[a-zA-Z0-9_-]+$";

/// One row per connector whose own catalog this service records, over the shared descriptors
/// of the family the connector's type is reached by.
///
/// RECORDED catalog data. Each row is the connector's own published configuration: the
/// addresses of the provider's own authorization server, the keys the provider's credential
/// map is keyed by, the tenant keys the product addresses an account by, and the versions of
/// the provider's API the connector reads through. None of it follows from the connection
/// type's name or from its family, which is why it is recorded per connector.
pub const CONNECTOR_PROFILES: &[ConnectorProfile] = &[
    profile("SALESFORCE")
        .properties(&[
            PropertySpec::new(INSTANCE_URL, "Enter your Salesforce instance URL.")
                .required()
                // The address of a tenant's own instance takes the form every address of
                // this document does ([`ENDPOINT_URL_PATTERN`]).
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
                .documented(),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "Select the Salesforce environment to connect to.",
            )
            .required()
            // The environment decides which of the provider's authorization servers the user
            // is sent to, so it is supplied in that exchange rather than on the create.
            .supplied_at_authentication()
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to(PRODUCTION_ENVIRONMENT)
            .documented(),
        ])
        .options(&[
            api_version("Select the Salesforce API version.").required(),
            PropertySpec::new(
                "TRANSFER_MODE",
                "Select the Salesforce API the records are transferred through.",
            )
            .admitting(&[
                described_value("AUTOMATIC", "The API the record volume calls for.")
                    .named("Automatic"),
                described_value("BULKV2", "The Salesforce Bulk API.").named("Bulk API"),
                described_value("REST_SYNC", "The Salesforce REST API.").named("REST API"),
            ])
            .defaulting_to("AUTOMATIC")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "ALLOW_SKIP_COMPOUND_FIELDS",
                "Select whether the compound fields of an entity are skipped rather than read.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "FAIL_ON_FIRST_ERROR",
                "Select whether a transfer stops at the first record Salesforce rejects.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ]),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        .asking_for("api refresh_token offline_access"),
    profile("SALESFORCEPARDOT")
        .properties(&[
            PropertySpec::new(
                "PARDOT_BUSINESS_UNIT_ID",
                "The id of the Salesforce Pardot business unit this connection reads.",
            )
            .required(),
            PropertySpec::new(
                "SALESFORCE_ENVIRONMENT",
                "Select the Salesforce environment to connect to.",
            )
            .required()
            // The same selector the other products of this vendor publish, and for the same
            // reason: it decides which of the provider's authorization servers the user is
            // sent to, so it is supplied in that exchange.
            .supplied_at_authentication()
            .admitting(PRODUCT_ENVIRONMENTS)
            .defaulting_to(PRODUCTION_ENVIRONMENT),
        ])
        .authorization_urls(SALESFORCE_AUTHORIZATION_URLS)
        .token_urls(SALESFORCE_TOKEN_URLS)
        .asking_for("pardot_api refresh_token offline_access"),
    profile("SALESFORCEMARKETINGCLOUD")
        .properties(&[PropertySpec::new(
            SUBDOMAIN,
            "The subdomain of the Salesforce Marketing Cloud tenant this connection reads.",
        )
        .required()])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/authorize",
            "SalesforceMarketingCloud auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.auth.marketingcloudapis.com/v2/token",
            "SalesforceMarketingCloud token URL.",
        )]),
    profile("SALESFORCECOMMERCECLOUD")
        .properties(&[
            PropertySpec::new(
                "SHORT_CODE",
                "Enter the short code of your Commerce Cloud realm.",
            )
            .required()
            // The realm's short code is what the provider's token endpoint is addressed by,
            // so it is supplied in the authorization exchange and not on the create.
            .supplied_at_authentication()
            .matching(SHORT_CODE_PATTERN, "Entry must be in valid short code format"),
            PropertySpec::new(
                "ORGANIZATION_ID",
                "Enter the organization ID of your Commerce Cloud instance.",
            )
            .required()
            .matching(
                ORGANIZATION_ID_PATTERN,
                "Entry must be in valid organization ID format",
            ),
            PropertySpec::new(
                "SITE_ID",
                "Enter the site ID of your Commerce Cloud instance.",
            )
            .required()
            .matching(SITE_ID_PATTERN, "Entry must be in valid site ID format"),
        ])
        .authorization_urls(&[described_value(
            "https://account.demandware.com/dwsso/oauth2/authorize",
            "SalesforceCommerceCloud Production auth code URL.",
        )
        .named(PRODUCTION_ENVIRONMENT)]),
    profile("FACEBOOKADS")
        .options(&[api_version("Select the Facebook Ads API version.")
            .required()
            .admitting(FACEBOOK_GRAPH_API_VERSIONS)
            .defaulting_to("v21.0")])
        .authorization_urls(&[
            described_value(
                "https://www.facebook.com/v17.0/dialog/oauth",
                "FacebookAds v17.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v18.0/dialog/oauth",
                "FacebookAds v18.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v19.0/dialog/oauth",
                "FacebookAds v19.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v20.0/dialog/oauth",
                "FacebookAds v20.0 auth code URL.",
            ),
            described_value(
                "https://www.facebook.com/v21.0/dialog/oauth",
                "FacebookAds v21.0 auth code URL.",
            ),
        ])
        .token_urls(&[
            described_value(
                "https://graph.facebook.com/v17.0/oauth/access_token",
                "FacebookAds v17.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v18.0/oauth/access_token",
                "FacebookAds v18.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v19.0/oauth/access_token",
                "FacebookAds v19.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v20.0/oauth/access_token",
                "FacebookAds v20.0 token URL.",
            ),
            described_value(
                "https://graph.facebook.com/v21.0/oauth/access_token",
                "FacebookAds v21.0 token URL.",
            ),
        ])
        .asking_for("ads_management,ads_read,read_insights,business_management")
        // The provider is asked for access that outlives the user's own session, which is what
        // a refresh token is issued for: the exchange states it and the caller reads it.
        .oauth2(&[PropertySpec::new("AccessType", ACCESS_TYPE_DESCRIPTION)
            .published()
            .supplied_at_authentication()
            .defaulting_to("offline")]),
    profile("FACEBOOKPAGEINSIGHTS")
        .authorization_urls(&[described_value(
            "https://www.facebook.com/v21.0/dialog/oauth",
            "FacebookPageInsights v21.0 auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://graph.facebook.com/v21.0/oauth/access_token",
            "FacebookPageInsights v21.0 token URL.",
        )])
        .asking_for("pages_read_engagement read_insights"),
    profile("INSTAGRAMADS")
        .authorization_urls(&[described_value(
            "https://api.instagram.com/oauth/authorize",
            "InstagramAds auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.instagram.com/oauth/access_token",
            "InstagramAds token URL.",
        )])
        .asking_for("instagram_basic ads_read"),
    profile("DATADOG")
        .credentials(&[
            PropertySpec::new("API_KEY", "Your Datadog API key.")
                .required()
                .credential(),
            PropertySpec::new("APPLICATION_KEY", "Your Datadog application key.")
                .required()
                .credential(),
        ])
        .options(&[api_version("Select the Datadog API version.")
            .required()
            .admitting(&[value("v1"), value("v2")])
            .defaulting_to("v2")]),
    profile("DYNATRACE").credentials(&[PropertySpec::new(
        "apiToken",
        "Your Dynatrace instance's REST API token.",
    )
    .required()
    .credential()]),
    profile("FRESHSALES").credentials(&[
        PropertySpec::new("apiKey", "Your Freshsales API key.")
            .required()
            .credential(),
        PropertySpec::new("apiSecretKey", "Your Freshsales API secret key.")
            .required()
            .credential(),
    ]),
    profile("SENDGRID").credentials(&[PropertySpec::new("apiKey", "Your SendGrid API key.")
        .required()
        .credential()]),
    profile("PENDO")
        .credentials(&[PropertySpec::new(
            "apiKey",
            "Your Pendo integration key.",
        )
        .required()
        .credential()])
        .options(&[
            api_version("Select the Pendo API version.")
                .required()
                .admitting(&[value("v1")])
                .defaulting_to("v1")
                .scoped_to(&[DATA_OPERATION_READ]),
            entity_name("Select the Pendo entity a job reads."),
        ]),
    profile("CIRCLECI").credentials(&[PropertySpec::new(
        "apiToken",
        "Your CircleCI personal API token.",
    )
    .required()
    .credential()]),
    profile("ASANA")
        .properties(&[PropertySpec::new(
            INSTANCE_URL,
            "Enter the address of the Asana API this connection reads through.",
        )
        .required()
        // The address of a tenant's own instance takes the form every address of this
        // document does ([`ENDPOINT_URL_PATTERN`]).
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
        .documented()])
        .credentials(&[PropertySpec::new(
            "patToken",
            "Your Asana personal access token.",
        )
        .required()
        .credential()
        .labelled("PAT Token")])
        // The credential this connector defines is the personal access token the provider
        // issues, so the authentication type it stands for is published as that token's own.
        .authenticating_with("PAT Authentication")
        .authorization_urls(&[described_value(
            "https://app.asana.com/-/oauth_authorize",
            "Asana auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://app.asana.com/-/oauth_token",
            "Asana token URL.",
        )]),
    profile("BIGQUERY").credentials(&[PropertySpec::new(
        "credentials",
        "Your Google Cloud service account key, base64 encoded.",
    )
    .required()
    .credential()]),
    // The ads platform whose API is called with a developer token issued to the account the
    // calls are made under, and on behalf of the manager account that account belongs to: both
    // are the connection's own properties rather than credentials, because neither authorizes
    // the call — the access token does.
    profile("GOOGLEADS")
        .properties(&[
            PropertySpec::new(
                "DEVELOPER_TOKEN",
                "Enter the developer token the Google Ads API Center granted your account's \
                 API access under.",
            )
            .required()
            .matching(
                GOOGLE_ADS_DEVELOPER_TOKEN_PATTERN,
                "Entry must be in valid developer token format",
            )
            .documented(),
            PropertySpec::new(
                "MANAGER_ID",
                "Enter the customer ID of the Google Ads manager account the API calls are made \
                 on behalf of.",
            )
            // A connection reading the account's own data names no manager account, so the
            // value is one a create may leave unset.
            .labelled("Manager Account ID")
            .matching(
                GOOGLE_ADS_CUSTOMER_ID_PATTERN,
                "Entry must be in valid customer ID format",
            )
            .documented(),
        ])
        .authorization_urls(GOOGLE_ADS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_ADS_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/adwords"),
    profile("GOOGLESHEETS")
        .authorization_urls(GOOGLE_SHEETS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_SHEETS_TOKEN_URLS)
        // The code itself is published with this connector's own account of what it is: the
        // value the third leg of the authorization-code grant exchanges for a token. So are the
        // token the exchange yields and the access that token is asked for, each named as this
        // product's own catalog names it.
        .oauth2(&[
            PropertySpec::new(
                "AuthorizationCode",
                "The OAuth2 authorization code that can be exchanged for an access token or refresh \
                 token.",
            ),
            PropertySpec::new(
                "ACCESS_TOKEN",
                "OAuth2 access token for authenticating with Google Sheets.",
            )
            .credential(),
            PropertySpec::new(
                "Scope",
                "Scopes further define the access this connection's access token is requested \
                 with, as Google Sheets names them.",
            )
            .published(),
        ])
        .asking_for("https://www.googleapis.com/auth/spreadsheets.readonly"),
    profile("GOOGLEANALYTICS4")
        .authorization_urls(GOOGLE_ANALYTICS_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_ANALYTICS_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/analytics.readonly"),
    profile("GOOGLESEARCHCONSOLE")
        .authorization_urls(GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS)
        .token_urls(GOOGLE_SEARCH_CONSOLE_TOKEN_URLS)
        .asking_for("https://www.googleapis.com/auth/webmasters.readonly"),
    // The object store of the same vendor, reached not through its authorization server but
    // with the service-account key its connector is given — the same credential the vendor's
    // warehouse connector takes, under the key that connector publishes.
    profile("GOOGLECLOUDSTORAGE").credentials(&[PropertySpec::new(
        "credentials",
        "Your Google Cloud service account key, base64 encoded.",
    )
    .required()
    .credential()]),
    profile("HUBSPOT")
        .authorization_urls(&[described_value(
            "https://app.hubspot.com/oauth/authorize",
            "HubSpot auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.hubapi.com/oauth/v1/token",
            "HubSpot token URL.",
        )])
        .oauth2(&[PropertySpec::new("AuthorizationCode", "Authorization Code.")])
        .asking_for("crm.objects.contacts.read"),
    profile("SLACK")
        .authorization_urls(&[described_value(
            "https://slack.com/oauth/v2/authorize",
            "Slack auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://slack.com/api/oauth.v2.access",
            "Slack token URL.",
        )])
        .asking_for("channels:read users:read"),
    profile("ZENDESK")
        .properties(&[
            PropertySpec::new(
                SUBDOMAIN,
                "The subdomain of the Zendesk account this connection reads.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the Zendesk account this connection reads.",
            )
            .required()
            // The address of a tenant's own instance takes the form every address of this
            // document does ([`ENDPOINT_URL_PATTERN`]).
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .options(&[api_version("Select the Zendesk API version.")
            .required()
            .admitting(&[value("v2")])
            .defaulting_to("v2")
            .scoped_to(&[DATA_OPERATION_READ])])
        .authorization_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/authorizations/new",
            "Zendesk auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{SUBDOMAIN}.zendesk.com/oauth/tokens",
            "Zendesk token URL.",
        )])
        // The connector publishes its own account of the endpoint the user is sent to, which
        // names the product and the environment of it the published address addresses.
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Select an authentication code URL to access Zendesk Production (default option).",
        )
        .published()])
        .asking_for("read write"),
    profile("JIRACLOUD")
        // The site the issues are read from is the tenant's own Atlassian domain, which is what
        // a create of such a connection has to name.
        .properties(&[PropertySpec::new(
            "DOMAIN_URL",
            "Enter the URL of the Jira Cloud site this connection reads.",
        )
        .required()
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)])
        .authorization_urls(&[described_value(
            "https://auth.atlassian.com/authorize",
            "JiraCloud auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://auth.atlassian.com/oauth/token",
            "JiraCloud token URL.",
        )])
        .asking_for("read:jira-work offline_access"),
    profile("SERVICENOW")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the ServiceNow instance this connection reads.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                SUBDOMAIN,
                "The subdomain of the ServiceNow instance this connection reads.",
            )
            .required(),
        ])
        .authorization_urls(&[described_value(
            "https://{INSTANCE_URL}/oauth_auth.do",
            "ServiceNow auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{INSTANCE_URL}/oauth_token.do",
            "ServiceNow token URL.",
        )]),
    // The marketing automation product whose REST API is addressed on the account's own
    // Munchkin-identified endpoint: the account id is what both the provider's token endpoint
    // and the API itself are addressed by, so the catalog publishes it as a create property
    // beside the address of the account's instance.
    // The provider authorizes the client APPLICATION rather than a user, so the grant its
    // token is obtained by is the client-credentials one, and it runs one token endpoint per
    // subscription, addressed by the subscription's own Munchkin id: the address is the
    // caller's to write when the connection is created, and the form it takes is the one a
    // Marketo token endpoint is written in.
    profile("MARKETO")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .properties(&[
            PropertySpec::new(
                "MUNCHKIN_ID",
                "Enter the Munchkin ID of your Marketo account.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the URL of your Marketo instance.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .token_urls(&[described_value(
            "https://{MUNCHKIN_ID}.mktorest.com/identity/oauth/token",
            "Marketo token URL.",
        )])
        .oauth2(&[PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
            .required()
            .matching(
                MARKETO_TOKEN_URL_PATTERN,
                "entry must be in valid marketo token url",
            )]),
    profile("ZOOM")
        .authorization_urls(&[described_value(
            "https://zoom.us/oauth/authorize",
            "Zoom auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://zoom.us/oauth/token",
            "Zoom token URL.",
        )]),
    profile("INTERCOM")
        .authorization_urls(&[described_value(
            "https://app.intercom.com/oauth",
            "Intercom auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.intercom.io/auth/eagle/token",
            "Intercom token URL.",
        )]),
    profile("QUICKBOOKS")
        .properties(&[
            PropertySpec::new(
                "REALM_ID",
                "The id of the QuickBooks company this connection reads.",
            )
            .required(),
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the QuickBooks API this connection reads the company through.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .authorization_urls(&[described_value(
            "https://appcenter.intuit.com/connect/oauth2",
            "QuickBooks auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer",
            "QuickBooks token URL.",
        )])
        .asking_for("com.intuit.quickbooks.accounting"),
    profile("MAILCHIMP")
        .authorization_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/authorize",
            "Mailchimp auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.mailchimp.com/oauth2/token",
            "Mailchimp token URL.",
        )]),
    profile("GITLAB")
        .authorization_urls(&[described_value(
            "https://gitlab.com/oauth/authorize",
            "GitLab auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://gitlab.com/oauth/token",
            "GitLab token URL.",
        )])
        .asking_for("read_api"),
    profile("LINKEDIN")
        .authorization_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/authorization",
            "LinkedIn auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://www.linkedin.com/oauth/v2/accessToken",
            "LinkedIn token URL.",
        )])
        .asking_for("r_ads_reporting r_organization_social"),
    profile("SNAPCHATADS")
        .authorization_urls(&[described_value(
            "https://accounts.snapchat.com/accounts/oauth2/auth",
            "SnapchatAds auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://accounts.snapchat.com/login/oauth2/access_token",
            "SnapchatAds token URL.",
        )])
        .asking_for("snapchat-marketing-api"),
    // The collaboration platform whose records are read through the provider's graph API: the
    // tenant its authorization server is addressed by is what a create of such a connection
    // names, because both endpoints of the exchange are that tenant's own.
    profile("MICROSOFTTEAMS")
        .properties(&[PropertySpec::new(
            "TENANT_ID",
            "Enter the id of the Microsoft Entra tenant this connection authorizes against.",
        )
        .required()
        // The tenant is what the provider's endpoints are addressed by, so it is supplied in
        // the authorization exchange rather than on the create.
        .supplied_at_authentication()
        .documented()])
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/{TENANT_ID}/oauth2/v2.0/authorize",
            "MicrosoftTeams auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/{TENANT_ID}/oauth2/v2.0/token",
            "MicrosoftTeams token URL.",
        )])
        .asking_for("offline_access https://graph.microsoft.com/.default"),
    profile("MICROSOFTDYNAMICS365CRM")
        // The provider addresses the tenant's own authorization server and the organization's
        // own API host, so a create of such a connection names both: the tenant it authorizes
        // against and the instance of the product the records are read from.
        .properties(&[
            PropertySpec::new(
                "TENANT_URL",
                "Enter the URL of the Microsoft Entra tenant this connection authorizes against.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the URL of the Dynamics 365 organization this connection reads.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftDynamics365Crm auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftDynamics365Crm token URL.",
        )]),
    profile("MICROSOFTDYNAMIC365FINANCEANDOPS")
        .authorization_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "MicrosoftDynamic365FinanceAndOps auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "MicrosoftDynamic365FinanceAndOps token URL.",
        )]),
    profile("ZOHOCRM")
        .authorization_urls(&[described_value(
            "https://accounts.zoho.com/oauth/v2/auth",
            "ZohoCrm auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://accounts.zoho.com/oauth/v2/token",
            "ZohoCrm token URL.",
        )])
        .asking_for("ZohoCRM.modules.READ"),
    profile("SMARTSHEET")
        .authorization_urls(&[described_value(
            "https://app.smartsheet.com/b/authorize",
            "Smartsheet auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://api.smartsheet.com/2.0/token",
            "Smartsheet token URL.",
        )])
        .asking_for("READ_SHEETS"),
    profile("DOCUSIGNMONITOR")
        // The provider runs one authorization server per environment of the product and the
        // CALLER writes the one its own account lives on, picked from the two the catalog
        // publishes.
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Docusign Monitor auth code URL.",
        )
        .admitting(DOCUSIGN_AUTHORIZATION_URLS)
        .defaulting_to("https://account.docusign.com/oauth/auth")])
        .token_urls(&[described_value(
            "https://account.docusign.com/oauth/token",
            "Docusign Monitor token URL.",
        )])
        .asking_for("extended"),
    profile("PAYPAL")
        .authorization_urls(&[described_value(
            "https://www.paypal.com/connect",
            "PayPal auth code URL.",
        )])
        .token_urls(PAYPAL_TOKEN_URLS)
        // The provider runs one token endpoint per environment of the product and the CALLER
        // writes the one its account lives on, so the address is stated when the connection is
        // created and matched against the form a PayPal token endpoint is written in.
        .oauth2(&[PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
            .required()
            .matching(PAYPAL_TOKEN_URL_PATTERN, "entry must be in valid paypal token url")]),
    profile("ADOBEANALYTICS")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the address of the Adobe Analytics API this connection reads through.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
            .documented(),
            PropertySpec::new(
                "X_API_KEY",
                "Enter the API key of the Adobe developer project this connection reads as.",
            )
            .required()
            .documented(),
        ])
        .options(&[api_version("Select the Adobe Analytics API version.")
            .required()
            .admitting(&[value("2.0")])
            .defaulting_to("2.0")
            .scoped_to(&[DATA_OPERATION_READ])])
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Adobe Analytics auth code URL.",
        )
        .published()
        .defaulting_to("https://ims-na1.adobelogin.com/ims/authorize/v2")])
        .asking_for(
            "openid,read_organizations,additional_info.projectedProductContext,\
             additional_info.job_function",
        ),
    profile("BLACKBAUD")
        .properties(&[PropertySpec::new(
            "SUBSCRIPTION_KEY",
            "Enter the subscription key of your Blackbaud SKY API subscription.",
        )
        .required()
        .documented()])
        .options(&[api_version("Select the Blackbaud SKY API version.")
            .required()
            .admitting(&[described_value(
                "v1",
                "The v1 release of the Blackbaud SKY API.",
            )])
            .defaulting_to("v1")
            .scoped_to(&[DATA_OPERATION_READ])])
        .oauth2(&[PropertySpec::new(
            "AuthorizationCodeUrl",
            "Blackbaud Raiser's Edge auth code URL.",
        )
        .published()
        .defaulting_to("https://app.blackbaud.com/oauth/authorize")])
        .token_urls(&[described_value(
            "https://oauth2.sky.blackbaud.com/token",
            "Blackbaud Raiser's Edge token URL.",
        )]),
    // The provider authorizes the client APPLICATION rather than a user, so the grant its
    // token is obtained by is the client-credentials one and the credentials that grant calls
    // for are the ones a create of such a connection states.
    profile("DOMO")
        .granting(OAUTH2_GRANT_CLIENT_CREDENTIALS)
        .oauth2(&[
            PropertySpec::new("TokenUrl", "Domo token URL.")
                .required()
                .published()
                .supplied_at_connection_creation()
                .defaulting_to("https://api.domo.com/oauth/token"),
            // What the provider's authorization server asks the user for is published by this
            // connector as the consent its own exchange asks for.
            PropertySpec::new("Prompt", PROMPT_DESCRIPTION)
                .published()
                .supplied_at_authentication()
                .defaulting_to("consent"),
        ])
        .asking_for("data"),
    profile("MONDAY")
        .credentials(&[PropertySpec::new(
            "personalAccessToken",
            "Your monday.com personal API token.",
        )
        .required()
        .credential()])
        .oauth2(&[
            PropertySpec::new("AuthorizationCodeUrl", "Monday authorization code URL.")
                .published()
                .defaulting_to("https://auth.monday.com/oauth2/authorize"),
            PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
                .required()
                .defaulting_to("https://auth.monday.com/oauth2/token")
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .asking_for("me:read boards:read"),
    profile("NETSUITEERP")
        .properties(&[
            PropertySpec::new(
                "ACCOUNT_ID",
                "Enter the id of the NetSuite account this connection reads.",
            )
            .required()
            .documented(),
            PropertySpec::new(
                INSTANCE_URL,
                "Enter the address of the NetSuite REST endpoint of that account.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
            .documented(),
        ])
        // Both endpoints of the provider are the ACCOUNT's own, addressed by the account id,
        // so the authorization server the user is sent to is published per account and the
        // token endpoint is written by the caller.
        .oauth2(&[
            PropertySpec::new("AuthorizationCodeUrl", "NetSuiteERP authorization code URL.")
                .published()
                .defaulting_to(
                    "https://{ACCOUNT_ID}.app.netsuite.com/app/login/oauth2/authorize.nl",
                ),
            PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
                .required()
                .defaulting_to(
                    "https://{ACCOUNT_ID}.suitetalk.api.netsuite.com/services/rest/auth/oauth2/v1/token",
                )
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .asking_for("rest_webservices"),
    profile("PRODUCTBOARD")
        .credentials(&[PropertySpec::new(
            "accessToken",
            "Your Productboard access token.",
        )
        .required()
        .credential()])
        .oauth2(&[
            PropertySpec::new("AuthorizationCodeUrl", "Productboard authorization code URL.")
                .published()
                .defaulting_to("https://app.productboard.com/oauth2/authorize"),
            PropertySpec::new("TokenUrl", TOKEN_URL_DESCRIPTION)
                .required()
                .defaulting_to("https://app.productboard.com/oauth2/token")
                .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ]),
    profile("FRESHDESK").properties(&[PropertySpec::new(
        SUBDOMAIN,
        "The subdomain of the Freshdesk account this connection reads.",
    )
    .required()]),
    // The customer-service platform whose API is called with an API key the account issues,
    // read one version of that API at a time.
    profile("KUSTOMER")
        .credentials(&[PropertySpec::new("apiKey", "Your Kustomer API key.")
            .required()
            .credential()])
        .options(&[api_version("Select the Kustomer API version.")
            .required()
            .admitting(&[value("v1")])
            .defaulting_to("v1")
            .scoped_to(&[DATA_OPERATION_READ])]),
    // The identity provider reached either through its own authorization server or with an API
    // token the organization issues, whose key the connector itself defines. Both its
    // endpoints are the organization's own, addressed on the tenant's subdomain.
    profile("OKTA")
        .properties(&[
            PropertySpec::new(
                OKTA_SUBDOMAIN,
                "Enter the subdomain of the Okta organization this connection reads.",
            )
            .required()
            // The subdomain is what the provider's endpoints are addressed by, so it is
            // supplied in the authorization exchange rather than on the create.
            .supplied_at_authentication(),
            PropertySpec::new(
                OKTA_DOMAIN,
                "Enter the URL of that organization's own Okta domain.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
        ])
        .credentials(&[PropertySpec::new(
            "OktaApiToken",
            "The API token the Okta organization issues this connection.",
        )
        .required()
        .credential()])
        .authorization_urls(&[described_value(
            "https://{yourOktaSubdomain}.okta.com/oauth2/v1/authorize",
            "Okta auth code URL.",
        )])
        .token_urls(&[described_value(
            "https://{yourOktaSubdomain}.okta.com/oauth2/v1/token",
            "Okta token URL.",
        )])
        .asking_for("okta.users.read"),
    profile("WOOCOMMERCE").properties(&[PropertySpec::new(
        INSTANCE_URL,
        "The URL of the WooCommerce store this connection reads.",
    )
    .required()]),
    profile("SAPODATA")
        .properties(&[
            PropertySpec::new(
                INSTANCE_URL,
                "The URL of the SAP application host this connection reads.",
            )
            .required()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
            PropertySpec::new(
                "SERVICE_PATH",
                "The path of the OData service the application host serves the entities under.",
            )
            .required(),
            PropertySpec::new(
                "PORT_NUMBER",
                "The port the application host serves that service on.",
            )
            .required(),
            PropertySpec::new(
                "CLIENT_NUMBER",
                "The client of the SAP system the connection logs on to.",
            )
            .required(),
            PropertySpec::new(
                "LOGON_LANGUAGE",
                "The language the connection logs on with.",
            ),
        ])
        .options(&[PropertySpec::new(
            "PAGE_SIZE",
            "The number of records the service returns per page of a read.",
        )
        .scoped_to(&[DATA_OPERATION_READ])])
        .credentials(&[
            PropertySpec::new(
                "basicAuthUsername",
                "The user the connection logs on to the SAP system as.",
            )
            .required()
            .credential(),
            PropertySpec::new(
                "basicAuthPassword",
                "The password of that user.",
            )
            .required()
            .credential(),
            PropertySpec::new(
                "basicAuthDisableSSO",
                "Whether the logon bypasses the system's single sign-on.",
            )
            .credential()
            .matching(BOOLEAN_LITERAL_PATTERN, BOOLEAN_LITERAL_VALIDATION),
            PropertySpec::new(
                "customAuthenticationType",
                "Which of the connector's own authentication modes the logon uses.",
            )
            .required()
            .credential(),
        ]),
    profile("TWILIO")
        .properties(&[PropertySpec::new(
            "EDGE_LOCATION",
            "The edge location of the Twilio network the requests are sent through.",
        )])
        .credentials(&[
            PropertySpec::new("accountSID", "The SID of your Twilio account.")
                .required()
                .credential(),
            PropertySpec::new("authToken", "The auth token of that account.")
                .required()
                .credential(),
        ]),
    // The relational engines, each publishing the port its own server listens on unless a
    // create states another. The engines this service ships a FEDERATED-CATALOG connector for
    // beside the runtime driver publish their own create properties and their own
    // per-environment configurations too ([`FEDERATED_JDBC_PROPERTIES`],
    // [`FEDERATED_JDBC_ENVIRONMENTS`]): such an engine states the encryption of the connection
    // under its own key, which both runtimes address by the legacy JDBC key instead.
    profile("MYSQL")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("3306")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("POSTGRESQL")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("5432")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("ORACLE")
        .properties(FEDERATED_JDBC_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("1521")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    profile("SQLSERVER").listening_on("1433"),
    profile("AZURESQL").listening_on("1433"),
    profile("SYNAPSE").listening_on("1433"),
    profile("DB2").listening_on("50000"),
    profile("DB2AS400").listening_on("446"),
    profile("SAPHANA").listening_on("30015"),
    profile("CLOUDERAHIVE").listening_on("10000"),
    profile("CLOUDERAIMPALA").listening_on("21050"),
    // The wide-column store reached through two servers rather than one: its own master node
    // and the ZooKeeper quorum the cluster's state is held in, each on the port that service
    // listens on. A federated query reaches the cluster through this service's own connector,
    // which is handed the cluster's Kerberos configuration beside the bucket it spills through
    // ([`HBASE_ENVIRONMENTS`]).
    profile("HBASE")
        .properties(&[
            PropertySpec::new(
                HOST_PROPERTY,
                "Enter the host name of the HBase master node of the cluster this connection \
                 reaches.",
            )
            .required()
            .documented(),
            PropertySpec::new(
                "HBASE_PORT",
                "Enter the port the HBase master node of that cluster serves on.",
            )
            .required()
            .labelled("HBase Port")
            .matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
            .documented(),
            PropertySpec::new(
                "ZOOKEEPER_PORT",
                "Enter the port the ZooKeeper quorum of that cluster serves on.",
            )
            .required()
            .labelled("ZooKeeper Port")
            .matching(PORT_NUMBER_PATTERN, PORT_NUMBER_VALIDATION)
            .documented(),
        ])
        .in_environments(HBASE_ENVIRONMENTS),
    profile("TERADATA")
        .listening_on("1025")
        .in_environments(STAGED_LOAD_ENVIRONMENTS),
    profile("TERADATANOS").listening_on("1025"),
    profile("VERTICA")
        .listening_on("5433")
        .in_environments(EXPORTING_WAREHOUSE_ENVIRONMENTS),
    // The Amazon Web Services services whose Spark options are the service client's own.
    //
    // What the key-value store's own connector takes is DOCUMENTED by this service, and the
    // catalog lists those options the way that documentation does: the options of a READ first
    // — the table it reads, the share of the table's read capacity it consumes, the number of
    // splits it is parallelised over and the frame it is loaded into — and then the options of
    // a WRITE, its table and the share of the write capacity it consumes. Each table has to be
    // named, each capacity share defaults to half of the table's, and a read is split once
    // unless the job asks for more.
    profile("DYNAMODB")
        .options(&[
            PropertySpec::new(
                "dynamodb.input.tableName",
                "The DynamoDB table to read from.",
            )
            .required()
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.throughput.read.percent",
                "The percentage of read capacity units (RCU) to use.",
            )
            .defaulting_to("0.5")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.splits",
                "The number of splits this DynamoDB table is partitioned into while reading.",
            )
            .defaulting_to("1")
            .scoped_to(&[DATA_OPERATION_READ]),
            PropertySpec::new(
                "dynamodb.use.dataframe",
                "Whether the table is read into a DataFrame rather than a DynamicFrame.",
            )
            .admitting(BOOLEAN_CHOICES)
            .defaulting_to("false")
            .scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE]),
            PropertySpec::new(
                "dynamodb.output.tableName",
                "The DynamoDB table to write to.",
            )
            .required()
            .scoped_to(&[DATA_OPERATION_WRITE]),
            PropertySpec::new(
                "dynamodb.throughput.write.percent",
                "The percentage of write capacity units (WCU) to use.",
            )
            .defaulting_to("0.5")
            .scoped_to(&[DATA_OPERATION_WRITE]),
            REGION_OPTION,
        ])
        // Recorded: the store is queried through a FEDERATED CATALOG as well as from the Spark
        // runtime, and the federated query's own spill is what that environment is configured
        // with ([`FEDERATED_QUERY_ENVIRONMENTS`]).
        .in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("CLOUDWATCH").options(&[REGION_OPTION]),
    profile("CLOUDWATCHMETRICS").options(&[REGION_OPTION]),
    profile("TIMESTREAM").options(&[REGION_OPTION]),
    // The connectors reached with a key or a token the vendor issues rather than through an
    // authorization server. Each publishes the BASE ADDRESS of the vendor's own API as the
    // value its `URL` property takes when a create states none ([`published_base_address`]),
    // and the KEYS its credential map is keyed by — the keys
    // `AuthenticationConfigurationInput$CustomAuthenticationCredentials` is addressed with,
    // "the connector itself defines" them, so a create of such a connection states its
    // credential under the key published here and under no other.
    profile("ADYEN")
        .properties(&[published_base_address("https://management-live.adyen.com")])
        .credentials(&[PropertySpec::new("api_key", "Your Adyen API key.")
            .required()
            .credential()]),
    profile("AIRSHIP")
        .properties(&[published_base_address("https://go.airship.com")])
        .credentials(&[PropertySpec::new("access_token", "Your Airship bearer token.")
            .required()
            .credential()]),
    // Reached with the account's own key pair, which that product's API takes as a user name
    // and a password — so its credentials are the modelled basic ones rather than a credential
    // map of the connector's own, and the catalog publishes no credential key for it.
    profile("AMPLITUDE")
        .properties(&[published_base_address("https://amplitude.com")]),
    profile("ANTHROPIC")
        .properties(&[published_base_address("https://api.anthropic.com")])
        .credentials(&[PropertySpec::new("apiKey", "Your Anthropic API key.")
            .required()
            .credential()]),
    profile("APOLLO")
        .properties(&[published_base_address("https://api.apollo.io")])
        .credentials(&[PropertySpec::new("apiKey", "Your Apollo API key.")
            .required()
            .credential()]),
    // The LAKEHOUSE and TABLE-CATALOG connectors
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows): each
    // publishes the port its engine's server listens on or the address of the provider's own
    // token endpoint, and the table catalogs publish the key their bearer token is supplied
    // under.
    profile("DATABRICKS")
        // The SQL warehouse of a workspace is reached over HTTPS on the workspace's own host,
        // and the warehouse within it by the path the workspace publishes it on. The token
        // endpoint is the workspace's own, so the published address is addressed on that host.
        .listening_on("443")
        .properties(&[PropertySpec::new(
            "HTTP_PATH",
            "Enter the HTTP path of the SQL warehouse a job runs its statements against.",
        )
        .required()])
        .token_urls(&[described_value(
            "https://{HOST}/oidc/v1/token",
            "Databricks token URL.",
        )])
        .asking_for("all-apis"),
    profile("DATABRICKSICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS),
    profile("ICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS),
    profile("SNOWFLAKEICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS),
    profile("WORKDAYICEBERGRESTCATALOG")
        .properties(ICEBERG_REST_CATALOG_PROPERTIES)
        .credentials(ICEBERG_REST_CATALOG_CREDENTIALS),
    profile("SNOWFLAKE").listening_on("443"),
    // The warehouse a job's SQL is run by AS a database user of the warehouse, which is what
    // its own create properties publish beside the ones every federated engine does
    // ([`FEDERATED_WAREHOUSE_PROPERTIES`]).
    profile("REDSHIFT")
        .properties(FEDERATED_WAREHOUSE_PROPERTIES)
        .replacing(&[ENFORCE_SSL_PROPERTY])
        .listening_on("5439")
        .in_environments(FEDERATED_JDBC_ENVIRONMENTS),
    // The document stores, reached by the one connection string their driver connects with and
    // publishing the parts of that address, the database their credentials are authenticated
    // against and the encryption of the connection beside it ([`DOCUMENT_STORE_PROPERTIES`]),
    // on the port such a store's own server listens on.
    profile("MONGODB")
        .properties(DOCUMENT_STORE_PROPERTIES)
        .listening_on("27017")
        .in_environments(DOCUMENT_STORE_ENVIRONMENTS),
    profile("DOCUMENTDB")
        .properties(DOCUMENT_STORE_PROPERTIES)
        .listening_on("27017")
        .in_environments(DOCUMENT_STORE_ENVIRONMENTS),
    // The search engine reached over its own HTTP API: a create names the endpoint of the
    // domain it serves, and what each runtime is configured with is its own connector's
    // settings ([`SEARCH_ENGINE_ENVIRONMENTS`]).
    profile("OPENSEARCH")
        .properties(&[PropertySpec::new(
            "DOMAIN_ENDPOINT",
            "Enter the endpoint of the search domain this connection reads and writes.",
        )
        .required()
        .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION)
        .documented()])
        .in_environments(SEARCH_ENGINE_ENVIRONMENTS),
    // The product-analytics platform whose API is called with the user name and the secret of a
    // SERVICE ACCOUNT of the project, which is what that provider calls the two halves of an
    // account's own credential, read one version of that API at a time.
    profile("MIXPANEL")
        .basic_credentials(&[
            PropertySpec::new(
                USERNAME_PROPERTY,
                "The user name of the Mixpanel service account this connection reads the \
                 project as.",
            )
            .required()
            .credential()
            .labelled("Service Account Username"),
            PropertySpec::new(
                PASSWORD_PROPERTY,
                "The secret of that Mixpanel service account.",
            )
            .required()
            .credential()
            .labelled("Service Account Secret"),
        ])
        .options(&[
            api_version("Select the Mixpanel API version.")
                .required()
                .admitting(&[value("2.0")])
                .defaulting_to("2.0")
                .scoped_to(&[DATA_OPERATION_READ]),
            entity_name("Select the Mixpanel entity a job reads."),
        ]),
    // The stores a FEDERATED CATALOG queries through a connector of this service's own
    // ([`CONNECTION_TYPE_CATALOG`](super::CONNECTION_TYPE_CATALOG) records their rows): the
    // engine running the federated query hands the connector a bucket to spill to, so what that
    // environment is configured with is where the spill is written and how it is encrypted
    // ([`FEDERATED_QUERY_ENVIRONMENTS`]), exactly as it is for the stores the catalog already
    // publishes for a federated query.
    profile("HORTONWORKSHIVE").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("MSK").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("NEPTUNE").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
    profile("REDIS").in_environments(FEDERATED_QUERY_ENVIRONMENTS),
];

/// The create properties a table catalog read over the Iceberg REST protocol publishes beside
/// the ones every source reached by REST requests carries: the WAREHOUSE the catalog serves,
/// which is the one thing a client has to name beyond the catalog's own address — the
/// identifier the protocol's own catalog configuration is addressed with.
const ICEBERG_REST_CATALOG_PROPERTIES: &[PropertySpec] = &[PropertySpec::new(
    "WAREHOUSE",
    "Enter the identifier of the warehouse the REST catalog serves.",
)
.required()];

/// The key such a catalog's own credential map is keyed by: the bearer token its REST API is
/// called with, which is the credential a connection of it carries where the caller holds a
/// token of the vendor's rather than authorizing through the vendor's authorization server.
const ICEBERG_REST_CATALOG_CREDENTIALS: &[PropertySpec] = &[PropertySpec::new(
    "token",
    "The bearer token the REST catalog's API is called with.",
)
.required()
.credential()];

/// The `URL` descriptor a connector reached over the vendor's own API publishes: the key a
/// create states the base address under ([`BASE_URL_PROPERTY`](super::BASE_URL_PROPERTY)),
/// published with what that value is and with the address the connector reaches when a create
/// states none.
///
/// `default_address` is the base address of the VENDOR's own API, which is the value the
/// connector is configured with unless a create overrides it — an account on a tenant of its
/// own states that tenant's address instead.
const fn published_base_address(default_address: &'static str) -> PropertySpec {
    PropertySpec::new(BASE_URL_PROPERTY, BASE_URL_DESCRIPTION).defaulting_to(default_address)
}

/// The option a job names the Region of the Amazon Web Services service it reaches under,
/// which is the service client's own setting rather than a property of the connection: it
/// applies to a read and to a write alike, because it is where the service is reached and not
/// what is done there, and its value is written in the form this cloud names its Regions in.
const REGION_OPTION: PropertySpec = PropertySpec::new(
    "REGION",
    "The Region the service is reached in, when it is not the Region the job runs in.",
)
.scoped_to(&[DATA_OPERATION_READ, DATA_OPERATION_WRITE])
.matching(REGION_PATTERN, REGION_VALIDATION);

/// The form a Region of this cloud is named in: the geography it is in, the areas within that
/// geography it is named by, and the number of the Region there — so `us-east-1` and
/// `us-gov-west-1` alike are admitted and a name written in any other form is not.
const REGION_PATTERN: &str = r"^[a-z]{2}(-[a-z]+)+-\d+$";

/// What that form requires of the value.
const REGION_VALIDATION: &str = "Entry must be in AWS Region format";

/// The address of the Salesforce authorization server, one per environment of the product,
/// each under the label of the environment it authorizes against
/// ([`PRODUCTION_ENVIRONMENT`]).
const SALESFORCE_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/authorize",
        "Salesforce Production auth code URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://test.salesforce.com/services/oauth2/authorize",
        "Salesforce Sandbox auth code URL.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The address of the Salesforce token endpoint, one per environment of the product; see
/// [`SALESFORCE_AUTHORIZATION_URLS`].
const SALESFORCE_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://login.salesforce.com/services/oauth2/token",
        "Salesforce Production token URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://test.salesforce.com/services/oauth2/token",
        "Salesforce Sandbox token URL.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The address of the PayPal token endpoint, one per environment of the product, each under
/// the label of the environment it issues tokens for ([`PRODUCTION_ENVIRONMENT`]).
const PAYPAL_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://api-m.paypal.com/v1/oauth2/token",
        "PayPal Production token URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api-m.sandbox.paypal.com/v1/oauth2/token",
        "PayPal Sandbox token URL.",
    )
    .named(SANDBOX_ENVIRONMENT),
];

/// The form a connector's own token endpoint is written in, where the catalog publishes one
/// rather than the form every address of this document takes: the address of THAT provider's
/// token endpoint, with the tenant, environment or account part of it left to the value. What
/// such a form requires of the value is worded the way the catalog words it for the connector
/// — a valid token URL of that connector — rather than the form of an address in general
/// ([`ENDPOINT_URL_PATTERN`]).
const PAYPAL_TOKEN_URL_PATTERN: &str =
    r"^https://api(-m)?(\.sandbox)?\.paypal\.com/v1/oauth2/token$";

/// See [`PAYPAL_TOKEN_URL_PATTERN`]: the endpoint of ONE subscription of the product,
/// addressed by that subscription's own Munchkin id.
const MARKETO_TOKEN_URL_PATTERN: &str =
    r"^https://[a-zA-Z0-9-]+\.mktorest\.com/identity/oauth/token$";

/// The address of Google's own authorization server, as the catalog publishes it for the
/// connector reading that vendor's ADS product: the one authorization server every connector
/// reading a Google product is authorized through, published with this product's own account
/// of the endpoint, because what the catalog publishes about a member is recorded per connector
/// even where two connectors are authorized at one address.
const GOOGLE_ADS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Ads auth code URL.",
)];

/// The address of Google's own token endpoint, as that same connector publishes it; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_ADS_TOKEN_URLS: &[PublishedValue] =
    &[described_value(GOOGLE_TOKEN_ENDPOINT, "Google Ads token URL.")];

/// The same two addresses, as the SPREADSHEET connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_SHEETS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Sheets auth code URL.",
)];

/// See [`GOOGLE_SHEETS_AUTHORIZATION_URLS`].
const GOOGLE_SHEETS_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Sheets token URL.",
)];

/// The same two addresses, as the ANALYTICS connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_ANALYTICS_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Analytics 4 auth code URL.",
)];

/// See [`GOOGLE_ANALYTICS_AUTHORIZATION_URLS`].
const GOOGLE_ANALYTICS_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Analytics 4 token URL.",
)];

/// The same two addresses, as the SEARCH CONSOLE connector publishes them; see
/// [`GOOGLE_ADS_AUTHORIZATION_URLS`].
const GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_AUTHORIZATION_ENDPOINT,
    "Google Search Console auth code URL.",
)];

/// See [`GOOGLE_SEARCH_CONSOLE_AUTHORIZATION_URLS`].
const GOOGLE_SEARCH_CONSOLE_TOKEN_URLS: &[PublishedValue] = &[described_value(
    GOOGLE_TOKEN_ENDPOINT,
    "Google Search Console token URL.",
)];

/// The authorization server every connector reading a Google product sends the user to.
const GOOGLE_AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";

/// The endpoint that same provider issues tokens at.
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";

/// The form the developer token of a Google Ads account is written in: the token the provider's
/// API Center issues, which is twenty-two characters of its own alphabet.
const GOOGLE_ADS_DEVELOPER_TOKEN_PATTERN: &str = r"^[A-Za-z0-9_-]{22}$";

/// The form a Google Ads customer id is written in: the ten digits the provider numbers an
/// account by, written out or in the three groups the provider separates them into.
const GOOGLE_ADS_CUSTOMER_ID_PATTERN: &str = r"^\d{3}-?\d{3}-?\d{4}$";

/// The versions of the Facebook Graph API the ads connector reads through, each under the
/// release of that API it names.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const FACEBOOK_GRAPH_API_VERSIONS: &[PublishedValue] = &[
    described_value("v17.0", "The v17.0 release of the Facebook Graph API."),
    described_value("v18.0", "The v18.0 release of the Facebook Graph API."),
    described_value("v19.0", "The v19.0 release of the Facebook Graph API."),
    described_value("v20.0", "The v20.0 release of the Facebook Graph API."),
    described_value("v21.0", "The v21.0 release of the Facebook Graph API."),
];

/// What the `AccessType` property IS, as the catalog publishes the descriptor for a connector
/// whose provider takes it: the access the authorization exchange asks the provider for, which
/// is what decides whether the provider issues a refresh token beside the access token.
const ACCESS_TYPE_DESCRIPTION: &str =
    "The access the authorization exchange asks the provider for, which is what decides whether \
     a refresh token is issued beside the access token.";

/// The addresses of the Docusign authorization server, one per environment of the product an
/// account lives on, each under the label of that environment: the account the user is sent to
/// is the one their own account was created on, so the caller writes which of the two it is.
///
/// RECORDED catalog data, as every connector row is ([`CONNECTOR_PROFILES`]).
const DOCUSIGN_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://account.docusign.com/oauth/auth",
        "Docusign Monitor Production auth code URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://account-d.docusign.com/oauth/auth",
        "Docusign Monitor Developer auth code URL.",
    )
    .named(DEVELOPER_ENVIRONMENT),
];

/// The environment of a product its customers build against before they go live, as the catalog
/// names it; see [`PRODUCTION_ENVIRONMENT`].
pub const DEVELOPER_ENVIRONMENT: &str = "Developer";
