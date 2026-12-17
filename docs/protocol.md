# The protocol

What a client sends and receives — the same as `@blackcube/nestjs-socketio-rest`. `@blackcube/aurelia-api` speaks it;
any Socket.IO or HTTP client can.

## Socket

| | |
|---|---|
| Handshake | `auth: { token }` — the access token; refused: `connect_error`, its `message` the text (`Display`) of the error the connect middleware returns (`'Unauthorized'`) |
| Channel | `<verb>:<path>`: the HTTP method in lowercase, the REST path template without its prefix — `get:/items/:id` |
| Message | an object: the path parameters (`id`), and the rest — the query of a `GET`, the body otherwise |
| `__bearerToken` | optional, in the message: a freshly refreshed access token, adopted by the socket |
| Answer | the ack: `{ "statusCode": 200, "headers": {}, "body": … }` |

```typescript
socket.emitWithAck('post:/items', { name: 'x' });
// { statusCode: 201, headers: {}, body: { name: 'x' } }

socket.emitWithAck('get:/items', { page: '2' });
// { statusCode: 200, headers: { 'x-total-count': '2' }, body: … }
```

The names of the headers are in lowercase (those of the `http` crate). A failure is an answer too:
`{ statusCode: 404, headers: { 'content-type': 'application/json' }, body: { … } }`. The ack never carries an error
argument.

## HTTP

| Request | Answer |
|---|---|
| a route under `bearer_guard`, `Authorization: Bearer <token>` | the route; `401 { message: 'Unauthorized', statusCode: 401 }` without a valid token |
| `POST <prefix>/auth/refresh`, cookie `refreshToken` | `200 { token }`; `401` `no_refresh` or `invalid_refresh` |
| `POST <prefix>/auth/logout` | `200 { ok: true }`, the cookie cleared |
| the login of the application | sets the cookie `refreshToken` (httpOnly) and answers the access token |

The requests that carry the cookie are sent with the credentials of the browser (`fetch(…, { credentials: 'include' })`).

## With `@blackcube/aurelia-api`

| Client | Server |
|---|---|
| socket options `auth: (cb) => cb({ token })`, called at each handshake | `admit` |
| `AuthCodec`, written by the application (the package has none), puts `Authorization: Bearer` on the context | `bearer_guard`, on HTTP; on the socket the token of the socket |
| `auth.refreshUrl` → `api.refreshToken()`: `POST`, the HTTP transport sends the cookie, reads `body.token` | `POST /auth/refresh` |
| `AuthReconnectCodec` refreshes a token close to its expiry and puts the new one in `socketExtra.__bearerToken` | the adoption of `__bearerToken` |
| `AuthReconnectCodec` on a refused refresh: calls `logout` when given, rejects the request | `401 no_refresh` / `invalid_refresh` |
| `ClearCacheCodec.codec` on the logout request: the cache of the client emptied, success or refusal | `POST /auth/logout` |

The cache of the client reads the `Vary` of an answer, set by the application (never by the bridge), and its pagination
reads `X-Pagination-*`. A client on another origin sees them only when the HTTP CORS exposes them (`expose_headers` of
the `CorsLayer`); on the socket, the ack carries the headers the route set.

Both packages hold the literal `__bearerToken` by convention: `SOCKET_BEARER_FIELD` here.
