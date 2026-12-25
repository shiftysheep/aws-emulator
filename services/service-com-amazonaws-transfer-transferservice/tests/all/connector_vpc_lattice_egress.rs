// SPDX-License-Identifier: CC0-1.0

//! The target of a connector whose egress is `VPC_LATTICE`, and the host key the first
//! `TestConnection` on it reports.
//!
//! RULE under test: a connector reaches the SFTP server its EGRESS names, whichever egress
//! it carries — the endpoint a `SERVICE_MANAGED` connector's `Url` addresses, or, for a
//! `VPC_LATTICE` connector (which carries no `Url` at all), the server the VPC Lattice
//! resource configuration its `EgressConfig` points at resolves to: the "ARN of the
//! VPC_LATTICE Resource Configuration that defines the target SFTP server location", reached
//! on a `PortNumber` that "defaults to 22 if not specified" and "must match the port on
//! which the target SFTP server is listening". Wherever that resolution finds a server this
//! emulator serves, the host-key exchange happens, so `SftpConnectionDetails.HostKey` — "the
//! SSH public key of the remote SFTP server ... returned during the initial connection
//! attempt when you call `TestConnection`" — carries that server's own key, whatever verdict
//! travels with it; where it finds none, no key is reported, because nothing was connected
//! to.
//!
//! The resolution is made of the two OTHER services' own records, both mounted beside this
//! one by [`Emulator::with_vpc_lattice_egress`]: Amazon VPC Lattice answers what the resource
//! configuration points at, and Amazon EC2 answers which endpoint network interface holds
//! that address — so what this suite asserts is a server really reachable at the address the
//! configuration names, not an id this service remembered. The whole network is built through
//! those services' own APIs (the VPC and subnet through EC2, the resource gateway and
//! configuration through VPC Lattice), and the server's private address is read back the way
//! the documented sentence on `EndpointDetails$SecurityGroupIds` sends a client: off
//! `DescribeServer`, then through `ec2:DescribeVpcEndpoints` and
//! `ec2:DescribeNetworkInterfaces`.
//!
//! The rows differ along what the rule generalises over: HOW the configuration names the
//! target (an IP resource and a DNS resource), whether the connector names a port or takes
//! the documented default, which ports the configuration admits (one port, the whole port
//! space, a span that excludes the SFTP port), whether the port the connector names is one the
//! TARGET server is listening on (a second server of the same VPC serves SFTP on a port of its
//! own, reached on that port and refused on the default one), and whether the configuration
//! resolves to a server at all (an address nothing holds, a domain outside the emulator, an
//! ARN naming no configuration).
//!
//! The second rule, over the same egress: the documented bootstrap sequence — create the
//! connector trusting no host key, learn the server's key from `TestConnection`, pin it with
//! `UpdateConnector` — brings such a connector into service, and each of the three verdicts
//! on the way carries the service's own `StatusMessage`.

use serde_json::{json, Value};
use service_com_amazonaws_transfer_transferservice::state as st;

use crate::connector_gated_workflow::{key_pair, secrets_manager, KeyPair};
use crate::harness::{
    ecdsa_public_key, generated_rsa_host_key, member_of, poll_until, reported_fingerprint,
    Answer, Emulator, ECDSA_NISTP256_COORDINATE_BYTES, REGION, ROLE,
};
use crate::server_vpc_endpoint::{ec2, network};

/// `Status`'s two documented values ("Returns OK for successful test, or ERROR if the test
/// fails").
const STATUS_OK: &str = "OK";
const STATUS_ERROR: &str = "ERROR";

/// A `VpcLatticeResourceConfigurationArn` satisfying the member's modelled pattern
/// `^arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}$`
/// that no `CreateResourceConfiguration` ever minted.
const UNMINTED_RESOURCE_CONFIGURATION: &str =
    "arn:aws:vpc-lattice:us-east-1:000000000000:resourceconfiguration/rcfg-0000000000000dead";

/// An address of the VPC this suite builds that no endpoint interface of it holds.
const UNHELD_ADDRESS: &str = "10.73.9.9";

/// A port other than the default one, which the second server of this suite serves SFTP on:
/// the rows that drive "the port must match the one the target server is listening on" in both
/// directions.
const UNSERVED_PORT: i32 = 2222;

/// A VPC Lattice client over the emulator's own in-process callback — the very seam the
/// transfer handlers reach that service over.
fn lattice(emulator: &Emulator) -> aws_sdk_vpclattice::Client {
    let callback = emulator.callback();
    let config = aws_sdk_vpclattice::Config::builder()
        .behavior_version(aws_sdk_vpclattice::config::BehaviorVersion::latest())
        .region(aws_sdk_vpclattice::config::Region::new(REGION))
        .endpoint_url(format!("https://vpc-lattice.{REGION}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(aws_sdk_vpclattice::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_vpclattice::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_vpclattice::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            aws_sdk_vpclattice::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    aws_sdk_vpclattice::Client::from_conf(config)
}

/// One private SFTP target: a server hosted in the caller's own VPC, the address its endpoint
/// interface holds, a user of it whose key a secret carries, and the resource gateway a
/// resource configuration of that VPC is reached through.
struct PrivateTarget {
    emulator: Emulator,
    /// The VPC and subnets every server and resource configuration of this target sits in.
    net: crate::server_vpc_endpoint::Network,
    server_id: String,
    /// The public half of the server's host key — what a connection to it presents.
    host_key: String,
    /// The PRIVATE address of the server's endpoint network interface, read out of Amazon
    /// EC2 the way the documented sequence reads it.
    private_ip: String,
    /// The resource gateway resource configurations of this VPC are reached through.
    resource_gateway_id: String,
    /// The secret holding the session's credentials, as a `UserSecretId` names it.
    secret: String,
    /// The user's key pair, whose private half that secret holds.
    #[allow(dead_code)]
    user_key: KeyPair,
}

/// One VPC-hosted SFTP server of a target, with what a connection to it presents and where it
/// is reached.
struct VpcServer {
    #[allow(dead_code)]
    server_id: String,
    host_key: String,
    private_ip: String,
}

impl PrivateTarget {
    /// Stand the target up through the three services' own APIs.
    async fn stand_up() -> Self {
        let emulator = Emulator::with_vpc_lattice_egress();
        let ec2 = ec2(&emulator);
        let net = network(&ec2).await;

        let server = vpc_server(&emulator, &ec2, &net, None).await;

        let user_key = key_pair();
        let created = emulator
            .call(
                "CreateUser",
                json!({
                    "ServerId": &server.server_id,
                    "UserName": "connector-user",
                    "Role": ROLE,
                    "SshPublicKeyBody": &user_key.public,
                }),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "setup: expected CreateUser 200, got {} with body {}",
            created.status, created.body
        );
        let secret = secrets_manager(&emulator)
            .create_secret()
            .name("aws/transfer/private-partner")
            .secret_string(
                json!({"Username": "connector-user", "PrivateKey": &user_key.private}).to_string(),
            )
            .send()
            .await
            .expect("setup: the emulated Secrets Manager stores the connector's secret")
            .arn()
            .expect("setup: a stored secret answers its ARN")
            .to_string();

        // The resource gateway is the ingress point a resource configuration of this VPC is
        // reached through, so it is created in the VPC the server is hosted in.
        let gateway = lattice(&emulator)
            .create_resource_gateway()
            .name("transfer-connector-gateway")
            .vpc_identifier(&net.vpc_id)
            .set_subnet_ids(Some(net.subnet_ids.clone()))
            .send()
            .await
            .expect("setup: VPC Lattice creates the resource gateway");
        let resource_gateway_id = gateway
            .id()
            .expect("setup: CreateResourceGateway reports the gateway it minted")
            .to_string();

        Self {
            emulator,
            net,
            server_id: server.server_id,
            host_key: server.host_key,
            private_ip: server.private_ip,
            resource_gateway_id,
            secret,
            user_key,
        }
    }

    /// One more server in the same VPC, serving SFTP on `sftp_port` instead of the default.
    async fn server_on_port(&self, sftp_port: i32) -> VpcServer {
        vpc_server(
            &self.emulator,
            &ec2(&self.emulator),
            &self.net,
            Some(sftp_port),
        )
        .await
    }

    /// Create one resource configuration of this target's VPC and answer its ARN, once VPC
    /// Lattice reports it `ACTIVE` — a configuration still being created points at nothing a
    /// consumer can reach.
    async fn resource_configuration(
        &self,
        name: &str,
        definition: aws_sdk_vpclattice::types::ResourceConfigurationDefinition,
        port_ranges: &[&str],
    ) -> String {
        let client = lattice(&self.emulator);
        let created = client
            .create_resource_configuration()
            .name(name)
            .r#type(aws_sdk_vpclattice::types::ResourceConfigurationType::Single)
            .protocol(aws_sdk_vpclattice::types::ProtocolType::Tcp)
            .set_port_ranges(Some(
                port_ranges.iter().map(|range| (*range).to_string()).collect(),
            ))
            .resource_gateway_identifier(&self.resource_gateway_id)
            .resource_configuration_definition(definition)
            .send()
            .await
            .expect("setup: VPC Lattice creates the resource configuration");
        let arn = created
            .arn()
            .expect("setup: CreateResourceConfiguration reports the configuration's ARN")
            .to_string();
        let status = poll_until(name, "the resource configuration reaches ACTIVE", || async {
            let read = client
                .get_resource_configuration()
                .resource_configuration_identifier(&arn)
                .send()
                .await
                .expect("VPC Lattice answers GetResourceConfiguration");
            let status = read
                .status()
                .map(|status| status.as_str().to_string())
                .unwrap_or_default();
            (status == "ACTIVE", json!(status))
        })
        .await;
        assert_eq!(
            status,
            json!("ACTIVE"),
            "setup {name:?}: expected the resource configuration to reach ACTIVE, got {status}"
        );
        arn
    }

    /// Create a connector whose egress is the resource configuration `resource_configuration_arn`
    /// names, and answer its `ConnectorId`.
    async fn create_connector(
        &self,
        case: &str,
        sftp_config: Value,
        resource_configuration_arn: &str,
        port_number: Option<i32>,
    ) -> String {
        let mut vpc_lattice = json!({"ResourceConfigurationArn": resource_configuration_arn});
        if let Some(port) = port_number {
            vpc_lattice["PortNumber"] = json!(port);
        }
        let answer = self
            .emulator
            .call(
                "CreateConnector",
                json!({
                    "AccessRole": ROLE,
                    "SftpConfig": sftp_config,
                    "EgressConfig": {"VpcLattice": vpc_lattice},
                }),
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected CreateConnector 200, got {} with body {}",
            answer.status, answer.body
        );
        answer
            .get("ConnectorId")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a ConnectorId, got {}", answer.body))
            .to_string()
    }

    /// One `TestConnection`.
    async fn test_connection(&self, connector_id: &str) -> Answer {
        self.emulator
            .call("TestConnection", json!({"ConnectorId": connector_id}))
            .await
    }

    /// The `HostKeyFingerprint` a description of the server reports.
    async fn described_fingerprint(&self) -> String {
        let described = self
            .emulator
            .call("DescribeServer", json!({"ServerId": &self.server_id}))
            .await;
        member_of(described.get("Server"), "HostKeyFingerprint")
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// Create one SFTP server hosted in `net`'s VPC, waited `ONLINE`, and answer what a connection
/// to it presents and where it is reached.
///
/// `sftp_port` is the one port it serves SFTP on, or `None` to take `SftpPorts`' documented
/// default. The host key is an RSA one, which is a kind an SFTP connector may PIN
/// (`TrustedHostKeys` accepts RSA and ECDSA keys), so the bootstrap sequence this suite drives
/// is one the connector writes really admit.
async fn vpc_server(
    emulator: &Emulator,
    ec2: &aws_sdk_ec2::Client,
    net: &crate::server_vpc_endpoint::Network,
    sftp_port: Option<i32>,
) -> VpcServer {
    let (host_key_material, host_key) = generated_rsa_host_key();
    let mut request = json!({
        "Protocols": ["SFTP"],
        "HostKey": host_key_material,
        "EndpointType": "VPC",
        "EndpointDetails": {
            "VpcId": &net.vpc_id,
            "SubnetIds": [&net.subnet_ids[0]],
        },
    });
    if let Some(port) = sftp_port {
        request["ProtocolDetails"] = json!({"SftpPorts": [{"SftpPort": port}]});
    }
    let server_id = emulator.create_server(request).await;
    // The server comes `ONLINE` on the clock; a connector cannot reach it before.
    let state = poll_until("setup", "the server reaches ONLINE", || async {
        let described = emulator
            .call("DescribeServer", json!({"ServerId": &server_id}))
            .await;
        let state = member_of(described.get("Server"), "State").clone();
        (state == json!("ONLINE"), state)
    })
    .await;
    assert_eq!(
        state,
        json!("ONLINE"),
        "setup: expected the server to reach ONLINE, got {state}"
    );
    let private_ip = endpoint_address(emulator, ec2, &server_id).await;
    VpcServer {
        server_id,
        host_key,
        private_ip,
    }
}

/// The PRIVATE address of the endpoint network interface a VPC-hosted server is reached
/// through, read the way the documented sequence reads it: the `VpcEndpointId` off
/// `DescribeServer`, that endpoint's interfaces off `ec2:DescribeVpcEndpoints`, and the
/// address off `ec2:DescribeNetworkInterfaces`.
async fn endpoint_address(
    emulator: &Emulator,
    ec2: &aws_sdk_ec2::Client,
    server_id: &str,
) -> String {
    let described = emulator
        .call("DescribeServer", json!({"ServerId": server_id}))
        .await;
    let endpoint_id = member_of(
        member_of(described.get("Server"), "EndpointDetails"),
        "VpcEndpointId",
    )
    .as_str()
    .unwrap_or_else(|| {
        panic!(
            "setup: a VPC-hosted server reports the endpoint it is reached through, got {}",
            described.body
        )
    })
    .to_string();
    let interface_ids: Vec<String> = ec2
        .describe_vpc_endpoints()
        .filters(
            aws_sdk_ec2::types::Filter::builder()
                .name("vpc-endpoint-id")
                .values(&endpoint_id)
                .build(),
        )
        .send()
        .await
        .expect("setup: EC2 answers DescribeVpcEndpoints")
        .vpc_endpoints
        .unwrap_or_default()
        .into_iter()
        .flat_map(|endpoint| endpoint.network_interface_ids.unwrap_or_default())
        .collect();
    assert!(
        !interface_ids.is_empty(),
        "setup: the endpoint {endpoint_id} must be served by endpoint network interfaces"
    );
    ec2.describe_network_interfaces()
        .set_network_interface_ids(Some(interface_ids))
        .send()
        .await
        .expect("setup: EC2 answers DescribeNetworkInterfaces")
        .network_interfaces
        .unwrap_or_default()
        .into_iter()
        .find_map(|interface| interface.private_ip_address)
        .expect("setup: an endpoint network interface holds a private address")
}

/// An `ipResource` definition naming `address`.
fn ip_resource(address: &str) -> aws_sdk_vpclattice::types::ResourceConfigurationDefinition {
    aws_sdk_vpclattice::types::ResourceConfigurationDefinition::IpResource(
        aws_sdk_vpclattice::types::IpResource::builder()
            .ip_address(address)
            .build(),
    )
}

/// A `dnsResource` definition naming `domain_name`.
fn dns_resource(domain_name: &str) -> aws_sdk_vpclattice::types::ResourceConfigurationDefinition {
    aws_sdk_vpclattice::types::ResourceConfigurationDefinition::DnsResource(
        aws_sdk_vpclattice::types::DnsResource::builder()
            .domain_name(domain_name)
            .build(),
    )
}

/// One row of the table: how a resource configuration names the target, which ports it
/// admits, which port the connector names, and which server's host key that reaches.
struct Row {
    case: &'static str,
    /// The configuration to create for this row, or `None` for the row whose connector names
    /// a configuration nothing created.
    definition: Option<aws_sdk_vpclattice::types::ResourceConfigurationDefinition>,
    port_ranges: &'static [&'static str],
    /// `PortNumber`, or `None` to take the documented default.
    port_number: Option<i32>,
    /// The host key the test must report: the key of the server the egress reaches, or `None`
    /// where it reaches no server at all.
    reaches: Option<String>,
}

/// RULE: a `VPC_LATTICE` connector reaches the server its resource configuration resolves to,
/// and the first `TestConnection` on it reports that server's own host key; a configuration
/// that resolves to no server reports none.
#[tokio::test]
async fn a_vpc_lattice_connector_reaches_the_server_its_resource_configuration_names() {
    let target = PrivateTarget::stand_up().await;
    // A second server of the same VPC, serving SFTP on a port of its own: the rule is the port
    // the TARGET listens on, not one fixed port, so the table drives both directions of it.
    let other = target.server_on_port(UNSERVED_PORT).await;
    let server_host = format!(
        "{}.server.transfer.{REGION}.amazonaws.com",
        target.server_id
    );
    let reaches_target = Some(target.host_key.clone());

    let rows: Vec<Row> = vec![
        Row {
            case: "the address of the server's endpoint interface, on the port it listens on",
            definition: Some(ip_resource(&target.private_ip)),
            port_ranges: &["22"],
            port_number: Some(22),
            reaches: reaches_target.clone(),
        },
        Row {
            case: "the same address with no PortNumber: 22 is the documented default",
            definition: Some(ip_resource(&target.private_ip)),
            port_ranges: &["1-65535"],
            port_number: None,
            reaches: reaches_target.clone(),
        },
        Row {
            case: "the same address, admitted by a span rather than a single port",
            definition: Some(ip_resource(&target.private_ip)),
            port_ranges: &["20-30"],
            port_number: Some(22),
            reaches: reaches_target.clone(),
        },
        Row {
            case: "the server's own endpoint host, named as a domain resource",
            definition: Some(dns_resource(&server_host)),
            port_ranges: &["22"],
            port_number: Some(22),
            reaches: reaches_target.clone(),
        },
        Row {
            case: "a server serving SFTP on a port of its own, reached on that port",
            definition: Some(ip_resource(&other.private_ip)),
            port_ranges: &["1-65535"],
            port_number: Some(UNSERVED_PORT),
            reaches: Some(other.host_key.clone()),
        },
        Row {
            case: "that same server reached on the default port, which it does not serve",
            definition: Some(ip_resource(&other.private_ip)),
            port_ranges: &["1-65535"],
            port_number: Some(22),
            reaches: None,
        },
        Row {
            case: "an address of the VPC that no endpoint interface holds",
            definition: Some(ip_resource(UNHELD_ADDRESS)),
            port_ranges: &["22"],
            port_number: Some(22),
            reaches: None,
        },
        Row {
            case: "a domain name outside this emulator",
            definition: Some(dns_resource("partner.example.com")),
            port_ranges: &["22"],
            port_number: Some(22),
            reaches: None,
        },
        Row {
            case: "a port the target SFTP server does not listen on",
            definition: Some(ip_resource(&target.private_ip)),
            port_ranges: &["1-65535"],
            port_number: Some(UNSERVED_PORT),
            reaches: None,
        },
        Row {
            case: "port ranges that do not admit the port the connector names",
            definition: Some(ip_resource(&target.private_ip)),
            port_ranges: &["80", "443"],
            port_number: Some(22),
            reaches: None,
        },
        Row {
            case: "an ARN naming no resource configuration at all",
            definition: None,
            port_ranges: &[],
            port_number: Some(22),
            reaches: None,
        },
    ];

    let mut unreachable_messages: Vec<(&str, String)> = Vec::new();
    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            definition,
            port_ranges,
            port_number,
            reaches,
        } = row;
        let arn = match definition {
            Some(definition) => {
                target
                    .resource_configuration(&format!("sftp-target-{index}"), definition, port_ranges)
                    .await
            }
            None => UNMINTED_RESOURCE_CONFIGURATION.to_string(),
        };
        // A connector that reaches its target is created trusting NO host key, which is the
        // call a client reads the key to pin out of; one whose target must not resolve
        // trusts the server's key already, so the verdict it earns is about the ENDPOINT
        // rather than about the keys it trusts.
        let sftp_config = if reaches.is_some() {
            json!({"UserSecretId": &target.secret})
        } else {
            json!({"UserSecretId": &target.secret, "TrustedHostKeys": [&target.host_key]})
        };
        let connector_id = target
            .create_connector(case, sftp_config, &arn, port_number)
            .await;
        let answer = target.test_connection(&connector_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected TestConnection 200, got {} with body {}",
            answer.status, answer.body
        );
        let reported_key = member_of(answer.get("SftpConnectionDetails"), "HostKey")
            .as_str()
            .map(str::to_string);
        let message = answer
            .get("StatusMessage")
            .as_str()
            .unwrap_or_default()
            .to_string();
        let status = answer.get("Status").as_str().unwrap_or_default().to_string();
        assert_eq!(
            status, STATUS_ERROR,
            "case {case:?}: a connector that trusts no key, and one whose target is \
             unreachable, both fail their test; got {status:?} with body {}",
            answer.body
        );

        if let Some(expected_key) = reaches {
            assert_eq!(
                reported_key.as_deref(),
                Some(expected_key.as_str()),
                "case {case:?}: expected the host key of the server the egress reaches, got \
                 {reported_key:?} in {}",
                answer.body
            );
            assert_eq!(
                message, "No TrustedHostKeys provided.",
                "case {case:?}: expected the verdict of a connector that trusts no host \
                 key, got {message:?}"
            );
        } else {
            assert_eq!(
                reported_key, None,
                "case {case:?}: expected no host key for a target nothing connected to, got \
                 {reported_key:?} in {}",
                answer.body
            );
            assert_ne!(
                message, "No TrustedHostKeys provided.",
                "case {case:?}: the connector trusts the server's key, so the verdict must \
                 be about the endpoint, got {message:?}"
            );
            unreachable_messages.push((case, message));
        }
    }

    // One fixed text for the one condition: every row whose configuration resolves to no
    // server earns the same verdict, whichever way it failed to resolve.
    for (case, message) in &unreachable_messages {
        let (first_case, first) = &unreachable_messages[0];
        assert_eq!(
            message, first,
            "cases {first_case:?} and {case:?} both reach no server, so they must report \
             the same verdict, got {first:?} and {message:?}"
        );
    }
}

/// RULE (the same one, walked end to end): the documented bootstrap sequence brings a
/// `VPC_LATTICE` connector into service — the first `TestConnection` hands the client the
/// server's host key to pin, a key that is not the one the server presented is refused with
/// the service's own wording, and the learned key pinned answers `OK`.
#[tokio::test]
async fn the_bootstrap_sequence_over_vpc_lattice_egress_pins_the_learned_host_key() {
    let target = PrivateTarget::stand_up().await;
    let arn = target
        .resource_configuration("sftp-bootstrap", ip_resource(&target.private_ip), &["22"])
        .await;
    let case = "a VPC Lattice connector created trusting no host key";
    let connector_id = target
        .create_connector(
            case,
            json!({"UserSecretId": &target.secret}),
            &arn,
            Some(22),
        )
        .await;

    // Learn: the one call that is supposed to hand the client the key to pin.
    let learned = poll_until(case, "TestConnection reports a host key", || async {
        let probe = target.test_connection(&connector_id).await;
        let host_key = member_of(probe.get("SftpConnectionDetails"), "HostKey").clone();
        (host_key.is_string(), host_key)
    })
    .await;
    let host_key = learned
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a host key, got {learned}"))
        .to_string();
    assert_eq!(
        host_key, target.host_key,
        "case {case:?}: expected the server's own host key, got {host_key:?}"
    );
    // The key reported is the one the server's own readers describe: its fingerprint is the
    // `HostKeyFingerprint` a description of that server carries.
    let key = ssh_key::PublicKey::from_openssh(&host_key)
        .expect("the reported host key is an OpenSSH public key");
    let described = target.described_fingerprint().await;
    assert_eq!(
        reported_fingerprint(&key),
        described,
        "case {case:?}: expected the reported key to be the server's described host key, \
         whose fingerprint is {described:?}"
    );

    // Pin the WRONG key: the verdict names a host key mismatch, and still reports the key
    // the server presented.
    let foreign_key = ecdsa_public_key(ECDSA_NISTP256_COORDINATE_BYTES, 0x07);
    for (stage, trusted, expected_status, expected_message) in [
        (
            "another server's key pinned",
            foreign_key.clone(),
            STATUS_ERROR,
            "The server key did not match any of the TrustedHostKeys.",
        ),
        (
            "the learned key pinned",
            host_key.clone(),
            STATUS_OK,
            st::TEST_CONNECTION_SUCCESS_MESSAGE,
        ),
    ] {
        let pinned = target
            .emulator
            .call(
                "UpdateConnector",
                json!({
                    "ConnectorId": &connector_id,
                    "SftpConfig": {"TrustedHostKeys": [&trusted]},
                }),
            )
            .await;
        assert_eq!(
            pinned.status, 200,
            "case {stage:?}: expected UpdateConnector 200, got {} with body {}",
            pinned.status, pinned.body
        );
        let answer = target.test_connection(&connector_id).await;
        let status = answer.get("Status").as_str().unwrap_or_default().to_string();
        let message = answer
            .get("StatusMessage")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            (status.as_str(), message.as_str()),
            (expected_status, expected_message),
            "case {stage:?}: expected ({expected_status:?}, {expected_message:?}), got \
             ({status:?}, {message:?}) in {}",
            answer.body
        );
        let reported_key = member_of(answer.get("SftpConnectionDetails"), "HostKey")
            .as_str()
            .map(str::to_string);
        assert_eq!(
            reported_key.as_deref(),
            Some(target.host_key.as_str()),
            "case {stage:?}: the host-key exchange happens first, so the presented key is \
             reported whatever the verdict, got {reported_key:?}"
        );
    }
}
