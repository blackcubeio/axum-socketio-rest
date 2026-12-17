//! The bearer of the application: its access tokens checked and its refresh delegated, the same way on REST and on the
//! socket.

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::Route;
use cookie::{Cookie, SameSite};
use serde_json::json;
use socketioxide::extract::SocketRef;
use time::OffsetDateTime;
use tower::{Layer, Service};

use crate::routes::{SocketRoutes, Verb};

/// The httpOnly cookie the refresh token lives in — it never leaves it: neither the body nor the socket carry it.
pub const REFRESH_COOKIE: &str = "refreshToken";

/// THE ACCESS TOKENS OF THE APPLICATION — what it delegates to the package. Implemented, it turns the bearer on:
///   - on REST, [`bearer_guard`] checks the `Authorization: Bearer` of a request and puts its identity on it, and
///     [`bearer_routes`] serve `POST /auth/refresh` and `POST /auth/logout`;
///   - on the socket ([`SocketBearer`] in the options), the token of the handshake is checked and kept
///     ([`RestSocketBridge::admit`](crate::RestSocketBridge::admit)), presented as `Authorization: Bearer` on each
///     message, and a refreshed one ([`SOCKET_BEARER_FIELD`](crate::SOCKET_BEARER_FIELD)) adopted when valid.
///
/// Both functions are awaited: written `async fn`, they can read the accounts of the application in its database; a
/// check that needs nothing to wait for is an `async fn` without `.await`.
pub trait SocketIoBearer: Send + Sync + 'static {
    /// The identity a valid access token carries: put on the request (`Extension<User>`) for the handlers, and on the
    /// socket (`socket.extensions`).
    type User: Clone + Send + Sync + 'static;

    /// An access token checked (its signature, its expiry, its account): its identity, `None` when it is not valid.
    fn verify(&self, access_token: &str) -> impl Future<Output = Option<Self::User>> + Send;

    /// A new access token made from the refresh token of the cookie, `None` when it is refused.
    fn refresh(&self, refresh_token: &str) -> impl Future<Output = Option<String>> + Send;
}

/// The token a socket presents: the one of its handshake, then the last refreshed one it adopted.
#[derive(Clone)]
pub(crate) struct SocketToken(pub(crate) String);

/// What the bridge does with a token on a socket: checked, kept with its identity; `false` when it is not valid.
type AdoptToken = Arc<dyn Fn(SocketRef, String) -> Pin<Box<dyn Future<Output = bool> + Send>> + Send + Sync>;

/// The bearer of the application as the bridge holds it (`SocketIoRestOptions::bearer`): `SocketBearer::new(tokens)`.
#[derive(Clone)]
pub struct SocketBearer {
    adopt: AdoptToken,
}

impl SocketBearer {
    pub fn new<B: SocketIoBearer>(bearer: Arc<B>) -> SocketBearer {
        SocketBearer {
            adopt: Arc::new(move |socket: SocketRef, token: String| {
                let bearer = bearer.clone();
                Box::pin(async move {
                    match bearer.verify(&token).await {
                        Some(user) => {
                            socket.extensions.insert(user);
                            socket.extensions.insert(SocketToken(token));
                            true
                        }
                        None => false,
                    }
                })
            }),
        }
    }

    /// The token checked and, when valid, kept on the socket with its identity.
    pub(crate) async fn adopt(&self, socket: &SocketRef, token: &str) -> bool {
        (self.adopt)(socket.clone(), token.to_string()).await
    }
}

/// THE GUARD OF A GROUP OF ROUTES (`route_layer`, or `layer` on a router): the `Authorization: Bearer` of the request
/// checked by the application, its identity put on the request (`Extension<B::User>`); without a valid one, the 401 of
/// Nest, `{ message: "Unauthorized", statusCode: 401 }`. A socket message goes through it as a request does.
pub fn bearer_guard<B: SocketIoBearer>(
    bearer: Arc<B>,
) -> impl Layer<
    Route,
    Service: Service<Request, Response = Response, Error = Infallible, Future: Send + 'static>
                 + Clone
                 + Send
                 + Sync
                 + 'static,
> + Clone
+ Send
+ Sync
+ 'static {
    from_fn_with_state(bearer, guard::<B>)
}

/// THE ROUTES OF THE REFRESH, REST ONLY and public — merged where the application wants them, under its prefix:
///   - `POST /auth/refresh` reads the cookie [`REFRESH_COOKIE`] and answers `{ token }`, the new access token the
///     application made of it; without the cookie, 401 `no_refresh`; refused, 401 `invalid_refresh`;
///   - `POST /auth/logout` clears the cookie and answers `{ ok: true }`.
///
/// The login stays the application's (its credentials are its own): it sets the cookie with [`refresh_cookie`].
pub fn bearer_routes<S, B>(bearer: Arc<B>) -> SocketRoutes<S>
where
    S: Clone + Send + Sync + 'static,
    B: SocketIoBearer,
{
    SocketRoutes::new()
        .http(Verb::Post, "/auth/refresh", move |headers: HeaderMap| async move {
            refresh(bearer.as_ref(), &headers).await
        })
        .http(Verb::Post, "/auth/logout", logout)
}

/// The `Set-Cookie` of a refresh token, for the login: httpOnly, `SameSite=None` and `Secure` (a front served from
/// another origin sends it in its XHR; `Secure` is accepted on localhost), on `/`, expiring with the token
/// (`expires_at`, seconds since the epoch).
pub fn refresh_cookie(refresh_token: &str, expires_at: i64) -> String {
    let mut cookie = refresh_cookie_of(refresh_token.to_string());
    cookie.set_expires(OffsetDateTime::from_unix_timestamp(expires_at).unwrap_or(OffsetDateTime::UNIX_EPOCH));
    cookie.to_string()
}

/// The guard: the identity of a valid bearer joins the request, the 401 otherwise — an empty token is not presented to
/// the application.
async fn guard<B: SocketIoBearer>(State(bearer): State<Arc<B>>, mut request: Request, next: Next) -> Response {
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| token.is_empty() == false)
        .map(str::to_string);
    let user = match token {
        Some(token) => bearer.verify(&token).await,
        None => None,
    };
    match user {
        Some(user) => {
            request.extensions_mut().insert(user);
            next.run(request).await
        }
        None => unauthorized(None),
    }
}

/// `POST /auth/refresh`: the new access token, or the 401 that says why not.
async fn refresh<B: SocketIoBearer>(bearer: &B, headers: &HeaderMap) -> Response {
    match refresh_token_of(headers) {
        Some(refresh_token) => match bearer.refresh(&refresh_token).await {
            Some(token) => Json(json!({ "token": token })).into_response(),
            None => unauthorized(Some("invalid_refresh")),
        },
        None => unauthorized(Some("no_refresh")),
    }
}

/// `POST /auth/logout`: the cookie cleared, with the attributes it was set with.
async fn logout() -> Response {
    let mut cookie = refresh_cookie_of(String::new());
    cookie.make_removal();
    ([(header::SET_COOKIE, cookie.to_string())], Json(json!({ "ok": true }))).into_response()
}

/// The refresh token of the request's cookies, `None` when absent or empty.
fn refresh_token_of(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(Cookie::split_parse)
        .filter_map(Result::ok)
        .find(|cookie| cookie.name() == REFRESH_COOKIE)
        .map(|cookie| cookie.value().to_string())
        .filter(|token| token.is_empty() == false)
}

/// The refresh cookie and its attributes — the same to set it and to clear it.
fn refresh_cookie_of(value: String) -> Cookie<'static> {
    Cookie::build((REFRESH_COOKIE, value))
        .http_only(true)
        .same_site(SameSite::None)
        .secure(true)
        .path("/")
        .build()
}

/// The 401 of Nest: `UnauthorizedException()` bare, or with its message.
fn unauthorized(message: Option<&str>) -> Response {
    let body = match message {
        Some(message) => json!({ "message": message, "error": "Unauthorized", "statusCode": 401 }),
        None => json!({ "message": "Unauthorized", "statusCode": 401 }),
    };
    (StatusCode::UNAUTHORIZED, Json(body)).into_response()
}
