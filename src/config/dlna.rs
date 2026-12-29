use laravel::config::Section;

/// The DLNA server of the local network, off until it is told whose library to show: a television asks for no password.
#[derive(Debug, Clone, Section)]
pub struct Dlna {
    /// The name of the account whose libraries every device of the local network may browse and play; empty: no DLNA.
    #[env("DLNA_USER", default = "")]
    pub user: String,
    /// The port of this server on the local network.
    #[env("DLNA_PORT", default = 8096)]
    pub port: u16,
    /// This server's address on the network the televisions are on; empty: the one the system answers them from.
    #[env("DLNA_ADDRESS", default = "")]
    pub address: String,
}
