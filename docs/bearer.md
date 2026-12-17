# The bearer

The application keeps its tokens: how an access token is signed and checked, how a refresh token is stored and
exchanged. It gives two functions to the crate, which applies them on REST and on the socket.

## The provider

```rust
use axum_socketio_rest::SocketIoBearer;

struct Tokens { /* the tokens service of the application */ }

impl SocketIoBearer for Tokens {
    type User = AuthUser;

    async fn verify(&self, access_token: &str) -> Option<AuthUser> {
        // the signature, the expiry, the account: the identity, or None
    }

    async fn refresh(&self, refresh_token: &str) -> Option<String> {
        // the refresh token checked: a new access token, or None
    }
}
```

- One implementation per application, given to `bearer_guard`, `bearer_routes` and `SocketBearer::new`.
- No `bearer` in the options: `admit` refuses every socket.
- Both functions are **awaited**: `verify` can read the account in a database. A check with nothing to wait for is an
  `async fn` without `.await`. `None` is a refusal.

## REST

```rust
use axum_socketio_rest::{bearer_guard, bearer_routes};

let tokens = Arc::new(Tokens { /* … */ });
let routes = SocketRoutes::new()
    .route(Verb::Get, "/items/:id", get_item)       // the identity verify returned: Extension<AuthUser>
    .route_layer(bearer_guard(tokens.clone()))
    .http(Verb::Post, "/auth/login", login)
    .merge(bearer_routes(tokens.clone()));
```

| | |
|---|---|
| `bearer_guard(tokens)` | reads `Authorization: Bearer <token>`, gives the token to `verify`; valid: `Extension<User>` is the identity; otherwise `401 { message: 'Unauthorized', statusCode: 401 }` |
| a route declared after the `route_layer` | public: the guard does not run, no `Extension<User>` |
| `POST /auth/refresh` | reads the cookie `refreshToken`, gives it to `refresh`: `200 { token }`; no cookie: `401 { message: 'no_refresh', error: 'Unauthorized', statusCode: 401 }`; refused: `401 … 'invalid_refresh'` |
| `POST /auth/logout` | clears the cookie, `200 { ok: true }` |

The two routes are under the prefix of the application (`/api/auth/refresh`); `bearer_routes` merged after the guard
are public. They are HTTP only. The cookie is read from the `Cookie` header. Only the first `refreshToken` of the header
is read.

The guard can also sit on the whole router, `Router::layer`: then every route is guarded, the refresh and the login
included.

## The login

The login stays the application's — its credentials, its accounts. Public, it sets the cookie:

```rust
use axum_socketio_rest::refresh_cookie;

async fn login(State(state): State<AppState>, Json(credentials): Json<Credentials>) -> Response {
    let signed = state.tokens_service.signin(&credentials).await;

    (
        [(header::SET_COOKIE, refresh_cookie(&signed.refresh_token, signed.refresh_expires_at))],
        Json(json!({ "token": signed.access_token })),
    )
        .into_response()
}
```

`refresh_cookie(refresh_token, expires_at)` — `expires_at` in seconds since the epoch:
`refreshToken=<token>; HttpOnly; SameSite=None; Secure; Path=/; Expires=<expires_at>`. `SameSite=None` and `Secure` let
a front served from another origin send it with its requests (`credentials: 'include'`).

## The socket

```
handshake  auth { token: A }         admit: verify(A) → valid: the socket presents A
message    get:/items/:id { id }     the request carries Authorization: Bearer A
           … A expires, the client refreshes, gets B …
message    get:/items/:id { id, __bearerToken: B }
                                      verify(B) → valid: the socket presents B, from this message on
message    get:/items/:id { id }     Authorization: Bearer B
```

- `admit(&socket, &auth)` resolves `true` or `false`: it reads `auth.token`; valid, the socket keeps the token and
  `socket.extensions` holds the identity; absent, empty or not valid, `false`.
- On every message the token of the socket becomes `Authorization: Bearer <token>`, over an `authorization` given by
  `headers_of`. The guards — `bearer_guard` first — read it as on REST; a route declared after the guard passes on the
  socket too.
- A message that carries `__bearerToken` has it checked **before** being served. Valid, it is the token of the socket
  from this message on; not valid, the current token stays and a warning is logged.

A long-lived socket follows the refresh without reconnecting.
