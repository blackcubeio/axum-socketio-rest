# axum-socketio-rest

Write a REST route once, serve it on Socket.IO too.

axum bridge: the REST routes declared with `SocketRoutes::route` are served on Socket.IO (socketioxide) through the
same axum `Router` — the same middlewares (the guards), the same extractors, the same answers. The port of
[`@blackcube/nestjs-socketio-rest`](https://www.npmjs.com/package/@blackcube/nestjs-socketio-rest): same channels,
same messages, same answers.

Documentation: [docs/](https://github.com/blackcubeio/axum-socketio-rest/blob/main/docs/index.md) for developers,
[llm-doc/](https://github.com/blackcubeio/axum-socketio-rest/blob/main/llm-doc/index.md) for LLMs — both shipped in the
crate as well.

## One route, two modes

| | REST | Socket.IO |
|---|---|---|
| Request | `GET /api/items/12` | `emit('get:/items/:id', { id: 12 }, ack)` |
| With a query | `GET /api/items?status=open` | `emit('get:/items', { status: 'open' }, ack)` |
| Answer | `200` and its body | the ack: `{ "statusCode": 200, "headers": {}, "body": … }` |

The channel is the path template (`get:/items/:id`), never the path of one resource (`get:/items/12`): one channel
per route, whatever the number of ids. The path parameters and the query travel in the message.

With [`@blackcube/aurelia-api`](https://github.com/blackcubeio/aurelia-api) the client writes the call once:

```typescript
api.url('/items/:id', { id: 12 }).get<Item>()
```

On its HTTP transport the URL is filled (`GET /api/items/12`). On its Socket.IO transport the template is the channel
and the parameters go in the message. The application chooses the transports and their order; the code of the call
does not change.

## Installation

```toml
[dependencies]
axum-socketio-rest = "1.0"
```

It works with `axum` `0.8` and `socketioxide` `0.19`.

## Declare the routes

Once. `route` serves REST and the socket (the `@SocketIOEnable()` of Nest); `http` serves REST only (an
authentication, the bytes of a file). A path is written as its channel writes it (`/items/:id`).

```rust
use axum::middleware::from_fn;
use axum_socketio_rest::{SocketRoutes, Verb};

// a group with its guard: the @UseGuards of a controller
let owned = SocketRoutes::new()
    .route(Verb::Get, "/owned", owned_list)
    .route(Verb::Get, "/owned/:id", owned_get)
    .route_layer(from_fn(owner_guard));

let routes = SocketRoutes::new()
    .route(Verb::Get, "/items/:id", get_item)
    .route(Verb::Post, "/items", create_item)
    .http(Verb::Post, "/auth/login", login)   // HTTP only
    .merge(owned);
```

A middleware given by `route_layer` covers the routes declared before it; a group joins the others by `merge`. The
guards run in the order of Nest: the layers of the application (the global ones), then the group's, then the route's.

## The bearer

The application implements `SocketIoBearer` — its access tokens checked, its refresh made — and the package does the
rest, the same way on REST and on the socket.

```rust
use axum_socketio_rest::{SocketIoBearer, bearer_guard, bearer_routes};

struct Tokens { /* the secrets of the application */ }

impl SocketIoBearer for Tokens {
    type User = AuthUser;   // put on the request (Extension<AuthUser>) and on the socket

    async fn verify(&self, access_token: &str) -> Option<AuthUser> { /* signature, expiry, account */ }
    async fn refresh(&self, refresh_token: &str) -> Option<String> { /* a new access token */ }
}

let tokens = Arc::new(Tokens { /* … */ });
let routes = SocketRoutes::new()
    .route(Verb::Get, "/items/:id", get_item)
    .route_layer(bearer_guard(tokens.clone()))   // the guard: 401 without a valid bearer
    .merge(bearer_routes(tokens.clone()))        // POST /auth/refresh, POST /auth/logout — public, HTTP only
    .http(Verb::Post, "/auth/login", login);     // after the guard: public; the login stays the application's
```

| | |
|---|---|
| `verify`, `refresh` | `async fn`, with or without `.await` inside: both are awaited; `None` is a refusal |
| `bearer_guard(tokens)` | the `Authorization: Bearer` of a request checked by `verify`, its identity put on it (`Extension<User>`); otherwise `401 { message: "Unauthorized", statusCode: 401 }`; it covers the routes declared before its `route_layer` |
| a route declared after the guard | public: the guard does not run — the `@SocketIOBearerPublic()` of Nest |
| `POST /auth/refresh` | reads the httpOnly cookie `refreshToken`, answers `{ token }` made by `refresh`; without the cookie `401 no_refresh`, refused `401 invalid_refresh` |
| `POST /auth/logout` | clears the cookie, answers `{ ok: true }` |
| `refresh_cookie(refresh_token, expires_at)` | the `Set-Cookie` the login sets: httpOnly, `SameSite=None`, `Secure`, on `/`, expiring with the token |

On the socket, the `bearer` of the options (`SocketBearer::new(tokens)`) checks the token of the handshake
(`admit`, awaited in the connect middleware of the gateway), presents it as `Authorization: Bearer` on each message, and adopts
the refreshed one a message carries in `__bearerToken` when `verify` accepts it — a long-lived socket follows the
refresh without reconnecting. A refused one leaves the current token in place.

## Serve them

The router of the routes is nested under the prefix and served as usual; the bridge is given the router the
application serves; the gateway admits a socket by `admit` and calls `serve` at its connection.

```rust
use axum_socketio_rest::{RestSocketBridge, SocketBearer, SocketIoRestOptions};
use socketioxide::handler::ConnectHandler;

let (api, channels) = routes.into_parts();
let router: Router = Router::new().nest("/api", api).with_state(state);
let bridge = RestSocketBridge::new(router.clone(), channels, SocketIoRestOptions {
    prefix: "/api".to_string(),
    bearer: Some(SocketBearer::new(tokens)),
    ..Default::default()
});

let (layer, io) = SocketIo::new_layer();
let gateway = bridge.clone();
let admission = bridge.clone();
io.ns(
    "/app",
    (move |socket: SocketRef| {
        let gateway = gateway.clone();
        async move { gateway.serve(&socket) }
    })
    .with(move |socket: SocketRef, TryData(auth): TryData<Value>| {
        let admission = admission.clone();
        async move {
            match admission.admit(&socket, &auth.unwrap_or(Value::Null)).await {
                true => Ok(()),
                false => Err(Refused),   // socket.io answers connect_error
            }
        }
    }),
);
axum::serve(listener, router.layer(layer)).await?;
```

| Option | |
|---|---|
| `prefix` | the prefix the REST routes are served under: the path of the request carries it, the channel does not |
| `bearer` | `SocketBearer::new(tokens)`: the token of the socket checked, presented, refreshed; without it `admit` refuses every socket |
| `headers_of(socket)` | other headers of the request made of a message — read by the middlewares as on REST; the `authorization` of the bearer wins |
| `error_of(answer, channel)` | the answer of a failure (a status of 400 or more) — by default the answer of the application, as REST gives it |

## The protocol

| | |
|---|---|
| Channel | `<verb>:<path>`: the HTTP method in lowercase, the REST path template without its prefix — `get:/items/:id` |
| Handshake | `auth: { token }` — the access token, checked by `admit` |
| Message | an object: the path parameters (`id`) and the rest — the query of a `GET`, the body (JSON) otherwise; `__bearerToken` (a refreshed access token) is adopted and taken out |
| Answer | the ack, as an HTTP response: `{ "statusCode": 200, "headers": {}, "body": … }`; the headers a route writes are in `headers` (their names in lowercase), `body` is absent when the response has none |

Two routes on the same channel: the application does not start. A channel nobody declared has no listener —
answering it is the gateway's business (`on_fallback`).

## Related packages

| Package | |
|---|---|
| [`@blackcube/nestjs-socketio-rest`](https://www.npmjs.com/package/@blackcube/nestjs-socketio-rest) ([GitHub](https://github.com/blackcubeio/nestjs-socketio-rest)) | the same bridge for NestJS: same channels, same messages, same answers |
| [`@blackcube/aurelia-api`](https://www.npmjs.com/package/@blackcube/aurelia-api) ([GitHub](https://github.com/blackcubeio/aurelia-api)) | the Aurelia 2 client: its Socket.io transport sends `<verb>:<path>` and reads the ack as an HTTP response; `AuthReconnectCodec` refreshes the token and carries it in `__bearerToken` |

## Scripts

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test        # a real axum application, a real Socket.IO client and a real HTTP client
```

## License

BSD-3-Clause — see [LICENSE.md](https://github.com/blackcubeio/axum-socketio-rest/blob/main/LICENSE.md).
