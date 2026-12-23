// SPDX-License-Identifier: CC0-1.0

//! A small, authenticated loopback server for tools/team-local/scenario.py.
//! All six services share the same engine and in-process callback router.

use engine::InMemoryEngine;
use service_com_amazonaws_dynamodb_dynamodb_20120810 as dynamodb;
use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_identitystore_awsidentitystore as identitystore;
use service_com_amazonaws_sfn_awsstepfunctions as sfn;
use service_com_amazonaws_ssoadmin_swbexternalservice as ssoadmin;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use smithy_server_runtime::MultiServiceRouter;
use std::net::Ipv4Addr;
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    emulator_server::set_emulator_home_dir(".aws/emulator")?;
    emulator_server::set_authentication(true);
    let mut router = MultiServiceRouter::new();
    let engine = Arc::new(InMemoryEngine::new());
    router.register_service(iam::EmulatedService::new(engine.clone()));
    router.register_service(sts::EmulatedService::new(engine.clone()));
    router.register_service(dynamodb::EmulatedService::new(engine.clone()));
    router.register_service(identitystore::EmulatedService::new(engine.clone()));
    router.register_service(ssoadmin::EmulatedService::new(engine.clone()));
    router.register_service(sfn::EmulatedService::new(engine));

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(16 * 1024 * 1024)
        .build()?
        .block_on(emulator_server::serve_emulator_on(
            router,
            Ipv4Addr::LOCALHOST.into(),
            0,
        ))?;
    Ok(())
}
