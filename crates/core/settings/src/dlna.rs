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

#[cfg(test)]
mod tests {
    use super::Dlna;
    use crate::env_of;

    #[test]
    fn dlna_is_off_without_a_user() {
        assert!(Dlna::from_env(&env_of(&[])).user.is_empty());
    }

    #[test]
    fn dlna_serves_on_jellyfins_port_by_default() {
        // 8096 is Jellyfin's HTTP port, the one its clients already look for.
        assert_eq!(Dlna::from_env(&env_of(&[])).port, 8096);
    }

    #[test]
    fn dlna_port_is_read_from_the_environment() {
        assert_eq!(Dlna::from_env(&env_of(&[("DLNA_PORT", "9000")])).port, 9000);
    }

    #[test]
    fn a_dlna_port_that_is_not_a_number_is_a_problem() {
        let env = env_of(&[("DLNA_PORT", "not-a-port")]);
        Dlna::from_env(&env);
        assert!(env.validate().is_err());
    }
}
