# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

## [1.0.0] - 2026-12-16

Initial release, published as `axum-socketio-rest`.

- The REST routes declared by `SocketRoutes::route` served on their Socket.IO channel `verb:/path` through the same
  axum `Router`, the answer in the ack as `{ statusCode, headers, body }`.
- The bearer, the same way on REST and on the socket: the application implements `SocketIoBearer` (`verify`,
  `refresh`); `bearer_guard`, `bearer_routes` (`POST /auth/refresh`, `POST /auth/logout`) and `refresh_cookie` on REST;
  `SocketBearer` and `RestSocketBridge::admit` on the socket — the token of the handshake checked, presented on each
  message, a refreshed one (`__bearerToken`) adopted.
