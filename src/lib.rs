//! THE REST ROUTES ON SOCKET.IO, for axum — the port of `@blackcube/nestjs-socketio-rest`. The routes declared by
//! [`SocketRoutes::route`] are served by REST AND on their Socket.IO channel `verb:/path` (`get:/items/:id`), through
//! THE SAME axum `Router`: a message becomes the request REST would have received, the application answers it with its
//! middlewares (its guards), its extractors and its handlers, and the answer goes back in the ack as an HTTP response,
//! `{ statusCode, headers, body }`. Nothing is written twice.
//!
//! THE BEARER, the same way on both sides: the application implements [`SocketIoBearer`] (its access tokens checked,
//! its refresh made) and the package does the rest — the guard of REST ([`bearer_guard`]), the refresh and the logout
//! ([`bearer_routes`]), the token of the socket checked at its handshake, presented on each message, refreshed without
//! reconnecting ([`SocketBearer`]).

mod bearer;
mod bridge;
mod options;
mod routes;

pub use bearer::{REFRESH_COOKIE, SocketBearer, SocketIoBearer, bearer_guard, bearer_routes, refresh_cookie};
pub use bridge::RestSocketBridge;
pub use options::{ErrorOf, HeadersOf, SOCKET_BEARER_FIELD, SocketIoRestOptions, SocketIoRestResponse};
pub use routes::{SocketChannels, SocketRoutes, Verb};
