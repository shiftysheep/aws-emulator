// SPDX-License-Identifier: CC0-1.0

//! The SILENCE half of the rule [`crate::elb_health_check_reads_what_the_instance_serves`]
//! states: a member whose guest's listening ports Amazon EC2 does not know AT ALL is not
//! condemned by its target group.
//!
//! The rule asserted here: **a health check of an `instance` target is failed for the port it
//! connects to only against ports something behind the registration is POSITIVELY held to be
//! listening on. A guest whose own program asked for a command this emulator performs nothing of
//! may have been asking it to SERVE, so what that machine listens on is not known and no port of
//! it is contradicted: its registration is reported `healthy`, and a group whose
//! `HealthCheckType` names `ELB` keeps the member `Healthy`.**
//!
//! This is the row that keeps the verdict of the suite beside it from being a verdict on
//! silence: there, a member Amazon EC2 holds no server for answers on no port and is reported
//! `unhealthy`; here, a member Amazon EC2 holds nothing ABOUT keeps its own word. Both are driven
//! through that suite's harness ([`crate::elb_health_check_reads_what_the_instance_serves::drive`]),
//! so the two differ in the member's own program and in nothing else.

use crate::elb_health_check_reads_what_the_instance_serves::{
    drive, Row, CHECKED_BY_ELB, MEMBER_HEALTHY, TARGET_HEALTHY,
};

/// The user data of a guest whose program asks for a server program this emulator has none of at
/// all — the shape of every user data that ships an application of the caller's own, which is
/// what leaves Amazon EC2 holding no statement about that machine's ports.
const UNKNOWN_PROGRAM_SERVER: &str = "#!/bin/bash\n\
     mkdir -p /srv/app\n\
     echo ok > /srv/app/index.html\n\
     socat TCP-LISTEN:80,fork,reuseaddr EXEC:/srv/app/answer\n";

/// RULE: a member whose guest's listening ports this account does not know is not failed for the
/// port its checks connect to, so its registration is reported `healthy` and the group that
/// takes the load balancer's verdict keeps it.
#[tokio::test]
async fn a_member_whose_listening_ports_are_unknown_keeps_its_own_word() {
    drive(&Row {
        case: "a member whose program asks for a server this emulator has none of",
        slug: "unknown",
        user_data: Some(UNKNOWN_PROGRAM_SERVER),
        health_check_port: None,
        interval_seconds: None,
        health_check_type: CHECKED_BY_ELB,
        target_state: TARGET_HEALTHY,
        member_status: MEMBER_HEALTHY,
        replaced: false,
    })
    .await;
}
