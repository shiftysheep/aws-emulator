// SPDX-License-Identifier: CC0-1.0

//! Relocated suite: its rows now live in the crate that owns what they test, and only the
//! TLS client they lent this crate stays here.
//!
//! The rule they drove — the certificate authority a cluster publishes beside its endpoint
//! is what verifies THAT endpoint, and every request made over the published kubeconfig is
//! recorded in the cluster's own audit log under the username its access entry maps — spans
//! Amazon EKS, IAM, STS and CloudWatch Logs, and the Amazon EKS crate depends on all three
//! of those peers, so its own integration-test target links every service the rule spans.
//! The rows are pinned there, in
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/published_kubeconfig_is_usable_and_audited.rs`.
//!
//! What stays is [`tls_exchange`]: it is the one TLS client of THIS test crate for a
//! cluster's published address, and a sibling suite of this directory calls it
//! (`crate::eks_stack_deployed_nodegroup_pulls_its_cached_image`), so a second copy of it
//! would be compiled into this crate's one test binary — which links every service crate of
//! the workspace and has to stay inside the link budget the merge gate measures.

use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};
use std::sync::Arc;

use rustls::pki_types::pem::PemObject as _;

/// One exchange on a cluster's published port, over a TLS connection whose ONLY trust
/// anchor is `authority_pem` and whose server name is `server_name`.
///
/// `request` is `None` for a caller that asks nothing but whether the handshake is
/// accepted. Synchronous: it is run on a blocking thread so the emulator's listener, which
/// lives on the test runtime, is free to answer it.
///
/// `pub(crate)` because it is the one TLS client of this test crate for a cluster's
/// published address: a suite that dials one over the authority `DescribeCluster` published
/// calls this rather than compiling a second copy of it into the crate's one test binary.
pub(crate) fn tls_exchange(
    server_name: String,
    port: u16,
    authority_pem: String,
    request: Option<String>,
) -> Result<String, String> {
    let mut roots = rustls::RootCertStore::empty();
    // Every certificate the material carries is installed, which is what a client
    // built from a kubeconfig's certificate-authority data does with a bundle.
    for certificate in rustls::pki_types::CertificateDer::pem_slice_iter(authority_pem.as_bytes()) {
        let certificate = certificate
            .map_err(|error| format!("the published authority must be a PEM certificate: {error}"))?;
        roots.add(certificate).map_err(|error| {
            format!("the published authority must load as a trust anchor: {error}")
        })?;
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|error| format!("the TLS client must configure: {error}"))?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let dialled = rustls::pki_types::ServerName::try_from(server_name.clone())
        .map_err(|error| format!("{server_name:?} must be a server name: {error}"))?;
    let mut connection = rustls::ClientConnection::new(Arc::new(config), dialled)
        .map_err(|error| format!("the TLS client must connect: {error}"))?;
    // The emulator's OWN listener, on the port it published. A loopback literal, so
    // this suite dials nothing but this machine.
    let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("the published address must accept: {error}"))?;
    connection
        .complete_io(&mut socket)
        .map_err(|error| format!("the handshake must complete: {error}"))?;
    let Some(request) = request else {
        return Ok(String::new());
    };
    let mut stream = rustls::StreamOwned::new(connection, socket);
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("the request must be written: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("the request must be flushed: {error}"))?;
    let mut raw = Vec::new();
    loop {
        let mut buffer = [0_u8; 4096];
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => raw.extend_from_slice(&buffer[..read]),
            // A server that closes without a TLS close notification has still sent
            // its whole answer, which is what this read is after.
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionAborted
                ) =>
            {
                break;
            }
            Err(error) => return Err(format!("the answer must be read: {error}")),
        }
    }
    Ok(String::from_utf8_lossy(&raw).to_string())
}
