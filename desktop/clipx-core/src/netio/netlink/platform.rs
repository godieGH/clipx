//!
//! Platform-specific networking integration for Netlink.
//!
//! This module defines the common interfaces through which Netlink interacts
//! with the networking capabilities and information provided by each
//! operating system.
//!
//! The platform layer is responsible for translating OS-specific networking
//! facilities into ClipX's cross-platform networking model. This includes
//! discovering local network interfaces, obtaining their properties and
//! state, monitoring platform-level network changes, and performing
//! platform-specific networking operations when required.
//!
//! Each supported platform may implement these capabilities differently.
//! For example, Windows and Linux can use native Rust implementations, while
//! Android networking operations may require integration with Android APIs
//! through the Kotlin/UniFFI boundary.
//!
//! Platform-specific implementation details should remain within this layer.
//! The rest of Netlink should interact with common types and traits rather
//! than depending directly on operating-system APIs.
//!
//! # Responsibilities
//!
//! - Enumerate local network interfaces and report their properties.
//! - Report interface state, assigned addresses, and other available
//!   networking information.
//! - Monitor platform-level changes to network interfaces and their state.
//! - Provide platform-specific networking operations, such as binding
//!   sockets to a particular network or managing supported network types.
//! - Translate platform-specific failures into common platform errors.
//!
//! # Architecture
//!
//! Platform implementations provide the capabilities used by
//! [`super::NetworkLinkManager`].
//! The manager owns the common link model and coordinates link management
//! independently of the underlying operating system.
//!
//! This layer manages local networking capabilities and resources. It does
//! not own remote peer discovery, peer identities, or peer-path selection.

use crate::netio::netlink::NetworkLink;

use core::fmt;
use std::error::Error;

/// Platform-specific interface for obtaining local network-link information.
///
/// Each supported platform provides an implementation that knows how to
/// enumerate network interfaces and translate platform-specific information
/// into ClipX's common [`NetworkLink`] model.
///
/// The provider is responsible for gathering platform information. The
/// `NetworkLinkManager` is responsible for maintaining the current link
/// snapshot, interpreting changes, and coordinating link management.
///
/// Implementations may use different operating-system APIs, but callers
/// should not need to know those platform-specific details.
#[async_trait::async_trait]
pub trait NetworkLinkProvider: Send + Sync {
    /// Returns the network interfaces currently known to the platform.
    ///
    /// This is a snapshot, not a continuous stream of interface changes.
    /// Interfaces may be included even when they are down, disconnected,
    /// or have no assigned IP addresses.
    ///
    /// The returned links should contain the information the platform can
    /// determine, using `Unknown` where a property cannot be established.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformNetworkError`] if the platform cannot obtain the
    /// requested interface information.
    async fn get_links(&self) -> Result<Vec<NetworkLink>, PlatformNetworkError>;
}

/// An error encountered while obtaining or managing network information
/// through a platform-specific implementation.
///
/// This type provides a common error boundary so that platform-specific
/// failures can be reported to the `NetworkLinkManager` without exposing
/// operating-system-specific error types throughout the common Netlink API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformNetworkError(pub String);

impl PlatformNetworkError {
    /// Creates a platform network error with a descriptive message.
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for PlatformNetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Platform network error: {}", self.0)
    }
}

impl Error for PlatformNetworkError {}
