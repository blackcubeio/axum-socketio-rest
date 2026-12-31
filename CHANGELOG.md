# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [1.0.1] - 2026-12-31

- README: it opens on what the bridge is for, and states the two modes of a route — the REST request and its
  Socket.IO channel, the path template (`get:/items/:id`) with the path parameters and the query in the message — and
  what a call of `@blackcube/aurelia-api` becomes on each transport.

## [1.0.0] - 2026-12-17

Initial release, published as `axum-socketio-rest`.

- The REST routes declared by `SocketRoutes::route` served on their Socket.IO channel `verb:/path` through the same
  axum `Router`, the answer in the ack as `{ statusCode, headers, body }`.
- The bearer, the same way on REST and on the socket: the application implements `SocketIoBearer` (`verify`,
  `refresh`, both `async`, awaited); `bearer_guard`, `bearer_routes` (`POST /auth/refresh`, `POST /auth/logout`) and
  `refresh_cookie` on REST, a route declared after the guard public; `SocketBearer` and `RestSocketBridge::admit`
  (`async`) on the socket — the token of the handshake checked, presented on each message, a refreshed one
  (`__bearerToken`) adopted before the message is served.
- The rest of a message is the query of a `GET`, the JSON body of every other verb (`DELETE` included), as in REST.
- Documentation: `docs/` for developers, `llm-doc/` for LLMs, shipped in the crate.
- `rust-version = "1.94"`, the one socketioxide 0.19 requires.
