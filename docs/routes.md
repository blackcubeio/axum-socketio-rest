# Routes on the socket

## Which routes are served

A route is served on the socket when it is declared by `SocketRoutes::route`. The bridge takes them from the routes
given to `RestSocketBridge::new` (`into_parts`).

| Declared on REST | On the socket |
|---|---|
| `route(Verb::Get \| Post \| Put \| Patch \| Delete, …)` | one channel per path |
| `HEAD`, `OPTIONS`, any other method | not served: `Verb` does not carry them |
| the same handler declared on two paths (`/cats`, `/dogs`) | one channel per path: `get:/cats`, `get:/dogs` |
| a route declared by `http` | not served: no listener, a message gets no ack |

Two routes on the same channel: the application does not start
(`RestSocketBridge: channels declared twice: get:/same`).

## From a message to a request

A message is an object. The bridge makes of it the request the REST route would have received:

| Request | Made of |
|---|---|
| params | the fields named by the path (`:id`); a string or a number, as a string; anything else, `''` |
| path | `prefix` + the path, its parameters URI-encoded: `/api/items/a` |
| query | the other fields, for `GET`, as a query string: a text as it is, a number, a boolean, a list, an object as its JSON; `null` left out |
| body | the other fields, for `POST`, `PUT`, `PATCH`, `DELETE` |
| headers | `headers_of(socket)`, names in lowercase, then `authorization: Bearer <token of the socket>` |
| method | the verb in uppercase |

`__bearerToken` is taken out before: it reaches neither the query nor the body.

The extractors a route reads: `Path`, `Query`, `Json`, `HeaderMap`, `OriginalUri`, `Extension` (the identity of the
bearer guard) — they receive the request above. A route that reads anything else — an uploaded file, the address of
the peer — is not one to serve on the socket.

## Guards

The guards are the middlewares of the router, and run as on REST and in the order of REST:

1. the global ones — the layers of the router given to the bridge;
2. the controller's — the `route_layer` of a group;
3. the method's — the `route_layer` of a group merged in it.

A `route_layer` covers the routes declared before it; a group joins the others by `merge`. A guard that answers (a
403) gives its own answer.

## Extractors

They run as on REST: the message goes through the same `Router`. An extractor that refuses gives the status REST gives:

```rust
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemCreation { name: String }

async fn create_item(Json(creation): Json<ItemCreation>) -> Response { /* … */ }
```

`{ name: 'x', bogus: 1 }` and `{}` give the same status as `POST /api/items` with the same body.

## Answers

| Route | Ack |
|---|---|
| returns a body | `{ statusCode, headers, body }`: the status of the response; the headers it carries, their names in lowercase |
| returns nothing | the same, without `body`: `{ statusCode: 204, headers: {} }` |
| returns a failure | its status and its body: `{ statusCode: 404, headers: { 'content-type': 'application/json' }, body: { statusCode: 404, message: 'Unknown item.' } }` |
| the request cannot be built | 500, `{ statusCode: 500, message: 'Internal server error' }`, logged |

A status of 500 or more is logged. The `error_of` option is the place to shape a failure:

```rust
SocketIoRestOptions {
    error_of: Some(Arc::new(|_answer: SocketIoRestResponse, channel: &str| SocketIoRestResponse {
        status_code: 418,
        headers: Default::default(),
        body: Some(json!({ "channel": channel })),
    })),
    ..options
}
```

A message sent without an ack is served all the same; its answer is dropped.

## The listeners of the socket

The channels are bound with `socket.on`, one listener per channel: a channel nobody declared has no listener —
answering it is the business of the namespace (`on_fallback`).
