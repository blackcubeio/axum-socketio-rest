//! The bridge: the channels bound on a socket, each message answered through the axum `Router`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderName, HeaderValue, Request, Response, StatusCode, header};
use serde_json::{Map, Value, json};
use socketioxide::extract::{AckSender, SocketRef, TryData};
use tower::ServiceExt;

use crate::bearer::SocketToken;
use crate::options::{SOCKET_BEARER_FIELD, SocketIoRestOptions, SocketIoRestResponse};
use crate::routes::{SocketChannels, SocketRoute};

/// THE REST ROUTES ON THE SOCKET — every route declared by `SocketRoutes::route` answers its channel `verb:/path`
/// THROUGH THE ROUTER OF THE APPLICATION: the message becomes the request REST would have received (its path
/// parameters taken out and put in its path, under the prefix; the rest the query of a `GET`, the body otherwise, a
/// `DELETE` included; the headers of the socket), the router runs its middlewares (the guards), its extractors and
/// its handler, and its answer goes back in the ack as `{ statusCode, headers, body }` — a failure as `error_of` says.
///
/// The channels are bound on each socket by the gateway of the application ([`serve`](RestSocketBridge::serve), at its
/// connection), ONE listener per channel. A channel nobody declared has no listener: answering it (a 404) is the
/// gateway's business, as with Nest.
#[derive(Clone)]
pub struct RestSocketBridge {
    router: Router,
    routes: Arc<Vec<SocketRoute>>,
    options: Arc<SocketIoRestOptions>,
}

impl RestSocketBridge {
    /// The bridge of a router — the one the application serves, its state given, its routes nested under the prefix —
    /// and of the channels its routes declared.
    pub fn new(router: Router, channels: SocketChannels, options: SocketIoRestOptions) -> RestSocketBridge {
        let routes = channels.0;
        tracing::info!(
            "{} channels served: {}",
            routes.len(),
            routes
                .iter()
                .map(|route| route.channel.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        );
        RestSocketBridge {
            router,
            routes: Arc::new(routes),
            options: Arc::new(options),
        }
    }

    /// The channels served, in the order of their declaration.
    pub fn channels(&self) -> Vec<String> {
        self.routes.iter().map(|route| route.channel.clone()).collect()
    }

    /// THE HANDSHAKE OF A SOCKET, for the connect middleware of the gateway: the token of its `auth` (`{ token }`)
    /// checked by the application's [`bearer`](SocketIoRestOptions::bearer) and, when valid, kept on the socket with its
    /// identity (`socket.extensions`, `B::User`). `false` — the middleware refuses the socket — when the token is
    /// absent or not valid, and when the application gave no bearer: a token nobody can check admits nobody.
    pub async fn admit(&self, socket: &SocketRef, auth: &Value) -> bool {
        let token = auth
            .get("token")
            .and_then(Value::as_str)
            .filter(|token| token.is_empty() == false);
        match (&self.options.bearer, token) {
            (Some(bearer), Some(token)) => bearer.adopt(socket, token).await,
            (None, _) => {
                tracing::error!("{} : refused — admit without a bearer in the options", socket.id);
                false
            }
            (Some(_), None) => false,
        }
    }

    /// The channels of the routes bound on a socket just connected.
    pub fn serve(&self, socket: &SocketRef) {
        for route in self.routes.iter() {
            let bridge = self.clone();
            let route = route.clone();
            socket.on(
                route.channel.clone(),
                move |socket: SocketRef, TryData(message): TryData<Value>, ack: AckSender| {
                    let bridge = bridge.clone();
                    let route = route.clone();
                    async move {
                        let message = match message {
                            Ok(Value::Object(message)) => message,
                            _ => Map::new(),
                        };
                        let answer = bridge.answer(&route, &socket, message).await;
                        if let Err(error) = ack.send(&answer) {
                            tracing::warn!("{} : ack not sent — {error}", route.channel);
                        }
                    }
                },
            );
        }
    }

    /// The answer of a message: its refreshed token adopted, made into a request, served by the router.
    async fn answer(
        &self,
        route: &SocketRoute,
        socket: &SocketRef,
        mut message: Map<String, Value>,
    ) -> SocketIoRestResponse {
        // The reserved field of a refreshed token: adopted — awaited — BEFORE the message is served, so this message
        // already presents it; kept out of the query and the body, it is not a REST parameter.
        if let Some(Value::String(token)) = message.remove(SOCKET_BEARER_FIELD)
            && token.is_empty() == false
            && let Some(bearer) = &self.options.bearer
            && bearer.adopt(socket, &token).await == false
        {
            tracing::warn!(
                "{} : {SOCKET_BEARER_FIELD} refused on {} — current token kept",
                route.channel,
                socket.id
            );
        }
        let mut answer = match self.request_of(route, socket, message) {
            Ok(request) => match self.router.clone().oneshot(request).await {
                Ok(response) => answer_of(response).await,
                Err(never) => match never {},
            },
            Err(error) => {
                tracing::error!("{} : request not built — {error}", route.channel);
                internal_error()
            }
        };
        if answer.status_code >= 400
            && let Some(error_of) = &self.options.error_of
        {
            answer = error_of(answer, &route.channel);
        }
        if answer.status_code >= 500 {
            tracing::error!("{} → {}", route.channel, answer.status_code);
        }
        answer
    }

    /// The message as REST would have received it: its path parameters taken out (a parameter of the wrong form is an
    /// empty one) and put in its path, under the prefix; the rest the query of a GET, the body otherwise (DELETE
    /// included); the headers of the socket, and its token as `Authorization: Bearer`.
    fn request_of(
        &self,
        route: &SocketRoute,
        socket: &SocketRef,
        mut rest: Map<String, Value>,
    ) -> Result<Request<Body>, String> {
        let mut params: BTreeMap<String, String> = BTreeMap::new();
        for name in &route.names {
            let value = match rest.remove(name) {
                Some(Value::String(value)) => value,
                Some(Value::Number(value)) => value.to_string(),
                _ => String::new(),
            };
            params.insert(name.clone(), value);
        }
        let path = route
            .path
            .split('/')
            .map(|segment| match segment.strip_prefix(':') {
                Some(name) => encode_component(params.get(name).map(String::as_str).unwrap_or_default()),
                None => segment.to_string(),
            })
            .collect::<Vec<_>>()
            .join("/");
        let mut uri = format!("{}{}", self.options.prefix, path);
        let mut builder = Request::builder().method(route.verb.method());
        if let Some(headers_of) = &self.options.headers_of {
            for (name, value) in headers_of(socket) {
                match (HeaderName::try_from(name.to_lowercase()), HeaderValue::try_from(value)) {
                    (Ok(name), Ok(value)) => builder = builder.header(name, value),
                    _ => tracing::warn!("{} : header {name} left out (not a header)", route.channel),
                }
            }
        }
        // The token of the socket replaces an `authorization` of `headers_of`: the bearer of the socket is the one
        // checked.
        if let Some(SocketToken(token)) = socket.extensions.get::<SocketToken>()
            && let Some(headers) = builder.headers_mut()
        {
            match HeaderValue::try_from(format!("Bearer {token}")) {
                Ok(value) => {
                    headers.insert(header::AUTHORIZATION, value);
                }
                Err(_) => tracing::warn!("{} : token of {} left out (not a header)", route.channel, socket.id),
            }
        }
        let body = if route.verb.carries_query() {
            let query = query_of(&rest);
            if query.is_empty() == false {
                uri = format!("{uri}?{query}");
            }
            Body::empty()
        } else {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(Value::Object(rest).to_string())
        };
        builder.uri(uri).body(body).map_err(|error| error.to_string())
    }
}

/// The answer of a response: its status, its headers but their representation (`content-length`, and the
/// `content-type` of a success — what a route writes stays: the pagination, the `Location`), its body read as JSON when
/// it says so, as text otherwise, absent when empty.
async fn answer_of(response: Response<Body>) -> SocketIoRestResponse {
    let (parts, body) = response.into_parts();
    let status_code = parts.status.as_u16();
    let is_json = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("json"));
    let mut headers: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in &parts.headers {
        let representation = name == header::CONTENT_LENGTH || (name == header::CONTENT_TYPE && status_code < 400);
        if let (false, Ok(value)) = (representation, value.to_str()) {
            headers
                .entry(name.as_str().to_string())
                .and_modify(|joined| {
                    joined.push_str(", ");
                    joined.push_str(value);
                })
                .or_insert_with(|| value.to_string());
        }
    }
    let bytes = to_bytes(body, usize::MAX).await.unwrap_or_default();
    let text = || Value::String(String::from_utf8_lossy(&bytes).into_owned());
    let body = match (bytes.is_empty(), is_json) {
        (true, _) => None,
        (false, true) => Some(serde_json::from_slice(&bytes).unwrap_or_else(|_| text())),
        (false, false) => Some(text()),
    };
    SocketIoRestResponse {
        status_code,
        headers,
        body,
    }
}

/// The 500 of a request the bridge could not build.
fn internal_error() -> SocketIoRestResponse {
    let status = StatusCode::INTERNAL_SERVER_ERROR.as_u16();
    SocketIoRestResponse {
        status_code: status,
        headers: BTreeMap::from([("content-type".to_string(), "application/json".to_string())]),
        body: Some(json!({ "statusCode": status, "message": "Internal server error" })),
    }
}

/// The query of a message: a text as it is, a number or a boolean as its text, a list or an object as its JSON; a
/// `null` is left out.
fn query_of(rest: &Map<String, Value>) -> String {
    let mut query = form_urlencoded::Serializer::new(String::new());
    for (name, value) in rest {
        match value {
            Value::Null => {}
            Value::String(text) => {
                query.append_pair(name, text);
            }
            Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                query.append_pair(name, &value.to_string());
            }
        }
    }
    query.finish()
}

/// A path parameter as `encodeURIComponent` writes it: the unreserved characters as they are, every other byte `%XX`.
fn encode_component(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte);
        if unreserved {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
