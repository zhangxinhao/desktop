//! The check an address passes before it is saved: the server there must say it is the Cloud
//! server, deployed at exactly that base address.

use ora_backend::{BackendError, ErrorClassification};
use ora_contracts::{EmptyErrorParams, PublicError};

use super::super::api::{CallError, CloudApi};
use super::super::server::CloudServer;

/// What `GET /api/v1/server` names itself on the only server kind this build signs in to.
const SERVER_PRODUCT: &str = "ora-server";

/// Asks `server` what it is and accepts it only as the Cloud server published at the same base
/// address. The address keeps its path as the context root, so a pasted page link, a wrong root,
/// or another system sharing the host would otherwise be saved and receive the sign-in.
pub(super) async fn confirm<A: CloudApi>(
    api: &A,
    server: &CloudServer,
) -> Result<(), BackendError> {
    let not_recognized = |context: String| {
        BackendError::new(
            ErrorClassification::InvalidRequest,
            PublicError::CloudServerNotRecognized(EmptyErrorParams {}),
            context,
        )
    };
    let identity = api.identify(server).await.map_err(|error| match error {
        CallError::Unreachable(reason) => BackendError::new(
            ErrorClassification::HostUnavailable,
            PublicError::CloudServerUnreachable(EmptyErrorParams {}),
            format!("the Cloud server address did not answer: {reason}"),
        ),
        // A 404, or a page that is not the contract's JSON: something else lives at this address.
        CallError::Rejected => not_recognized("the address refused the server check".to_owned()),
        CallError::Request(reason) => {
            not_recognized(format!("the address is not the Cloud server: {reason}"))
        }
    })?;
    // The published address goes through the same normalization, so only a different host or
    // context root is a mismatch, not another spelling of the same one.
    let published = CloudServer::parse(&identity.public_url).ok();
    if identity.product != SERVER_PRODUCT || published.as_ref() != Some(server) {
        return Err(not_recognized(format!(
            "the address answered as {} at {}",
            identity.product, identity.public_url
        )));
    }
    Ok(())
}
