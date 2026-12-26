// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceHealth` reports for a registered instance whose backend answers on a
//! socket NO program of its own opened.
//!
//! The rule asserted here: **a connection check of a registered instance is answered wherever
//! ANYTHING on that machine holds the socket on the target's port — the daemons its image
//! ships enabled as much as the servers its own program started** — because "a health check
//! simply attempts to open a TCP connection to the instance on the specified port"
//! (`smithy_query(query="doc",shape="HealthCheck",member="Target")`) and what answers a
//! connection is whoever holds that socket. So a `TCP` or `SSL` target naming the port of a
//! daemon the image ships reaches `InService`/`N/A`/`N/A` once `HealthyThreshold` consecutive
//! checks have been answered, while a port the machine holds no socket on, and a machine whose
//! own program STOPPED that daemon, answer no check and reach the failed-threshold triple on
//! `UnhealthyThreshold` consecutive checks.
//!
//! An `HTTP`/`HTTPS` target is the same connection plus a document — "a HTTP GET request is
//! issued to the instance on the given port and path", where "any answer other than \"200 OK\"
//! … is considered unhealthy" — so such a target on the daemon's own socket is NOT answered:
//! that daemon serves no document.
//!
//! The rows differ along what the rule generalises over: the target's protocol (all four), the
//! port it names (the one the image's daemon holds, the one a server of the guest's own program
//! holds, and one the machine holds no socket on) and what the machine's program did to that
//! daemon (nothing, stopped it, or started a server of its own beside it). The port is the one
//! Amazon EC2's own machines hold that socket on
//! (`service_com_amazonaws_ec2_amazonec2::state::guest_sockets::SSH_PORT`), never a literal
//! retyped here, and every backend is launched through EC2's OWN API on the same engine.
//!
//! Where a row stands on its load balancer's timeline is PLACED through the harness's
//! `place_registration`, so nothing is slept for and what a read settles does not depend on how
//! long the suite took to get there.

use service_com_amazonaws_ec2_amazonec2::state::guest_sockets::{SSH_DAEMON, SSH_PORT};
use service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::state::{
    HEALTH_FAILED_HEALTH_CHECKS, HEALTH_IN_SERVICE, HEALTH_REGISTRATION_IN_PROGRESS,
    InstanceHealth,
};
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    call, emulator_with_ec2, kid_text, launch_backend, members, param, parse, place_registration,
    serving_user_data, settle_ec2_transition,
};

/// The region every call here is signed for.
const REGION: &str = "us-east-1";

/// A port the machines of this emulator hold NO socket on: one past the daemon's, which no
/// program of any backend below opens either.
const UNHELD_PORT: i32 = SSH_PORT + 1;

/// The port a backend's OWN program is given to serve on, so a row can name the daemon's socket
/// and the guest's own server apart.
const SERVED_PORT: i32 = 8080;

/// The health triple of one `InstanceState` member: `(State, ReasonCode, Description)`.
type Triple = (Option<String>, Option<String>, Option<String>);

/// The triple a stored `InstanceHealth` is reported as on the wire, so every expectation is
/// the service's own constant rather than a sentence retyped here.
fn triple(health: InstanceHealth) -> Triple {
    (
        Some(health.state.to_string()),
        Some(health.reason_code.to_string()),
        Some(health.description.to_string()),
    )
}

/// What the machine behind a registration was told to do with its own services.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guest {
    /// Nothing: the machine came up on its image alone, so the only sockets it holds are the
    /// ones that image ships enabled.
    Image,
    /// Its own program STOPPED the daemon the image ships, so that socket is gone.
    DaemonStopped,
    /// Its own program started a server of its own on [`SERVED_PORT`], beside the daemon.
    OwnServer,
}

impl Guest {
    /// The user data a launch carries for this machine.
    ///
    /// The program is a cloud-config `bootcmd`, the commands the init system runs on every
    /// boot, exactly as the harness's own serving program is.
    fn user_data(self) -> Option<String> {
        match self {
            Self::Image => None,
            Self::DaemonStopped => Some(format!(
                "#cloud-config\nbootcmd:\n  - systemctl stop {SSH_DAEMON}\n"
            )),
            Self::OwnServer => Some(serving_user_data(SERVED_PORT, &["/ping"])),
        }
    }
}

/// One row: the `HealthCheck$Target` a load balancer checks with, what the machine behind its
/// one registration is running, and the health that check settles to.
struct Case {
    /// Also the load balancer's name.
    name: &'static str,
    /// The `HealthCheck$Target`, built from the port it names so no literal port appears here.
    target: String,
    guest: Guest,
    /// Whether the checks of this row are ANSWERED, which decides both the threshold the
    /// verdict is reached on and the triple it reports.
    answered: bool,
}

impl Case {
    /// The triple this row's instance ends up reporting.
    fn expected(&self) -> Triple {
        match self.answered {
            true => triple(HEALTH_IN_SERVICE),
            false => triple(HEALTH_FAILED_HEALTH_CHECKS),
        }
    }
}

/// Both thresholds every row below is configured with: the minimum the model admits for them
/// (`@range(min: 2, max: 10)`), so one check short of the threshold is still a run of checks.
/// The run each threshold asks for is spanned by `instance_health_follows_the_backend`.
const THRESHOLD: i32 = 2;

/// The rows: every protocol a target may name, against the daemon's socket, a server of the
/// guest's own and a port the machine holds no socket on.
fn health_cases() -> Vec<Case> {
    vec![
        Case {
            name: "a-tcp-target-on-the-images-own-daemon",
            target: format!("TCP:{SSH_PORT}"),
            guest: Guest::Image,
            answered: true,
        },
        Case {
            name: "an-ssl-target-on-the-images-own-daemon",
            target: format!("SSL:{SSH_PORT}"),
            guest: Guest::Image,
            answered: true,
        },
        Case {
            // The daemon holds the socket, so the connection is made — and it serves no
            // document, so a target that asks for one is answered by nothing.
            name: "an-http-target-on-the-images-own-daemon",
            target: format!("HTTP:{SSH_PORT}/ping"),
            guest: Guest::Image,
            answered: false,
        },
        Case {
            name: "an-https-target-on-the-images-own-daemon",
            target: format!("HTTPS:{SSH_PORT}/ping"),
            guest: Guest::Image,
            answered: false,
        },
        Case {
            name: "a-tcp-target-on-a-port-the-machine-holds-no-socket-on",
            target: format!("TCP:{UNHELD_PORT}"),
            guest: Guest::Image,
            answered: false,
        },
        Case {
            // The machine's own program stopped the unit, so the socket it held is gone: the
            // verdict follows the machine rather than the image.
            name: "a-tcp-target-on-a-daemon-the-guest-stopped",
            target: format!("TCP:{SSH_PORT}"),
            guest: Guest::DaemonStopped,
            answered: false,
        },
        Case {
            // A machine running a server of its own holds BOTH sockets.
            name: "a-tcp-target-on-the-daemon-beside-the-guests-own-server",
            target: format!("TCP:{SSH_PORT}"),
            guest: Guest::OwnServer,
            answered: true,
        },
        Case {
            name: "a-tcp-target-on-the-guests-own-server",
            target: format!("TCP:{SERVED_PORT}"),
            guest: Guest::OwnServer,
            answered: true,
        },
        Case {
            // The guest stopped the daemon and started nothing, so its own server's port is
            // held by nothing either.
            name: "a-tcp-target-on-a-port-no-program-of-the-guest-opened",
            target: format!("TCP:{SERVED_PORT}"),
            guest: Guest::DaemonStopped,
            answered: false,
        },
    ]
}

/// Create one load balancer named `name` with a TCP listener onto the daemon's own port, which
/// is the listener a balancer in front of such a backend carries.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("Listeners.member.1.Protocol", "TCP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", &SSH_PORT.to_string()),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// Configure the health check of `case`'s load balancer with the row's own target.
async fn configure_health_check(router: &MultiServiceRouter, case: &Case) {
    let configured = call(
        router,
        REGION,
        "ConfigureHealthCheck",
        &[
            param("LoadBalancerName", case.name),
            param("HealthCheck.Target", &case.target),
            param("HealthCheck.Interval", "5"),
            param("HealthCheck.Timeout", "2"),
            param("HealthCheck.UnhealthyThreshold", &THRESHOLD.to_string()),
            param("HealthCheck.HealthyThreshold", &THRESHOLD.to_string()),
        ],
    )
    .await;
    assert_eq!(
        configured.status, 200,
        "case {:?}: ConfigureHealthCheck must answer 200, got {}",
        case.name, configured.body
    );
}

/// Register `instance_id` with `name`'s load balancer.
async fn register(router: &MultiServiceRouter, name: &str, instance_id: &str) {
    let registered = call(
        router,
        REGION,
        "RegisterInstancesWithLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("Instances.member.1.InstanceId", instance_id),
        ],
    )
    .await;
    assert_eq!(
        registered.status, 200,
        "case {name:?}: RegisterInstancesWithLoadBalancer must answer 200, got {}",
        registered.body
    );
}

/// The triple `name`'s load balancer reports for `instance_id` now.
async fn health(router: &MultiServiceRouter, name: &str, instance_id: &str) -> Triple {
    let answer = call(
        router,
        REGION,
        "DescribeInstanceHealth",
        &[param("LoadBalancerName", name)],
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {name:?}: DescribeInstanceHealth must answer 200, got {}",
        answer.body
    );
    let doc = parse(&answer.body);
    let reported = members(answer.result(&doc), "InstanceStates");
    assert_eq!(
        reported.len(),
        1,
        "case {name:?}: one InstanceState per registered instance, got {}",
        answer.body
    );
    let member = reported[0];
    assert_eq!(
        kid_text(member, "InstanceId"),
        Some(instance_id.to_string()),
        "case {name:?}: the member must be about the registered instance, got {}",
        answer.body
    );
    (
        kid_text(member, "State"),
        kid_text(member, "ReasonCode"),
        kid_text(member, "Description"),
    )
}

/// A connection check is answered by whatever holds the socket on the target's port, the
/// daemons the machine's image ships enabled among them.
#[tokio::test]
async fn a_check_is_answered_by_whatever_holds_the_socket_on_the_targets_port() {
    let (router, engine) = emulator_with_ec2();

    for case in health_cases() {
        let user_data = case.guest.user_data();
        let instance_id =
            launch_backend(&router, REGION, None, case.name, user_data.as_deref()).await;
        // The machine has to be up — and its own program performed — before anything of it
        // holds a socket.
        settle_ec2_transition().await;

        create_load_balancer(&router, case.name).await;
        configure_health_check(&router, &case).await;
        register(&router, case.name, &instance_id).await;

        // One check short of the threshold: whichever way the checks are going, no verdict has
        // been reached yet.
        let deciding = u32::try_from(THRESHOLD).expect("a configured threshold");
        place_registration(
            &engine,
            REGION,
            case.name,
            &instance_id,
            deciding.saturating_sub(1),
        );
        let short = health(&router, case.name, &instance_id).await;
        assert_eq!(
            short,
            triple(HEALTH_REGISTRATION_IN_PROGRESS),
            "case {:?}: after {} of {deciding} checks of target {:?}, got {short:?}",
            case.name,
            deciding.saturating_sub(1),
            case.target
        );

        // The check that reaches the threshold: the verdict follows what the checks observed.
        place_registration(&engine, REGION, case.name, &instance_id, deciding);
        let settled = health(&router, case.name, &instance_id).await;
        assert_eq!(
            settled,
            case.expected(),
            "case {:?}: after {deciding} checks of target {:?} against {:?}, got {settled:?}",
            case.name,
            case.target,
            case.guest
        );

        // The verdict is READ: polling again answers the same thing.
        let polled = health(&router, case.name, &instance_id).await;
        assert_eq!(
            polled, settled,
            "case {:?}: a second poll must answer what the first one did, got {polled:?}",
            case.name
        );
    }
}
