# Installation

## Cargo

```toml
[dependencies]
axum-socketio-rest = "1.0"
```

It works with `axum` `0.8` and `socketioxide` `0.19`, as any socketioxide gateway.

## Build the bridge

Once, with the router the application serves: the routes nested under the prefix, the state given.

```rust
use axum_socketio_rest::{RestSocketBridge, SocketBearer, SocketIoRestOptions};

let (api, channels) = routes.into_parts();
let router: Router = Router::new().nest("/api", api).with_state(state);
let bridge = RestSocketBridge::new(router.clone(), channels, SocketIoRestOptions {
    prefix: "/api".to_string(),
    bearer: Some(SocketBearer::new(tokens.clone())),
    ..Default::default()
});
```

| Option | |
|---|---|
| `bearer` | `SocketBearer::new(tokens)`: the token of the socket checked, presented, refreshed — without it `admit` refuses every socket |
| `prefix` | the prefix the REST routes are served under (the path of `nest`): the request made of a message carries it in its path, the channel does not |
| `headers_of(socket)` | headers given to every request made of a message, read by the guards as on REST — the `authorization` of the bearer wins over one given here |
| `error_of(answer, channel)` | the answer of a failure — by default the answer of the application, as REST gives it |

## Write the gateway

```rust
use socketioxide::SocketIo;
use socketioxide::extract::{SocketRef, TryData};
use socketioxide::handler::ConnectHandler;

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
                false => Err(Refused),   // its Display: the message of connect_error
            }
        }
    }),
);
axum::serve(listener, router.layer(layer)).await?;
```

The gateway keeps its namespace, its transports and its CORS. `admit` needs a `bearer` in the options
([bearer.md](bearer.md)); an application without one leaves the middleware out and admits its sockets as it wants.

## Declare the routes

```rust
use axum_socketio_rest::{SocketRoutes, Verb};

let routes = SocketRoutes::new()
    .route(Verb::Get, "/items/:id", get_item);
```

## Verifying the installation

At `RestSocketBridge::new` the bridge logs (`tracing`, info) the channels it serves:

```
1 channels served: get:/items/:id
```

Then, from a client:

```typescript
const socket = io('http://localhost:3000/app', { transports: ['websocket'], auth: { token } });
const answer = await socket.emitWithAck('get:/items/:id', { id: 'a' });
// { statusCode: 200, headers: {}, body: { … } }
```

The same body as `GET /api/items/a` confirms the wiring.
