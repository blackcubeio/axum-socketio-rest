# axum-socketio-rest — Routes on the socket

File: `src/bridge.rs`. Values marked "measured" were read in `tests/bridge.rs` on 2026-12-17.

## Declaration

| Step | Where |
|---|---|
| the routes of `route`, given to `new` by `into_parts` | `src/routes.rs:116-126`, `:165-167` |
| a route of `http` is not served | `src/routes.rs:129-137` |
| verb from `Verb`: GET, POST, PUT, PATCH, DELETE; any other method: no route | `src/routes.rs:15-21` |
| one route per declared path; `/` trimmed, one ahead | `src/routes.rs:171-184` |
| status: the one the handler answers | — |
| duplicates → `panic!("RestSocketBridge: channels declared twice: <channel>")` | `src/routes.rs:198-202` |
| log: `<n> channels served: <channels>` | `:38-46` |

`bridge.channels()` lists them, in the order of their declaration.

## `serve(&socket)`

One `socket.on(channel, …)` per route (`:79-101`): a channel nobody declared has no listener (`on_fallback` of the
namespace). Without an ack the answer is computed and dropped (socketioxide `AckSender::send` without an ack id).

## The request made of a message

`http::Request`, built by `request_of` (`:147-204`):

| Field | Value |
|---|---|
| method | the verb in uppercase |
| path | `options.prefix` + the path, `:name` replaced by `encode_component(param)` — `encodeURIComponent` (`:274-285`) |
| params | each `:name` of the path taken out of the message; string or number → string, anything else → `''` |
| query | the rest of the message for GET and DELETE — string as is, number/boolean/list/object as JSON, `null` left out (`:257-271`) |
| body | the rest of the message for POST, PUT, PATCH, as JSON, `content-type: application/json` |
| headers | `options.headers_of(socket)` with lowercased names, then `authorization: Bearer <token of the socket>` when the socket has one |
| extensions | free; `bearer_guard` puts the identity there (`Extension<User>`) |

`__bearerToken` is deleted before (`:112`). A message that is not an object is `{}` (`:89-92`).

## Arguments a route can read

The extractors of axum, on the request above:

| Extractor | Value |
|---|---|
| `Path<T>` | the parameters of the path |
| `Query<T>`, `Json<T>` | the query, the body |
| `HeaderMap` | the headers above |
| `OriginalUri` | the path with the prefix (measured: `/api/items/a`) |
| `Extension<User>` | the identity `bearer_guard` put on the request |
| `State<S>` | the state of the router |
| anything else (`ConnectInfo`, `Multipart`…) | what the request above does not carry |

## Enhancers

| Enhancer | On the socket |
|---|---|
| layers of the router given to `new` (`Router::layer`) | run first (`:124`) |
| `route_layer` of the outer group, then of the inner group | run next — measured: `get:/owned/:id` `{ id: 'admin' }` → trail `["owner:account-1", "admin"]` |
| a guard answering `403` | its answer — measured: `{ statusCode: 403, message: 'Forbidden resource' }` |
| extractors | run — measured: `Json<ItemCreation>` with `deny_unknown_fields` refuses `{ name, bogus }` and `{}` with the status REST gives |
| a route declared after `route_layer(bearer_guard(…))` | the guard does not run — measured: `get:/health` → `{ ok: true, user: null }` |
| a layer added to the router after `new(router.clone(), …)` | not run |

## Answers

`SocketIoRestResponse` (`src/options.rs:21-28`): `{ statusCode, headers, body }`, built by `answer_of` (`:210-243`).

| Outcome | Ack (measured) |
|---|---|
| the handler answers | `{ statusCode, headers, body }` — headers lowercased, without `content-length` nor `content-type`; e.g. `headers: { 'x-total-count': '2' }` |
| the handler answers no body (`StatusCode::NO_CONTENT`) | `{ statusCode: 204, headers: {} }` — no `body` key |
| a status ≥ 400 | `{ statusCode, headers: { 'content-type': 'application/json' }, body }` — e.g. `{ statusCode: 404, message: 'Unknown item.' }` |
| guard `403` | `403`, its body `{ statusCode: 403, message: 'Forbidden resource' }` |
| the request cannot be built | `500`, body `{ statusCode: 500, message: 'Internal server error' }` (`:246-253`) |
| `options.error_of` given | its return replaces every answer of status ≥ 400 (`:133-137`) |

A status ≥ 500 is logged (`:138-140`).
