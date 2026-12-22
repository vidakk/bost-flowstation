//! Brew protocol integration for TETRA group call bridging via a pluggable network transport
//!
//! The transport (WebSocket, QUIC, TCP, …) is injected at construction time.
//! See [`websocket_transport_config`] for the default WebSocket configuration
//! used with TetraPack/BrandMeister.

pub mod components;
pub mod entity;
pub mod protocol;
pub mod sds_backlog;
pub mod worker;

pub use components::brew_routable::feature_sds_enabled;
pub use components::brew_routable::group_sds_to_network;
pub use components::brew_routable::BREW_EXT_GROUP_SDS;
pub use components::brew_routable::lip_forward_issi;
/// Convenience re-export of commonly externally used functions
pub use components::brew_routable::is_active;
pub use components::brew_routable::is_brew_external_subscriber_allowed;
pub use components::brew_routable::is_brew_gssi_routable;
pub use components::brew_routable::is_brew_inbound_allowed;
pub use components::brew_routable::is_brew_issi_routable;
pub use components::brew_routable::is_lst_dispatch_active;
pub use components::brew_routable::is_lst_operator_issi;
pub use components::brew_routable::is_network_group_inbound_allowed;
pub use components::brew_routable::is_site_linked;
pub use components::brew_routable::network_group_inbound_allowed_from_network;
pub use components::brew_routable::lst_operator_issi;

use std::time::Duration;

use crate::network::transports::websocket::{WebSocketTransport, WebSocketTransportConfig};
use tetra_config::bluestation::CfgBrew;

pub const BREW_PROTOCOL_VERSION: &str = "brew";

/// Software name in the `User-Agent` of the Brew connection: the upstream project this fork is
/// built on, whose Brew client it uses. Kept apart from [`tetra_core::PRODUCT_NAME`], so renaming
/// the station's display does not make it an unknown client to a Brew server such as TetraPack.
pub const BREW_CLIENT_NAME: &str = "Bost FlowStation";

/// Build a [`WebSocketTransportConfig`] from the Brew section of the stack config.
///
/// This wires the Brew-specific defaults (endpoint path `/brew/`, subprotocol `"brew"`,
/// heartbeat intervals) into the generic WebSocket transport.
pub fn websocket_transport_config(cfg: &CfgBrew) -> WebSocketTransportConfig {
    WebSocketTransportConfig {
        host: cfg.host.clone(),
        port: cfg.port,
        use_tls: cfg.tls,
        digest_auth_credentials: match (&cfg.username, &cfg.password) {
            (Some(u), Some(p)) => Some((u.clone(), p.clone())),
            _ => None,
        },
        endpoint_path: "/brew/".to_string(),
        subprotocol: Some(BREW_PROTOCOL_VERSION.to_string()),
        user_agent: brew_user_agent(),
        heartbeat_interval: Duration::from_secs(10),
        heartbeat_timeout: Duration::from_secs(30),
        custom_root_certs: None,
        basic_auth_credentials: None,
    }
}

/// `User-Agent` of the Brew connection, `<software-name>/<software-version>` as the Brew
/// specification asks for.
fn brew_user_agent() -> String {
    format!("{}/{}", BREW_CLIENT_NAME, tetra_core::STACK_VERSION)
}

/// Create a [`WebSocketTransport`] configured for Brew from the stack config.
pub fn new_websocket_transport(cfg: &CfgBrew) -> WebSocketTransport {
    WebSocketTransport::new(websocket_transport_config(cfg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brew_user_agent_names_the_upstream_client() {
        assert_eq!(brew_user_agent(), format!("Bost FlowStation/{}", tetra_core::STACK_VERSION));
    }
}
