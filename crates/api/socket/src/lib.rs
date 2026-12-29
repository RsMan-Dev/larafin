//! api/socket: the WebSocket a signed-in device keeps open, for keep-alives, the dashboard's live sessions and remote control.

mod provider;
mod routes;
mod socket;

pub use provider::SocketServiceProvider;
pub use socket::open;
