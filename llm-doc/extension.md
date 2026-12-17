# axum-socketio-rest — Extension

## Extension points

| Where | Member | Use |
|---|---|---|
| options | `headers_of(socket)` | headers for every request made of a message (a tenant, a locale); `authorization` is overridden by the token of the socket |
| | `error_of(answer, channel)` | the answer of every failure (status ≥ 400), in place of the application's — the place of an exception filter on the socket |
| | `prefix` | the path the routes are nested at |
| declaration | `route`, `http` | which routes are served on the socket |
| guards | any middleware by `route_layer` after `bearer_guard` | reads `Extension<User>`, the identity `verify` returned; runs on HTTP and on the socket alike |
| extractors | any axum extractor | runs on the request made of the message, as on REST |
| the bearer | the implementation of `SocketIoBearer` | any token scheme: JWT, opaque tokens, a database lookup — `async fn`, with or without `.await` |
| public routes | the declaration order | a route declared after `route_layer(bearer_guard(…))` |
| cookie | `refresh_cookie()` | the login builds its own `Set-Cookie` from it |
| routes | `Router::nest` | `bearer_routes` (`/auth/refresh`, `/auth/logout`) can be nested under another path |

## Not extensible

| Element | Reason |
|---|---|
| `RestSocketBridge` internals | `answer`, `request_of`, `answer_of`, `query_of`, `encode_component` are private (`src/bridge.rs`) |
| `SocketToken`, `SocketRoute` | `pub(crate)`: the token of a socket and the routes are not reachable by the application |
| cookie name and attributes | `REFRESH_COOKIE` is a constant, the attributes are fixed (`src/bearer.rs:23`, `:185-192`) |
| refresh/logout bodies and statuses | fixed in `bearer_routes` |
| exception filters on the socket | axum has none; use `error_of` |
