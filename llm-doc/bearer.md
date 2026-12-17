# axum-socketio-rest — The bearer

Files: `src/bearer.rs`, `src/bridge.rs:59-142`.

## Contract

```rust
pub trait SocketIoBearer: Send + Sync + 'static {
    type User: Clone + Send + Sync + 'static;
    fn verify(&self, access_token: &str) -> impl Future<Output = Option<Self::User>> + Send;   // signature, expiry, account → identity, or None
    fn refresh(&self, refresh_token: &str) -> impl Future<Output = Option<String>> + Send;    // refresh token → new access token, or None
}
```

`src/bearer.rs:34-44`. Implemented `async fn verify` / `async fn refresh`, given as `Arc<B>` to `bearer_guard`,
`bearer_routes` and `SocketBearer::new`.

| Situation | Behaviour |
|---|---|
| `bearer: Some(SocketBearer::new(tokens))` in the options | bearer on, on the socket |
| `bearer: None` | every socket refused by `admit`; error log `<id> : refused — admit without a bearer in the options` (`src/bridge.rs:70-73`) |
| `verify` / `refresh` with or without `.await` inside | awaited (`src/bearer.rs:141`, `:156`, `:65`) — measured: the test bearer yields to the runtime before each answer |
| `verify` / `refresh` answer `None` | refusal |
| empty token | never given to `verify` / `refresh` (`:138`, `:181`, `src/bridge.rs:67`, `:113`) |

## `bearer_guard`

`src/bearer.rs:87-101`, the middleware `guard` (`:132-151`).

| Request | Result |
|---|---|
| route declared after the `route_layer(bearer_guard(…))` | the guard does not run, no `Extension<User>` |
| no `authorization`, not `Bearer `, empty, token refused | `401 { message: 'Unauthorized', statusCode: 401 }` (`:195-201`) |
| `Bearer <token>` accepted by `verify` | `Extension<User>` on the request, passes |

Works on HTTP and on a socket message (the request made of a message carries `authorization`). By `route_layer` it
covers the routes declared before it in its group and runs before the `route_layer` of the groups merged in it, which
can read `Extension<User>`. By `Router::layer` it covers every route, the refresh and the login included.

Measured (test, `bearer_guard` by `route_layer`): `GET /api/health` declared after it → `200` without a token,
`user: null`, on HTTP and on the socket.

## `bearer_routes`

`src/bearer.rs:109-119`, under the prefix the router is nested at. Declared by `http`: HTTP only.

| Route | Answer (measured) |
|---|---|
| `POST /auth/refresh`, no `refreshToken` in `Cookie`, or the first one empty | `401 { message: 'no_refresh', error: 'Unauthorized', statusCode: 401 }` |
| `POST /auth/refresh`, `refresh()` answers `None` | `401 { message: 'invalid_refresh', error: 'Unauthorized', statusCode: 401 }` |
| `POST /auth/refresh`, accepted | `200 { token }` |
| `POST /auth/logout` | `200 { ok: true }`, `Set-Cookie` starting with `refreshToken=;`, carrying `Max-Age=0`, `HttpOnly`, `Secure`, `SameSite=None`, `Path=/` (`logout`, `src/bearer.rs:165-169`: `Cookie::make_removal`) |

The `Cookie` header is parsed by the crate (`src/bearer.rs:172-182`, `cookie::Cookie::split_parse`); the first
`refreshToken` only.

## Cookie

`refresh_cookie(refresh_token, expires_at: i64)` (`src/bearer.rs:124-128`), `expires_at` in seconds since the epoch:
`refreshToken=<token>; HttpOnly; SameSite=None; Secure; Path=/; Expires=<expires_at>` — measured for `1_800_000_000`:
`Expires=Fri, 15 Jan 2027 08:00:00 GMT`. The application sets it at its login (`header::SET_COOKIE`). Attributes are
fixed (`refresh_cookie_of`, `:185-192`).

## The socket

| Step | Code | Behaviour |
|---|---|---|
| `admit(&socket, &auth).await` in the connect middleware | `src/bridge.rs:63-76` | `auth.token` (non-empty string, else `false` without asking `verify`); no bearer → error log, `false`; `verify` refuses → `false`; accepted → `socket.extensions` gets the identity and the token (`SocketToken`, `src/bearer.rs:60-76`), `true` |
| each message | `src/bridge.rs:183-192` | `authorization: Bearer <token of the socket>`, replacing one from `headers_of` |
| a message with `__bearerToken: <string, not empty>` | `:112-122` | `verify` it — awaited — before serving; accepted → new token and identity, this message included; refused → warning `<channel> : __bearerToken refused on <id> — current token kept`, old token stays |
| no bearer | `:114` | `__bearerToken` ignored, still removed from the message |

Without `admit` the socket has no token: its messages carry only the `authorization` of `headers_of`, if any.

Measured (test, 2026-12-17, asynchronous bearer): handshake `secret` → `account-1`; `forged`, `''`, no `token` →
refused; `headers_of` giving `Bearer forged` does not change the identity; `__bearerToken: 'fresh-secret'` →
`account-2` on that message and the next; `__bearerToken: 'forged'` → `200`, still `account-1`.
