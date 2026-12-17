# axum-socketio-rest — Integration

## Split

- Crate: the routes declaration, the bridge, the guard, the refresh/logout routes, the cookie. No configuration file,
  no environment variable.
- Application: declares its routes (`route`, `http`); builds the bridge with the router it serves; writes one
  namespace (connect middleware with `admit`, connect handler with `serve`); implements `SocketIoBearer` on its own
  token service; merges `bearer_routes` and places `bearer_guard`; writes its login and sets `refresh_cookie`.

## Installation

```toml
[dependencies]
axum-socketio-rest = "1.0"
axum = "0.8"
socketioxide = { version = "0.19", features = ["extensions"] }   # the gateway, if not there yet
```

## What the application provides

```rust
// routes
let tokens = Arc::new(Tokens::new(tokens_service));
let routes = SocketRoutes::new()
    .route(Verb::Get, "/items/:id", get_item)
    .route_layer(bearer_guard(tokens.clone()))
    .http(Verb::Post, "/auth/login", login)          // after the guard: public
    .merge(bearer_routes(tokens.clone()));

// tokens.rs
impl SocketIoBearer for Tokens {
    type User = UserIdentity;
    async fn verify(&self, access_token: &str) -> Option<UserIdentity> { /* .await or not */ }
    async fn refresh(&self, refresh_token: &str) -> Option<String> { /* .await or not */ }
}

// bridge
let (api, channels) = routes.into_parts();
let router: Router = Router::new().nest("/api", api).with_state(state);
let bridge = RestSocketBridge::new(router.clone(), channels, SocketIoRestOptions {
    prefix: "/api".to_string(),
    bearer: Some(SocketBearer::new(tokens)),
    ..Default::default()
});

// gateway
io.ns("/app", (move |socket: SocketRef| { /* gateway.serve(&socket) */ })
    .with(move |socket: SocketRef, TryData(auth): TryData<Value>| async move {
        match admission.admit(&socket, &auth.unwrap_or(Value::Null)).await {
            true => Ok(()),
            false => Err(Refused),
        }
    }));
axum::serve(listener, router.layer(layer)).await?;
```

| Element | Note |
|---|---|
| `prefix` | the path the routes are nested at; the request made of a message carries it |
| the router given to `new` | the one the application serves, its state given; a layer added after the clone runs on REST only |
| the login route | `http` (HTTP only), declared after the `route_layer(bearer_guard(…))`: public |
| the guard | `route_layer(bearer_guard(…))` after the routes it guards, or `Router::layer` (every route, the refresh and the login included) |
| `bearer_routes` | merged under the prefix, after the guard |
| CORS | the HTTP CORS must allow credentials for the cookie (`allow_credentials(true)`, an explicit origin), and expose the headers the client reads: `X-Pagination-*`, `Vary` |

## Build

| Script (`README.md`) | Does |
|---|---|
| `cargo fmt --check` | format, `rustfmt.toml` |
| `cargo clippy --all-targets -- -D warnings` | lints; `bool_comparison` allowed (`Cargo.toml`, `[lints.clippy]`: `x == false`) |
| `cargo test` | the integration tests |

## Tests

- `tests/bridge.rs`: a real axum application nested under `/api`, `bearer_guard` by `route_layer`, the guards of the
  groups, a namespace admitting by `admit`, a real Socket.IO client (`rust_socketio`) and `reqwest`. No mock. On
  2026-12-17: 25 passed.
- The test bearer is asynchronous (`Tokens`: each answer yields to the runtime before it comes); it accepts the empty
  token: the tests prove the crate never presents it.
- The client side: `@blackcube/aurelia-api` runs its own tests, in Chromium, against an application on this package
  (`test/server-rust/src/main.rs` there), on both transports.
