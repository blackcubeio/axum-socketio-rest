# axum-socketio-rest — Protocol

## Socket

| Element | Form |
|---|---|
| Handshake | `auth: { token: <access token> }`; refused by the connect middleware → client `connect_error`, `message` = the `Display` of the middleware's error (socketioxide `ns.rs:147-156`) |
| Channel | `<verb>:<path>`, verb lowercase, path template without prefix: `get:/items/:id`, `post:/items`, `delete:/items/:id` |
| Message | one object: path parameters + rest (query of GET, body otherwise, DELETE included); optional `__bearerToken` |
| Ack | one argument: `{ statusCode, headers, body }`; never an error argument |

Measured:

```
emit('get:/items', { page: '2' })        → { statusCode: 200, headers: { 'x-total-count': '2' }, body: { query: { page: '2' } } }
emit('post:/items', { name: 'x' })       → { statusCode: 201, headers: {}, body: { name: 'x' } }
emit('post:/items', { name: 'x', bogus: 1 }) with Json<T> deny_unknown_fields → the status REST gives (≥ 400)
emit('delete:/items/:id', { id: 'a' })   → statusCode 204
emit('get:/hidden')                      → no ack (route declared by http)
emit('post:/auth/refresh')               → no ack (HTTP only)
```

Header names are lowercase (`http::HeaderName`); NestJS keeps the case the route wrote (`X-Total-Count`).

## HTTP

| Request | Answer |
|---|---|
| any guarded route, `Authorization: Bearer <token>` | the route, or `401 { message: 'Unauthorized', statusCode: 401 }` |
| `POST <prefix>/auth/refresh`, `Cookie: refreshToken=<…>` | `200 { token }` / `401 no_refresh` / `401 invalid_refresh` |
| `POST <prefix>/auth/logout` | `200 { ok: true }` + clearing `Set-Cookie` |
| login of the application | its route; sets `refresh_cookie(…)`, answers the access token |

## Client: `@blackcube/aurelia-api`

Use its codecs; do not write the token handling in the application.

| Client (`~/Dev/blackcube/aurelia/api/src`) | Server |
|---|---|
| socket.io-client option `auth: (cb) => cb({ token })`, called at each handshake (`services/socketio-manager-service.ts:25`) | `admit` |
| `AuthCodec`, the application's (the package has none), puts `Authorization: Bearer` on the context | `bearer_guard` on HTTP; on the socket the token of the socket wins |
| `api.refreshToken()`: `POST auth.refreshUrl`, reads `body.token` (`services/api-service.ts:152-176`); the HTTP transport sends cookies (`credentials: 'include'`, `services/http-service.ts:28`) | `POST /auth/refresh` |
| `AuthReconnectCodec`, after `AuthCodec`: token within `margin` (60 000 ms) of its `exp` → refresh, new bearer on the header and in `socketExtra.__bearerToken` (`codecs/auth-reconnect-codec.ts:57-100`) | adoption of `__bearerToken` |
| `socketExtra` merged into the socket message, ignored by HTTP (`services/socketio-service.ts:51-65`) | `__bearerToken` read then removed |
| refresh refused → `logout` callback of `AuthReconnectCodec`, request rejected | `401 no_refresh` / `invalid_refresh` |
| `ClearCacheCodec.codec` on the logout request: `ApiService.clearCache()` on its answer, success or refusal (`codecs/clear-cache-codec.ts`) | `POST /auth/logout` |

Response headers the client reads: `Vary` (cache key; the application sets it, never the bridge) and `X-Pagination-*`.
Cross-origin, list them in the exposed headers of the HTTP CORS (`expose_headers` of the `CorsLayer`); on the socket the
ack carries the headers the route set.

The literal `__bearerToken` is shared by convention (`BEARER_FIELD` there, `SOCKET_BEARER_FIELD` here).
