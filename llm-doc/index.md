# axum-socketio-rest — LLM index

**Role:** the REST routes of an axum application declared by `SocketRoutes::route` served on Socket.IO (socketioxide)
by the same handlers, through the same `Router` (middlewares, extractors), the answer in the ack as an HTTP response;
and the access token of the application (an implementation of `SocketIoBearer`: `verify`, `refresh`, async) checked
the same way on REST and on the socket, with the refresh and logout routes and the refresh cookie.

## Crate card

| | |
|---|---|
| Crate | `axum-socketio-rest` |
| Entry | the crate root only; 15 public items (`src/lib.rs:17-20`) |
| Routes | `SocketRoutes::new()`, `route`, `http`, `route_layer`, `merge`, `into_parts` (`src/routes.rs:104-168`); `Verb` |
| Bridge | `RestSocketBridge`: `new(router, channels, options)`, `admit(&socket, &auth).await -> bool`, `serve(&socket)`, `channels()` |
| Bearer | `bearer_guard(tokens)`, `bearer_routes(tokens)` (`POST /auth/refresh`, `POST /auth/logout`), `refresh_cookie(refresh_token, expires_at: i64)`, `SocketBearer::new(tokens)` |
| Constants | `SOCKET_BEARER_FIELD = "__bearerToken"`, `REFRESH_COOKIE = "refreshToken"` |
| Types | `SocketIoBearer` (trait, `type User`), `SocketIoRestOptions`, `SocketIoRestResponse`, `HeadersOf`, `ErrorOf`, `SocketChannels` |
| Not exported | `SocketToken` (the token of a socket, in `socket.extensions`), `SocketRoute`, the cookie readers |
| Requires | `axum` 0.8, `socketioxide` 0.19 with `extensions` (`Cargo.toml:15-24`); edition 2024 |
| NestJS counterpart | `@blackcube/nestjs-socketio-rest` (npm): same protocol, same answers |
| Client | `@blackcube/aurelia-api` (`AuthCodec`, `AuthReconnectCodec`) |
| License | BSD-3-Clause |

## Rules

- The routes are those `SocketRoutes::route` declared, given to `RestSocketBridge::new` by `into_parts` (`src/routes.rs:116-126`, `:165-167`). Two routes on one channel: the application does not start, `panic!` at `route` or `merge` (`:198-202`).
- Verbs carried: GET, POST, PUT, PATCH, DELETE (`src/routes.rs:15-21`); `http` routes are not served.
- The channel is `<verb>:<path>` without the prefix (`:171-184`); the path of the request carries `options.prefix` (`src/bridge.rs:171`). `prefix` must equal the path REST serves under (`nest`), or middlewares and `OriginalUri` read another path.
- Guards: the layers of the router given to `new` (global), then the outer group's `route_layer`, then the inner group's (`src/routes.rs:142-152`). The message goes through `router.clone().oneshot(request)` (`src/bridge.rs:124`): a layer added after `new(router.clone(), …)` does not run on the socket.
- Extractors run as on REST, on the request made of the message: a refusal gives the status REST gives.
- No exception filters in axum: a failure is the answer of the application, or `options.error_of` for a status ≥ 400 (`:133-137`); ≥ 500 logged (`:138-140`).
- Path parameter: string or number → its text, anything else → `''` (`:155-159`). The rest is the query for GET (`:257-271`), the JSON body otherwise, DELETE included (`:199-201`).
- `headers_of` names are lowercased (`:173-180`); the token of the socket replaces an `authorization` given there (`:183-192`).
- `__bearerToken` is always taken out of the message (`:112`); when valid it is adopted BEFORE the message is served — awaited (`:112-122`); refused, the current token stays.
- `verify` and `refresh` return `impl Future + Send`, written `async fn`: the crate awaits them (`src/bearer.rs:141`, `:156`, `:65`). `None` is a refusal. The empty token is never given to `verify` (`:138`, `src/bridge.rs:67`, `:113`).
- `admit` is `async`: the connect middleware of the namespace awaits it; the `Display` of its error is the `connect_error` message.
- No `bearer` in the options → every socket refused; `admit` logs an error and answers `false` (`src/bridge.rs:70-73`).
- A route declared after `route_layer(bearer_guard(…))` is public: the guard does not run, no `Extension<User>` — the `@SocketIOBearerPublic()` of Nest. `bearer_routes` merged after the guard are public.
- The refresh reads the FIRST `refreshToken` of the `Cookie` header; empty → `no_refresh` (`src/bearer.rs:172-182`).
- `bearer_routes` are declared by `http`: refresh and logout are HTTP only (`src/bearer.rs:114-118`).

## Parts

| File | Content | Read when |
|---|---|---|
| `routes.md` | Declaration, channels, the request made of a message, extractors, guards, answers and failures. | before declaring a route |
| `bearer.md` | `SocketIoBearer`, the guard and public routes, refresh and logout (status and bodies), the cookie, `admit`, the token of a socket, the adoption. | before wiring the authentication |
| `protocol.md` | Handshake, channel, message, ack, HTTP routes, the `@blackcube/aurelia-api` side. | before writing a client |
| `integration.md` | Installation, router, bridge, gateway, what the application provides, tests. | before plugging the crate in |
| `extension.md` | Options, overridable points, what does not extend. | before extending |
