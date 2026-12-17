# Documentation — axum-socketio-rest

The REST routes of an axum application served on Socket.IO (socketioxide) by the same handlers, through the same
`Router`, and the access token of the application checked the same way on both. The port of
`@blackcube/nestjs-socketio-rest`: same channels, same messages, same answers.

## What this crate gives you

```
            HTTP                                   Socket.IO
  GET /api/items/a                      emit("get:/items/:id", { id: "a" }, ack)
  Authorization: Bearer …               handshake auth { token }
            │                                         │
            │                          RestSocketBridge (admit, serve)
            │                          the message made into a request
            ▼                                         ▼
  ┌─────────────────────────────────────────────────────────────┐
  │  the axum Router: its layers, route_layer — bearer_guard      │
  │  its extractors (Path, Query, Json, Extension…)              │
  │  get_item(…)                   ← one handler, written once   │
  └─────────────────────────────────────────────────────────────┘
            │                                         │
  200 { … }                             ack { statusCode: 200, headers: {}, body: { … } }
```

Two parts, usable together or apart:

- **The bridge** — `SocketRoutes::route` declares the routes; `RestSocketBridge::serve(&socket)` binds their channels
  on a socket. No route is written twice, no logic lives in the gateway.
- **The bearer** — the application implements `SocketIoBearer`, its tokens (`verify`, `refresh`). The crate brings the
  guard, the refresh and logout routes, the cookie, the admission of a socket and the adoption of a refreshed token.

## Contents

| File | Topic |
|---|---|
| [installation.md](installation.md) | Install, build the bridge, write the gateway |
| [routes.md](routes.md) | Which routes are served, how a message becomes a request, guards, extractors, errors |
| [bearer.md](bearer.md) | The token of the application, from the login to a long-lived socket |
| [protocol.md](protocol.md) | What travels between a client and the server, and the client side (`@blackcube/aurelia-api`) |

## When to use what

| You want to… | Use |
|---|---|
| Serve a REST route on the socket too | declare it by `SocketRoutes::route` |
| Keep a route HTTP only (a login, the bytes of a file) | declare it by `SocketRoutes::http` |
| Serve the channels on a namespace | `bridge.serve(&socket)` in the connect handler of your namespace |
| Check the access token on REST and on the socket | `route_layer(bearer_guard(tokens))` after the routes it guards |
| Keep a route open without a token (the login, a health check) | declare it after the `route_layer(bearer_guard(…))` |
| Refresh the access token from a cookie | `merge(bearer_routes(tokens))`: `POST /auth/refresh`, `POST /auth/logout` |
| Set the refresh cookie at the login | `refresh_cookie(refresh_token, expires_at)` in your login handler |
| Refuse a socket without a valid token | `bridge.admit(&socket, &auth).await` in the connect middleware of your namespace |
| Answer a failure in your own format | the `error_of` option |

## Conventions

- **One handler, two entry points.** The handler is the only implementation; the socket reaches it through the same
  `Router`, with the middlewares (the guards) and the extractors of REST.
- **The channel is the REST route.** `<verb>:<path>`, the verb in lowercase, the path template without the prefix:
  `get:/items/:id`.
- **The answer is an HTTP response.** `{ statusCode, headers, body }`, in the ack.
- **The refresh token never leaves its cookie.** Neither a body nor the socket carry it; the access token travels in
  `Authorization`, in the handshake and, right after a refresh, in `__bearerToken`.
