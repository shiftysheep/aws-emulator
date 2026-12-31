// SPDX-License-Identifier: CC0-1.0

//! WHAT ONE DIRECTORY RECORD READS OF ITSELF: the directory's own accessors and the modelled
//! projections every reporting operation answers from.
//!
//! The record itself is [`Directory`] in the module root, beside the store that holds it; what
//! lives here is the one set of readings taken OFF that record — the alias and access URL it
//! reports, the size and OS version its type implies, the addresses its servers answer DNS at,
//! the settings blocks its placement is described as, and [`Directory::to_description`], the
//! `DirectoryDescription` the reads project. Grouped in one file because they are one concern:
//! a reading of a stored directory, decided by the record and never by the caller, so every
//! operation that reports a directory reports the same values.

use super::*;

impl Directory {
    /// The `Alias` this directory reports: the alias `CreateAlias` assigned, or the
    /// directory id when none was.
    ///
    /// From the `Alias` member's documentation: "If no alias exists, the alias is the
    /// directory identifier, such as `d-XXXXXXXXXX`."
    pub fn effective_alias(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.directory_id)
    }

    /// The `AccessUrl` this directory reports, derived from [`Self::effective_alias`].
    ///
    /// From the `AccessUrl` member's documentation: "The access URL for the directory,
    /// such as `http://<alias>.awsapps.com`. If no alias exists, `<alias>` is the
    /// directory identifier". The documented example shows a scheme, but the value the
    /// service reports is the HOST alone — the alias in the
    /// [`ACCESS_URL_SUFFIX`] domain and nothing else — which is what a client uses as a
    /// host name, so no scheme and no path are composed into it. THE one place a stored
    /// directory's access URL is rendered, so every operation that reports one reports this.
    pub fn access_url(&self) -> String {
        format!("{alias}{ACCESS_URL_SUFFIX}", alias = self.effective_alias())
    }

    /// The DNS server that answers for this directory, as a diagnostic names it: the DNS
    /// domain the directory serves, which is the zone its own servers are authoritative
    /// for. Stored state, and nothing invented; the ADDRESSES those servers answer at are
    /// [`Self::dns_ip_addrs`].
    pub fn dns_server(&self) -> &str {
        &self.name
    }

    /// The network of the subnet `subnet_id`, as the create resolved it against the service
    /// that owns subnets; `None` for a subnet this directory was not placed in, or one that
    /// could not be resolved.
    pub fn subnet_network(&self, subnet_id: Option<&str>) -> Option<&SubnetNetwork> {
        self.subnet_networks.get(subnet_id?)
    }

    /// The address the `ordinal`-th server this directory places in the subnet `subnet_id`
    /// holds.
    ///
    /// The address of the interface the create placed in that subnet when there is one, the
    /// one the service that OWNS network interfaces assigned out of the subnet's range
    /// ([`ec2_network_interfaces`]), counted on by `ordinal` for a second server of the same
    /// subnet ([`address_after`]) — so the address this service reports is the address the
    /// directory's server really answers on, and two directories in one subnet never report
    /// one address. A subnet no interface was placed in falls back to the `ordinal`-th
    /// assignable address of its own block ([`server_address`]).
    ///
    /// `None` when the subnet was not resolved — a directory created where the owner of
    /// subnets could not be asked serves no address rather than an invented one.
    pub fn server_address_in(&self, subnet_id: Option<&str>, ordinal: u32) -> Option<String> {
        let network = self.subnet_network(subnet_id)?;
        let block = network.cidr_block.as_deref()?;
        match subnet_id.and_then(|subnet_id| self.interface_address_in(subnet_id)) {
            Some(first) => address_after(first, ordinal, block),
            None => server_address(block, ordinal),
        }
    }

    /// The addresses of the servers this directory places ITSELF: one per subnet of its
    /// settings block, in the order the create named them, each out of that subnet's own
    /// CIDR block.
    ///
    /// `DirectoryVpcSettings$SubnetIds`' own documentation: "Directory Service creates a
    /// directory server and a DNS server in each of these subnets" — so a directory whose
    /// servers this service runs holds one server per chosen subnet, and the first
    /// assignable address of each block is that server's.
    pub fn server_addresses(&self) -> Vec<String> {
        self.subnet_ids()
            .iter()
            .filter_map(|subnet_id| self.server_address_in(Some(subnet_id), 0))
            .collect()
    }

    /// The addresses this directory's DNS servers answer at, as
    /// `DirectoryDescription$DnsIpAddrs` reports them.
    ///
    /// THE one place that member is derived, so every operation that reports a directory
    /// reports the same addresses. From the member's own documentation: "The IP addresses of
    /// the DNS servers for the directory. For a Simple AD or Microsoft AD directory, these
    /// are the IP addresses of the Simple AD or Microsoft AD directory servers. For an AD
    /// Connector directory, these are the IP addresses of self-managed directory to which
    /// the AD Connector is connected." So:
    ///
    /// * a directory whose servers are reported INDIVIDUALLY as domain controllers serves
    ///   DNS at those controllers' own addresses, in placement order — which is why adding
    ///   one with `UpdateNumberOfDomainControllers` adds a DNS address and retiring one
    ///   takes its address away;
    /// * a directory whose servers this service runs but does not report one by one serves
    ///   DNS at [`Self::server_addresses`], one per subnet of its settings block;
    /// * an AD Connector serves no DNS of its own: it answers with the self-managed
    ///   directory's servers, which is what its create named ([`Self::customer_dns_ips`]).
    pub fn dns_ip_addrs(&self) -> Vec<String> {
        if self.directory_type == TYPE_AD_CONNECTOR {
            return self.customer_dns_ips.clone();
        }
        if self.manages_domain_controllers() {
            return self
                .domain_controllers_in_placement_order()
                .into_iter()
                .filter(|controller| controller.status != DOMAIN_CONTROLLER_STATUS_DELETING)
                .filter_map(|controller| controller.dns_ip_addr.clone())
                .collect();
        }
        self.server_addresses()
    }

    /// The `OSVersion` this directory reports: the version an applied OS update moved it to
    /// ([`Self::os_version`] the field), or the one its TYPE runs where no such update has
    /// settled — and `None` for a type whose operating system Directory Service does not
    /// name ([`directory_servers::os_version_of`]).
    pub fn os_version(&self) -> Option<String> {
        self.os_version.clone().or_else(|| {
            directory_servers::os_version_of(&self.directory_type).map(str::to_string)
        })
    }

    /// The IPv6 addresses this directory's DNS servers answer at, as
    /// `DirectoryDescription$DnsIpv6Addrs` reports them.
    ///
    /// From the member's own documentation, the IPv6 half of [`Self::dns_ip_addrs`]: "the
    /// IPv6 addresses of the DNS servers for the directory. For a Simple AD or Microsoft AD
    /// directory, these are the IPv6 addresses of the Simple AD or Microsoft AD directory
    /// servers. For an AD Connector directory, these are the IPv6 addresses of the DNS
    /// servers or domain controllers in your self-managed directory". So the SAME servers
    /// [`Self::dns_ip_addrs`] reports answer here, at the address of the other family:
    ///
    /// * an AD Connector reports the self-managed directory's servers, which its create named
    ///   and a NETWORK update changes ([`Self::customer_dns_ips_v6`]);
    /// * a directory whose own servers this service runs reports one address per server,
    ///   counted out of that server's own subnet's IPv6 block
    ///   ([`Self::server_ipv6_address_in`]) — and none at all while the `NetworkType` it
    ///   reports does not admit that family ([`Self::reports_ipv6_dns`]) or its subnets carry
    ///   no IPv6 block.
    pub fn dns_ipv6_addrs(&self) -> Vec<String> {
        if self.directory_type == TYPE_AD_CONNECTOR {
            return self.customer_dns_ips_v6.clone();
        }
        if !self.reports_ipv6_dns() {
            return Vec::new();
        }
        if self.manages_domain_controllers() {
            return self
                .domain_controllers_in_placement_order()
                .into_iter()
                .filter(|controller| controller.status != DOMAIN_CONTROLLER_STATUS_DELETING)
                .filter_map(|controller| controller.dns_ipv6_addr.clone())
                .collect();
        }
        self.server_ipv6_addresses()
    }

    /// The Availability Zones this directory is in, as the zones of the subnets its servers
    /// were placed in: `DirectoryVpcSettingsDescription$AvailabilityZones` and
    /// `DirectoryConnectSettingsDescription$AvailabilityZones`.
    ///
    /// Read off the records the owner of subnets answered the create with, in zone order,
    /// each named once — a directory's servers sit in two zones, and that is the list rather
    /// than one entry per subnet.
    pub fn availability_zones(&self) -> Vec<String> {
        let mut zones: Vec<String> = self
            .subnet_ids()
            .iter()
            .filter_map(|subnet_id| {
                self.subnet_network(Some(subnet_id))?
                    .availability_zone
                    .clone()
            })
            .collect();
        zones.sort();
        zones.dedup();
        zones
    }

    /// This directory's schema extensions in the order they were started \u2014 the order
    /// `ListSchemaExtensions` pages over, which the records' creation rank gives, since
    /// they are keyed by id rather than by rank.
    pub fn schema_extensions_in_creation_order(&self) -> Vec<&SchemaExtensionRecord> {
        let mut ordered: Vec<&SchemaExtensionRecord> = self.schema_extensions.values().collect();
        ordered.sort_by_key(|extension| extension.seq);
        ordered
    }

    /// This directory's certificates in the order they were registered — the order
    /// `ListCertificates` pages over, which the records' registration rank gives, since
    /// they are keyed by id rather than by rank.
    pub fn certificates_in_registration_order(&self) -> Vec<&CertificateRecord> {
        let mut ordered: Vec<&CertificateRecord> = self.certificates.values().collect();
        ordered.sort_by_key(|certificate| certificate.seq);
        ordered
    }

    /// Whether this directory holds a certificate that is in service and performs
    /// `certificate_type` — the registrations an operation that needs such a
    /// certificate (`EnableLDAPS`) can rely on.
    ///
    /// A registration still being made ([`CERTIFICATE_STATE_REGISTERING`]) does not
    /// count: it is not in service until the transition the register owes falls due.
    pub fn has_certificate_in_service(&self, certificate_type: &str) -> bool {
        self.certificates.values().any(|certificate| {
            certificate.certificate_type == certificate_type
                && certificate.state == CERTIFICATE_STATE_REGISTERED
        })
    }

    /// Whether this directory's LDAP security rests on the certificates it holds:
    /// whether LDAP secure calls are active for any `LDAPSType` of it.
    ///
    /// While they are, the registrations that perform
    /// [`CERTIFICATE_TYPE_CLIENT_LDAPS`] are what secures them, which is what
    /// `DeregisterCertificate` refuses to take out from under a live LDAP security
    /// connection.
    pub fn ldaps_security_in_force(&self) -> bool {
        self.ldaps_settings
            .values()
            .any(|setting| setting.status == LDAPS_STATUS_ENABLED)
    }

    /// Whether a change to this directory's IP routing is still being applied: whether any
    /// block it holds carries one of the TRANSIENT [`IpRouteRecord::status`] values
    /// ([`IP_ROUTE_STATUS_ADDING`], [`IP_ROUTE_STATUS_REMOVING`]) rather than the settled
    /// [`IP_ROUTE_STATUS_ADDED`].
    ///
    /// Routing a block changes the directory itself, and a directory takes one such change
    /// at a time: while this holds, the directory is under an update, which is what the
    /// routing writes refuse a second change with ([`directory_update_in_progress`]).
    /// `advance_clock` is what ends the update, by settling the transition the change owed.
    pub fn ip_route_change_in_flight(&self) -> bool {
        self.ip_routes.values().any(|route| {
            route.status == IP_ROUTE_STATUS_ADDING || route.status == IP_ROUTE_STATUS_REMOVING
        })
    }

    /// Whether this directory's domain controllers are this service's to report at all:
    /// whether its type is one of [`DOMAIN_CONTROLLER_DIRECTORY_TYPES`].
    pub fn manages_domain_controllers(&self) -> bool {
        DOMAIN_CONTROLLER_DIRECTORY_TYPES.contains(&self.directory_type.as_str())
    }

    /// The VPC this directory's servers were placed in, from the settings block its own
    /// type reports the placement as: the VPC settings of a directory this service runs the
    /// servers of, or the connection settings of an AD Connector, whose connector servers
    /// are placed the same way.
    pub fn vpc_id(&self) -> Option<&str> {
        match (self.vpc_settings.as_ref(), self.connect_settings.as_ref()) {
            (Some(settings), _) => settings.vpc_id.as_deref(),
            (None, Some(settings)) => settings.vpc_id.as_deref(),
            (None, None) => None,
        }
    }

    /// The security group this service PROVISIONED for this directory's servers, read from
    /// whichever settings block this directory's type reports its placement as
    /// ([`Self::vpc_id`]): the group EC2 minted for the create
    /// ([`ec2_security_groups::provision_controllers_group`]), which is the one the teardown
    /// releases again. `None` for a directory no group was provisioned for.
    pub fn provisioned_security_group_id(&self) -> Option<&str> {
        match (self.vpc_settings.as_ref(), self.connect_settings.as_ref()) {
            (Some(settings), _) => settings.security_group_id.as_deref(),
            (None, Some(settings)) => settings.security_group_id.as_deref(),
            (None, None) => None,
        }
    }

    /// Forget the network this service PROVISIONED for this directory's servers in Amazon
    /// EC2 — the domain controller security group and the server interfaces — because the
    /// teardown has released them there.
    ///
    /// Why a record whose teardown has run drops them: a `SecurityGroupId` or a server
    /// address this service reports must name a resource the service that OWNS it still
    /// holds, so a directory whose group and interfaces are gone names neither while it
    /// reports the rest of its teardown.
    pub fn forget_provisioned_network(&mut self) {
        if let Some(settings) = self.vpc_settings.as_mut() {
            settings.security_group_id = None;
        }
        if let Some(settings) = self.connect_settings.as_mut() {
            settings.security_group_id = None;
        }
        self.provisioned_network_interfaces.clear();
    }

    /// The subnets this directory's servers are placed across: the `SubnetIds` the create
    /// named, in the order it named them, read from whichever settings block this
    /// directory's type reports its placement as ([`Self::vpc_id`]).
    pub fn subnet_ids(&self) -> Vec<String> {
        let from_vpc_settings = self
            .vpc_settings
            .as_ref()
            .and_then(|settings| settings.subnet_ids.clone());
        from_vpc_settings
            .or_else(|| {
                self.connect_settings
                    .as_ref()
                    .and_then(|settings| settings.subnet_ids.clone())
            })
            .unwrap_or_default()
    }

    /// This directory's domain controllers in the order they were placed — the order
    /// `DescribeDomainControllers` pages over, which the records' placement rank gives,
    /// since they are keyed by id rather than by rank.
    pub fn domain_controllers_in_placement_order(&self) -> Vec<&DomainControllerRecord> {
        let mut ordered: Vec<&DomainControllerRecord> = self.domain_controllers.values().collect();
        ordered.sort_by_key(|controller| controller.seq);
        ordered
    }

    /// This directory's domain controllers in the order `DescribeDomainControllers` REPORTS
    /// them: the most recently placed first, the reverse of the order
    /// [`Self::domain_controllers_in_placement_order`] gives.
    ///
    /// Directory Service hands a directory's controllers back newest-first, so the
    /// controller a placement added last is the first element of the first page and a
    /// one-item page addresses that one. The placement order itself is what the members
    /// derived from the controllers keep — the directory's own DNS addresses are reported
    /// "in placement order" ([`Self::dns_ip_addrs`]) — so this is the listing's order and
    /// not a reordering of the records themselves.
    pub fn domain_controllers_in_report_order(&self) -> Vec<&DomainControllerRecord> {
        let mut ordered = self.domain_controllers_in_placement_order();
        ordered.reverse();
        ordered
    }

    /// Whether LDAP secure calls can be activated for this directory's type at all:
    /// whether it is one of [`LDAPS_SUPPORTED_DIRECTORY_TYPES`].
    pub fn supports_ldaps(&self) -> bool {
        LDAPS_SUPPORTED_DIRECTORY_TYPES.contains(&self.directory_type.as_str())
    }

    /// The key [`Self::conditional_forwarders`] holds `remote_domain_name` under:
    /// [`domain_key`] of that name, so a lookup agrees with DNS.
    pub fn conditional_forwarder_key(remote_domain_name: &str) -> String {
        domain_key(remote_domain_name)
    }

    /// This directory's conditional forwarders as the modelled `ConditionalForwarders`
    /// list, in remote-domain order, narrowed to `wanted` when the request asked for
    /// particular remote domains. `wanted` holds the domains folded through
    /// [`Self::conditional_forwarder_key`], so a filter matches a stored forwarder the
    /// same way a second create of it would.
    pub fn conditional_forwarder_list(
        &self,
        wanted: Option<&BTreeSet<String>>,
    ) -> Vec<ConditionalForwarder> {
        self.conditional_forwarders
            .iter()
            .filter(|(key, _)| wanted.is_none_or(|keys| keys.contains(*key)))
            .map(|(_, record)| record.to_conditional_forwarder())
            .collect()
    }

    /// This directory's tags as the modelled `Tags` list, in key order.
    pub fn tag_list(&self) -> Vec<Tag> {
        self.tags
            .iter()
            .map(|(key, value)| Tag {
                key: key.clone(),
                value: value.clone(),
            })
            .collect()
    }

    /// Whether this directory exists in `region` at all: its primary Region, or one of
    /// the Regions it is replicated to.
    pub fn exists_in_region(&self, region: &str) -> bool {
        self.primary_region == region || self.additional_regions.contains_key(region)
    }

    /// Whether this directory supports multi-Region replication at all.
    ///
    /// Replicating a directory across Regions is a feature of the Enterprise edition of
    /// AWS Managed Microsoft AD, so a Simple AD directory, an AD Connector and a
    /// Standard-edition Managed Microsoft AD support none of the multi-Region calls. THE
    /// one predicate `AddRegion` and `RemoveRegion` gate on, so both refuse the same
    /// directory, with the same sentence ([`MULTI_REGION_ENTERPRISE_ONLY`]), before
    /// anything about Regions is looked up.
    pub fn replicates_across_regions(&self) -> bool {
        self.edition.as_deref() == Some(DEFAULT_MICROSOFT_AD_EDITION)
            && self.directory_type == TYPE_MICROSOFT_AD
    }

    /// This directory's Regions as the modelled `RegionsDescription` list: its primary
    /// Region first — the one it was created in — then the Regions it is replicated to, in
    /// Region-name order, narrowed to `wanted` when the request asked for one Region.
    ///
    /// THE one place a directory's Regions are rendered, so `DescribeRegions` reports
    /// exactly what the create and the adds persisted. The primary Region's description is
    /// the directory's own: the stage it is in, the VPC settings it was created with and
    /// the controllers it runs, because that Region IS the directory.
    pub fn region_list(&self, wanted: Option<&str>) -> Vec<RegionDescription> {
        let primary = RegionDescription {
            directory_id: Some(self.directory_id.clone()),
            region_name: Some(self.primary_region.clone()),
            region_type: Some(REGION_TYPE_PRIMARY.to_string()),
            status: Some(self.stage.clone()),
            vpc_settings: self.requested_vpc_settings(),
            desired_number_of_domain_controllers: self.desired_number_of_domain_controllers,
            launch_time: Some(as_timestamp(self.launch_time)),
            status_last_updated_date_time: Some(as_timestamp(self.stage_last_updated)),
            last_updated_date_time: Some(as_timestamp(self.stage_last_updated)),
        };
        let additional = self
            .additional_regions
            .values()
            .map(|replication| RegionDescription {
                directory_id: Some(self.directory_id.clone()),
                region_name: Some(replication.region_name.clone()),
                region_type: Some(REGION_TYPE_ADDITIONAL.to_string()),
                status: Some(replication.status.clone()),
                vpc_settings: replication
                    .vpc_settings
                    .as_ref()
                    .and_then(requested_vpc_settings_of),
                desired_number_of_domain_controllers: replication
                    .desired_number_of_domain_controllers,
                launch_time: Some(as_timestamp(replication.launch_time)),
                status_last_updated_date_time: Some(as_timestamp(replication.status_last_updated)),
                last_updated_date_time: Some(as_timestamp(replication.status_last_updated)),
            });
        ::std::iter::once(primary)
            .chain(additional)
            .filter(|description| {
                wanted.is_none_or(|region| description.region_name.as_deref() == Some(region))
            })
            .collect()
    }

    /// This directory's own placement as the modelled `DirectoryVpcSettings` a
    /// `RegionDescription` carries — the VPC and subnets the create named, which is the
    /// request shape rather than the description shape `DescribeDirectories` reports.
    pub(super) fn requested_vpc_settings(&self) -> Option<DirectoryVpcSettings> {
        self.vpc_settings
            .as_ref()
            .and_then(requested_vpc_settings_of)
    }

    /// This directory's domain SID: [`DOMAIN_SID_PREFIX`] plus the three sub-authorities
    /// that identify one Active Directory domain.
    ///
    /// Every account of a domain carries the domain's SID, so the three sub-authorities
    /// are derived from the directory's own id rather than minted: they are the same for
    /// every account of this directory, stable for the life of the record, and different
    /// for another directory, because the derivation below is injective in the id's forty
    /// bits (each sub-authority is a bijection of them modulo its own odd multiplier) and
    /// the ids themselves never repeat
    /// ([`ComAmazonawsDirectoryserviceDirectoryservice20150416State::mint_directory_id`]).
    pub fn domain_sid(&self) -> String {
        // The id's ten hex digits, the width the modelled `DirectoryId` pattern
        // `^d-[0-9a-f]{10}$` declares. A record is only ever stored under a minted id, so
        // the fallback is unreachable and merely keeps this total.
        let seed = self
            .directory_id
            .strip_prefix("d-")
            .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            .unwrap_or_default();
        // A sub-authority is a 32-bit number, and never zero: a domain SID's
        // sub-authorities are non-zero in every SID Windows renders.
        let sub_authority = |multiplier: u64, offset: u64| -> u32 {
            let span = u64::from(u32::MAX);
            (seed.wrapping_mul(multiplier).wrapping_add(offset) % span + 1) as u32
        };
        format!(
            "{DOMAIN_SID_PREFIX}-{first}-{second}-{third}",
            first = sub_authority(2_654_435_761, 1_779_033_703),
            second = sub_authority(2_246_822_519, 3_144_134_277),
            third = sub_authority(3_266_489_917, 1_013_904_242)
        )
    }

    /// The domain name components a distinguished name in this directory's domain ends
    /// with: the DNS labels of the directory's own `Name`, as `dc=` relative
    /// distinguished names.
    ///
    /// The directory's `Name` is its fully qualified domain name (`CreateDirectory`'s
    /// documentation: "The fully qualified name for the directory, such as
    /// `corp.example.com`"), and a DN in that domain ends with one `dc=` component per
    /// label, so this is what an `OrganizationalUnitDistinguishedName` is checked against.
    /// Folded to lower case, because a DN's attribute values are compared
    /// case-insensitively.
    pub fn domain_name_labels(&self) -> Vec<String> {
        self.name
            .split('.')
            .filter(|label| !label.is_empty())
            .map(|label| label.to_lowercase())
            .collect()
    }

    /// The key [`Self::computers`] holds `computer_name` under: the name folded to lower
    /// case, so a lookup agrees with Active Directory's case-insensitive account names.
    pub fn computer_key(computer_name: &str) -> String {
        computer_name.to_lowercase()
    }

    /// The key [`Self::users`] holds `user_name` under: the name folded to lower case,
    /// the same fold [`Self::computer_key`] performs and for the same reason — an Active
    /// Directory account name is compared case-insensitively, so `admin` and `Admin` name
    /// one account.
    pub fn user_key(user_name: &str) -> String {
        user_name.to_lowercase()
    }

    /// The account `user_name` names in this directory, if it holds one.
    pub fn user(&self, user_name: &str) -> Option<&UserRecord> {
        self.users.get(&Self::user_key(user_name))
    }

    /// Whether this directory's type holds user accounts of its own
    /// ([`USER_DIRECTORY_TYPES`]) — the types `ResetUserPassword` serves.
    pub fn holds_users(&self) -> bool {
        USER_DIRECTORY_TYPES.contains(&self.directory_type.as_str())
    }

    /// Whether this directory's type carries configurable settings
    /// ([`SETTINGS_DIRECTORY_TYPES`]) — the types `DescribeSettings` serves.
    pub fn has_settings(&self) -> bool {
        SETTINGS_DIRECTORY_TYPES.contains(&self.directory_type.as_str())
    }

    /// This directory's settings in name order — the order `DescribeSettings` reports
    /// them in.
    pub fn settings_in_name_order(&self) -> Vec<&DirectorySettingRecord> {
        self.settings.values().collect()
    }

    /// The `Size` this directory reports: "The directory size", one of the two values the
    /// modelled `DirectorySize` enum declares.
    ///
    /// THE one place a directory's size is decided, so every operation that reports a
    /// directory reports the same one. A directory whose create takes a `Size` reports the
    /// value it was created with; a Managed Microsoft AD's create takes none, so its size
    /// is derived from the edition it runs ([`microsoft_ad_size`]) rather than left absent
    /// — Directory Service reports a size for every directory it runs.
    pub fn reported_size(&self) -> Option<String> {
        match self.edition.as_deref() {
            Some(edition) => Some(microsoft_ad_size(edition).to_string()),
            None => self.size.clone(),
        }
    }

    /// This directory's domain as the trailing components of a distinguished name in it:
    /// one `DC=<label>` per label of the directory's own `Name`, in order and spelled the
    /// way the create spelled them.
    ///
    /// [`Self::domain_name_labels`] is the folded form a requested name is COMPARED
    /// through; this is the form a name is RENDERED in.
    pub fn domain_distinguished_name(&self) -> String {
        self.name
            .split('.')
            .filter(|label| !label.is_empty())
            .map(|label| format!("DC={label}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The container a computer account created in this directory is placed in when the
    /// create names no organizational unit.
    ///
    /// A directory that carries a NetBIOS short name keeps the objects it holds in an
    /// organizational unit named for it, with the computer accounts in that unit's own
    /// `Computers` unit; one that carries none has only the domain's built-in `Computers`
    /// container to place them in.
    pub fn default_computers_container(&self) -> String {
        let domain = self.domain_distinguished_name();
        match self.short_name.as_deref() {
            Some(short_name) => format!("OU=Computers,OU={short_name},{domain}"),
            None => format!("CN=Computers,{domain}"),
        }
    }

    /// The distinguished name the computer account `computer_name` carries in this
    /// directory: its own `CN=` component under the organizational unit the create named,
    /// or under [`Self::default_computers_container`] when it named none.
    pub fn computer_distinguished_name(
        &self,
        computer_name: &str,
        organizational_unit: Option<&str>,
    ) -> String {
        let container = organizational_unit
            .map_or_else(|| self.default_computers_container(), str::to_string);
        format!("CN={computer_name},{container}")
    }

    /// Hand out the next computer account SID of this directory's domain: its
    /// [`Self::domain_sid`] plus the next RID from the pool.
    ///
    /// MUTATING: the RID is consumed, so no two accounts of a directory can carry the
    /// same `ComputerId` even after one of them is gone.
    pub fn mint_computer_sid(&mut self) -> String {
        let rid = self.next_computer_rid.max(FIRST_COMPUTER_RID);
        self.next_computer_rid = rid.saturating_add(1);
        format!("{domain}-{rid}", domain = self.domain_sid())
    }

    /// This directory as the modelled `DirectoryDescription`.
    ///
    /// The members this slice has no record behind — sharing, the owner
    /// description — are left absent rather than invented: the operations that would
    /// populate them are still scaffolded. The RADIUS members are reported from the
    /// configuration `EnableRadius` recorded ([`Self::reported_radius_settings`],
    /// [`Self::reported_radius_status`]), and stay absent for a directory that holds none. The placement members are REPORTED rather than
    /// echoed: the DNS addresses ([`Self::dns_ip_addrs`]) and the Availability Zones
    /// ([`Self::availability_zones`]) come from the subnets the create resolved against the
    /// service that owns them, so the directory reports the network it was really placed in.
    /// The Regions are reported from the same record the Region inventory is
    /// ([`Self::regions_info`]), so one directory's Regions read the same whichever
    /// operation is asked.
    pub fn to_description(&self) -> DirectoryDescription {
        DirectoryDescription {
            directory_id: Some(self.directory_id.clone()),
            name: Some(self.name.clone()),
            short_name: self.short_name.clone(),
            size: self.reported_size(),
            edition: self.edition.clone(),
            alias: Some(self.effective_alias().to_string()),
            access_url: Some(self.access_url()),
            description: self.description.clone(),
            dns_ip_addrs: reported_list(&self.dns_ip_addrs()),
            dns_ipv6_addrs: reported_list(&self.dns_ipv6_addrs()),
            os_version: self.os_version(),
            stage: Some(self.stage.clone()),
            launch_time: Some(as_timestamp(self.launch_time)),
            stage_last_updated_date_time: Some(as_timestamp(self.stage_last_updated)),
            r#type: Some(self.directory_type.clone()),
            vpc_settings: self.described_vpc_settings(),
            connect_settings: self.described_connect_settings(),
            sso_enabled: self.sso_enabled,
            desired_number_of_domain_controllers: self.desired_number_of_domain_controllers,
            network_type: self.reported_network_type(),
            radius_settings: self.reported_radius_settings(),
            radius_status: self.reported_radius_status(),
            regions_info: Some(self.regions_info()),
            hybrid_settings: self.described_hybrid_settings(),
            ..DirectoryDescription::default()
        }
    }

    /// The `NetworkType` this directory reports: the network type its create was called
    /// with, or — where the create named none — the default that member's own documentation
    /// states, "IPv4 or IPv6 based on the provided subnet capabilities".
    ///
    /// That documented default names the two SINGLE-family values and nothing else, so the
    /// default is one of them: [`NETWORK_TYPE_IPV4`] for a placement with IPv4 capability and
    /// [`NETWORK_TYPE_IPV6`] only for one that is IPv6-only. [`NETWORK_TYPE_DUAL_STACK`] is a
    /// setting a directory reaches only because a request ASKED for it — a create that names
    /// it, or a `NETWORK` `UpdateDirectorySetup` that moves the directory to it — and is
    /// never read off a placement, so a caller can still tell a dual-stack directory from a
    /// single-family one sitting in dual-capable subnets.
    ///
    /// A subnet's capability is which address families its blocks are of, which is a fact of
    /// the account's network rather than of the request: the create read it off the service
    /// that owns subnets and kept it with the placement ([`SubnetNetwork::ipv6_cidr_block`]),
    /// so the default is reported from the network the directory was really placed in. A
    /// directory whose placement resolved to no subnet at all reports none: there is no
    /// capability to read, and nothing is invented for it.
    /// THE one place that member is derived ([`directory_network::default_network_type`] is
    /// the default rule itself), so every operation that reports a directory reports the
    /// same network type.
    pub(super) fn reported_network_type(&self) -> Option<String> {
        if let Some(requested) = self.network_type.clone() {
            return Some(requested);
        }
        let carries_ipv6 = self
            .subnet_networks
            .values()
            .any(|network| network.ipv6_cidr_block.is_some());
        let carries_ipv4 = self
            .subnet_networks
            .values()
            .any(|network| network.cidr_block.is_some());
        directory_network::default_network_type(carries_ipv4, carries_ipv6).map(str::to_string)
    }

    /// This directory's Regions as the modelled `RegionsInfo`.
    ///
    /// `PrimaryRegion` is the Region the directory was created in — "The Region where the
    /// Managed Microsoft AD directory was originally created" — which every create persists
    /// ([`Self::primary_region`]), and `AdditionalRegions` "lists the Regions where the
    /// directory has been replicated, excluding the primary Region": the Regions `AddRegion`
    /// recorded, in Region-name order, absent until one is added and absent again once
    /// `RemoveRegion` has stopped the last replication.
    ///
    /// Read from the SAME record [`Self::region_list`] reports, so the Regions a directory
    /// describes itself with and the ones its Region inventory lists cannot disagree.
    pub(super) fn regions_info(&self) -> RegionsInfo {
        RegionsInfo {
            primary_region: Some(self.primary_region.clone()),
            additional_regions: reported_list(
                &self
                    .additional_regions
                    .values()
                    .map(|replication| replication.region_name.clone())
                    .collect::<Vec<String>>(),
            ),
        }
    }

    /// This directory's placement as the modelled `DirectoryVpcSettingsDescription`: the VPC
    /// and subnets the create named, with the Availability Zones read off the subnets it
    /// resolved and the security group the create provisioned for the directory's servers in
    /// the service that owns security groups ([`ec2_security_groups`]). `None` for a directory
    /// stored without VPC settings, which reports its placement as connection settings
    /// instead.
    pub(super) fn described_vpc_settings(&self) -> Option<DirectoryVpcSettingsDescription> {
        let settings = self.vpc_settings.as_ref()?;
        Some(DirectoryVpcSettingsDescription {
            availability_zones: reported_list(&self.availability_zones()),
            ..settings.clone()
        })
    }

    /// An AD Connector's placement as the modelled `DirectoryConnectSettingsDescription`:
    /// the VPC, subnets and service account the connect named, with the Availability Zones
    /// of the subnets it resolved, the security group the connect provisioned for the
    /// connector's servers ([`ec2_security_groups`]) and the addresses of those servers
    /// themselves
    /// (`ConnectIps`, "the IP addresses of the AD Connector servers") — one per chosen
    /// subnet, out of that subnet's own block, placed exactly as a directory server is
    /// ([`Self::server_addresses`]). `None` for every other directory type.
    pub(super) fn described_connect_settings(&self) -> Option<DirectoryConnectSettingsDescription> {
        let settings = self.connect_settings.as_ref()?;
        Some(DirectoryConnectSettingsDescription {
            availability_zones: reported_list(&self.availability_zones()),
            connect_ips: reported_list(&self.server_addresses()),
            ..settings.clone()
        })
    }
}
