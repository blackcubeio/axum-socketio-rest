//! What the application tells the bridge, and the answer of a channel.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use socketioxide::extract::SocketRef;

use crate::bearer::SocketBearer;

/// The reserved field a socket message may carry a freshly refreshed access token in, so a long-lived socket does not
/// keep presenting an expired one. Optional: a message without it is served exactly as before. The front puts it there
/// only right after a refresh; the bridge takes it out of the message (it reaches neither query nor body) and, when the
/// application gave its [`bearer`](SocketIoRestOptions::bearer), adopts it when valid — the socket presents it from
/// this message on.
pub const SOCKET_BEARER_FIELD: &str = "__bearerToken";

/// The answer of a channel, in the ack — the form of an HTTP response: its status, its headers (the pagination, the
/// `Location`), its body (absent when the response has none).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SocketIoRestResponse {
    pub status_code: u16,
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
}

/// The headers of the request made of a message, read by the middlewares as on REST — besides the `authorization` of
/// the [`bearer`](SocketIoRestOptions::bearer), which wins over one given here.
pub type HeadersOf = Arc<dyn Fn(&SocketRef) -> Vec<(String, String)> + Send + Sync>;

/// The answer of a message that failed (a status of 400 or more), from the answer of the application and the channel.
pub type ErrorOf = Arc<dyn Fn(SocketIoRestResponse, &str) -> SocketIoRestResponse + Send + Sync>;

/// What the application tells the bridge — everything else is read on its REST routes.
#[derive(Clone, Default)]
pub struct SocketIoRestOptions {
    /// The prefix the REST routes are served under (`/api`, the path the application nests them at): the path of the
    /// request made of a message carries it, as REST would — the channel does not (`get:/items/:id`).
    pub prefix: String,
    /// The access tokens of the application (`SocketBearer::new(tokens)`): the token of the handshake checked
    /// ([`admit`](crate::RestSocketBridge::admit)), presented as `Authorization: Bearer` on each message, a refreshed
    /// one adopted. When absent: no token on the socket, and `admit` refuses every socket.
    pub bearer: Option<SocketBearer>,
    /// The headers of the request made of a message. None when absent.
    pub headers_of: Option<HeadersOf>,
    /// The answer of a message that failed. When absent: the answer of the application, as REST gives it.
    pub error_of: Option<ErrorOf>,
}
