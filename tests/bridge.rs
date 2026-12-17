//! THE BRIDGE IN A REAL APPLICATION — axum with the bearer guard and the guards of its route groups, socketioxide with a
//! gateway that admits by the bearer and calls `serve`, a real Socket.IO client and a real HTTP client: no mock. The
//! port of `rest-socket.bridge.spec.ts`, case by case, and the bearer on both sides.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{OriginalUri, Path, Query, Request};
use axum::http::StatusCode;
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json, Router};
use axum_socketio_rest::{
    RestSocketBridge, SOCKET_BEARER_FIELD, SocketBearer, SocketIoBearer, SocketIoRestOptions, SocketIoRestResponse,
    SocketRoutes, Verb, bearer_guard, bearer_routes, refresh_cookie,
};
use futures_util::FutureExt;
use rust_socketio::asynchronous::{Client, ClientBuilder};
use rust_socketio::{Event, Payload, TransportType};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use socketioxide::SocketIo;
use socketioxide::extract::{SocketRef, TryData};
use socketioxide::handler::ConnectHandler;
use tokio::sync::oneshot;
use tower::ServiceExt;

/// The access token of `account-1`.
const TOKEN: &str = "secret";

/// The access token of `account-2` — the one the refresh makes.
const FRESH: &str = "fresh-secret";

/// The refresh token the cookie carries.
const REFRESH: &str = "refresh-secret";

/// The account a valid token carries — put on the request by the bearer guard.
#[derive(Clone)]
struct Account(String);

/// The access tokens of the test application: two valid ones, one refresh — and the empty token, accepted to prove the
/// package never presents it. Asynchronous, as an application reading its accounts in a database: each answer yields
/// to the runtime before it comes.
struct Tokens;

impl SocketIoBearer for Tokens {
    type User = Account;

    async fn verify(&self, access_token: &str) -> Option<Account> {
        tokio::task::yield_now().await;
        match access_token {
            TOKEN => Some(Account("account-1".to_string())),
            FRESH => Some(Account("account-2".to_string())),
            "" => Some(Account("empty".to_string())),
            _ => None,
        }
    }

    async fn refresh(&self, refresh_token: &str) -> Option<String> {
        tokio::task::yield_now().await;
        match refresh_token {
            REFRESH => Some(FRESH.to_string()),
            _ => None,
        }
    }
}

/// The guards a request went through, in their order — what the guards of a route prove.
#[derive(Clone, Default)]
struct Trail(Vec<String>);

/// The refusal of the handshake: socket.io gives it to the client as `connect_error`.
#[derive(Debug)]
struct Refused;

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Unauthorized")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemCreation {
    name: String,
}

/// The guard of a group (the controller of Nest): it reads the account the bearer guard attached — it runs after it.
async fn owner_guard(mut request: Request, next: Next) -> Response {
    let account = request
        .extensions()
        .get::<Account>()
        .map(|account| account.0.clone())
        .unwrap_or_else(|| "nobody".to_string());
    request.extensions_mut().insert(Trail(vec![format!("owner:{account}")]));
    next.run(request).await
}

/// The guard of one route: it refuses with the 403 of Nest every id but `admin`.
async fn admin_guard(Path(id): Path<String>, mut request: Request, next: Next) -> Response {
    if let Some(trail) = request.extensions_mut().get_mut::<Trail>() {
        trail.0.push("admin".to_string());
    }
    if id != "admin" {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "statusCode": 403, "message": "Forbidden resource" })),
        )
            .into_response();
    }
    next.run(request).await
}

async fn list_items(Query(query): Query<Map<String, Value>>) -> Response {
    ([("X-Total-Count", "2")], Json(json!({ "query": query }))).into_response()
}

async fn get_item(
    Path(id): Path<String>,
    OriginalUri(uri): OriginalUri,
    Extension(account): Extension<Account>,
) -> Response {
    if id != "a" {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "statusCode": 404, "message": "Unknown item." })),
        )
            .into_response();
    }
    Json(json!({ "id": id, "path": uri.path(), "user": { "id": account.0 } })).into_response()
}

async fn create_item(Json(creation): Json<ItemCreation>) -> Response {
    (StatusCode::CREATED, Json(creation)).into_response()
}

async fn delete_item() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn untag_item(
    Path(params): Path<Map<String, Value>>,
    Query(query): Query<Map<String, Value>>,
    Json(body): Json<Map<String, Value>>,
) -> Json<Value> {
    Json(json!({ "params": params, "body": body, "query": query }))
}

async fn list_kinds(OriginalUri(uri): OriginalUri) -> Json<Value> {
    Json(json!({ "path": uri.path() }))
}

async fn hidden() -> Json<Value> {
    Json(json!({ "hidden": true }))
}

async fn owned_list(Extension(trail): Extension<Trail>) -> Json<Value> {
    Json(json!({ "trail": trail.0 }))
}

async fn owned_get(Path(id): Path<String>, Extension(trail): Extension<Trail>) -> Json<Value> {
    Json(json!({ "id": id, "trail": trail.0 }))
}

/// A public route: the identity, when a guard put one on the request — none behind no guard.
async fn health(account: Option<Extension<Account>>) -> Json<Value> {
    let user = account.map(|Extension(account)| account.0);
    Json(json!({ "ok": true, "user": user }))
}

/// The routes of the application: a group per controller of the Nest test, the guards of the group and of the method,
/// all behind the bearer guard; the health, the refresh and the logout public — merged after the guard.
fn routes() -> SocketRoutes {
    let tokens = Arc::new(Tokens);
    let admin = SocketRoutes::new()
        .route(Verb::Get, "/owned/:id", owned_get)
        .route_layer(from_fn(admin_guard));
    let owned = SocketRoutes::new()
        .route(Verb::Get, "owned", owned_list)
        .merge(admin)
        .route_layer(from_fn(owner_guard));
    SocketRoutes::new()
        .route(Verb::Get, "/items", list_items)
        .route(Verb::Get, "/items/:id", get_item)
        .route(Verb::Post, "/items", create_item)
        .route(Verb::Delete, "/items/:id", delete_item)
        .route(Verb::Delete, "/items/:id/tags/:tag", untag_item)
        .route(Verb::Get, "/cats", list_kinds)
        .route(Verb::Get, "/dogs", list_kinds)
        .http(Verb::Get, "/hidden", hidden)
        .merge(owned)
        .route_layer(bearer_guard(tokens.clone()))
        .merge(SocketRoutes::new().route(Verb::Get, "/health", health))
        .merge(bearer_routes(tokens))
}

/// The options of the application: the prefix and its bearer.
fn options() -> SocketIoRestOptions {
    SocketIoRestOptions {
        prefix: "/api".to_string(),
        bearer: Some(SocketBearer::new(Arc::new(Tokens))),
        headers_of: None,
        error_of: None,
    }
}

/// The application started on a free port: the routes nested under `/api`, the gateway of `/test` admitting by the
/// bearer and serving the bridge. Its HTTP base, and its bridge.
async fn start(options: SocketIoRestOptions) -> (String, RestSocketBridge) {
    let (api, channels) = routes().into_parts();
    let router: Router = Router::new().nest("/api", api);
    let bridge = RestSocketBridge::new(router.clone(), channels, options);
    let (layer, io) = SocketIo::new_layer();
    let gateway = bridge.clone();
    let admission = bridge.clone();
    io.ns(
        "/test",
        (move |socket: SocketRef| {
            let gateway = gateway.clone();
            async move {
                gateway.serve(&socket);
            }
        })
        .with(move |socket: SocketRef, TryData(auth): TryData<Value>| {
            let admission = admission.clone();
            async move {
                match admission.admit(&socket, &auth.unwrap_or(Value::Null)).await {
                    true => Ok(()),
                    false => Err(Refused),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("port");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        axum::serve(listener, router.layer(layer)).await.expect("serve");
    });
    (format!("http://{address}"), bridge)
}

/// A client on `/test` with this handshake `auth` — `None` when its namespace has not said `connect` within a second.
async fn try_connect(base: &str, auth: Value) -> Option<Client> {
    let (connected, wait) = oneshot::channel::<()>();
    let connected = Arc::new(Mutex::new(Some(connected)));
    let client = ClientBuilder::new(base)
        .namespace("/test")
        .auth(auth)
        .transport_type(TransportType::Websocket)
        .reconnect(false)
        .on(Event::Connect, move |_, _| {
            let connected = connected.clone();
            async move {
                if let Some(connected) = connected.lock().expect("lock").take() {
                    let _ = connected.send(());
                }
            }
            .boxed()
        })
        .connect()
        .await
        .expect("connect");
    match tokio::time::timeout(Duration::from_secs(1), wait).await {
        Ok(Ok(())) => Some(client),
        _ => None,
    }
}

/// A client connected to `/test` with this token.
async fn connect(base: &str, token: &str) -> Client {
    try_connect(base, json!({ "token": token }))
        .await
        .expect("namespace connected")
}

/// A message on a channel and its ack — `None` when no ack comes within a second.
async fn ask(client: &Client, channel: &str, message: Value) -> Option<SocketIoRestResponse> {
    let (answered, wait) = oneshot::channel::<SocketIoRestResponse>();
    let answered = Arc::new(Mutex::new(Some(answered)));
    client
        .emit_with_ack(
            channel.to_string(),
            message,
            Duration::from_secs(1),
            move |payload, _| {
                let answered = answered.clone();
                async move {
                    // The ack of socket.io is the list of its arguments: the answer is the first one.
                    let arguments = match payload {
                        Payload::Text(values) => values.into_iter().next(),
                        _ => None,
                    };
                    let answer = match arguments {
                        Some(Value::Array(arguments)) => arguments.into_iter().next(),
                        _ => None,
                    }
                    .and_then(|value| serde_json::from_value::<SocketIoRestResponse>(value).ok());
                    if let Some(answer) = answer
                        && let Some(answered) = answered.lock().expect("lock").take()
                    {
                        let _ = answered.send(answer);
                    }
                }
                .boxed()
            },
        )
        .await
        .expect("emit");
    tokio::time::timeout(Duration::from_millis(1500), wait)
        .await
        .ok()
        .and_then(Result::ok)
}

/// The same message sent by REST: the status it gets.
async fn status_by_rest(base: &str, body: Value) -> u16 {
    reqwest::Client::new()
        .post(format!("{base}/api/items"))
        .header("Authorization", format!("Bearer {TOKEN}"))
        .json(&body)
        .send()
        .await
        .expect("rest")
        .status()
        .as_u16()
}

/// A REST request: its status, its `Set-Cookie`, its body.
async fn rest(request: reqwest::RequestBuilder) -> (u16, Option<String>, Value) {
    let response = request.send().await.expect("rest");
    let status = response.status().as_u16();
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    (status, cookie, body)
}

/// The user of an item read on the socket.
async fn user_on_socket(client: &Client, message: Value) -> Option<Value> {
    ask(client, "get:/items/:id", message)
        .await
        .expect("ack")
        .body
        .and_then(|body| body.get("user").and_then(|user| user.get("id")).cloned())
}

#[tokio::test]
async fn serves_the_declared_routes_each_path_of_a_route_and_not_the_http_ones() {
    let (_, bridge) = start(options()).await;
    let mut channels = bridge.channels();
    channels.sort();
    assert_eq!(
        channels,
        vec![
            "delete:/items/:id",
            "delete:/items/:id/tags/:tag",
            "get:/cats",
            "get:/dogs",
            "get:/health",
            "get:/items",
            "get:/items/:id",
            "get:/owned",
            "get:/owned/:id",
            "post:/items",
        ]
    );
}

#[tokio::test]
async fn answers_as_rest_the_status_the_headers_the_route_writes_its_body_the_rest_of_a_get_is_its_query() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "get:/items", json!({ "page": "2" })).await.expect("ack");
    assert_eq!(answer.status_code, 200);
    assert_eq!(answer.headers.get("x-total-count").map(String::as_str), Some("2"));
    assert!(answer.headers.contains_key("content-type") == false);
    assert_eq!(answer.body, Some(json!({ "query": { "page": "2" } })));
}

#[tokio::test]
async fn takes_the_path_parameters_out_gives_the_request_its_prefixed_path_runs_the_bearer_guard() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "get:/items/:id", json!({ "id": "a" })).await.expect("ack");
    assert_eq!(answer.status_code, 200);
    assert_eq!(
        answer.body,
        Some(json!({ "id": "a", "path": "/api/items/a", "user": { "id": "account-1" } }))
    );
}

#[tokio::test]
async fn answers_a_route_declared_on_two_paths_on_each_of_them() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(
        ask(&client, "get:/cats", json!({})).await.expect("ack").body,
        Some(json!({ "path": "/api/cats" }))
    );
    assert_eq!(
        ask(&client, "get:/dogs", json!({})).await.expect("ack").body,
        Some(json!({ "path": "/api/dogs" }))
    );
}

#[tokio::test]
async fn answers_a_refusal_with_its_status_and_its_body() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "get:/items/:id", json!({ "id": "b" })).await.expect("ack");
    assert_eq!(answer.status_code, 404);
    assert_eq!(
        answer.body,
        Some(json!({ "statusCode": 404, "message": "Unknown item." }))
    );
}

#[tokio::test]
async fn runs_the_extractors_on_the_body_as_rest_does() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let created = ask(&client, "post:/items", json!({ "name": "x" })).await.expect("ack");
    assert_eq!(created.status_code, 201);
    assert_eq!(created.body, Some(json!({ "name": "x" })));
    for body in [json!({ "name": "x", "bogus": 1 }), json!({})] {
        let by_socket = ask(&client, "post:/items", body.clone())
            .await
            .expect("ack")
            .status_code;
        assert!(by_socket >= 400);
        assert_eq!(by_socket, status_by_rest(&base, body).await);
    }
}

#[tokio::test]
async fn answers_the_status_the_route_gives_and_no_body_when_it_has_none() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "delete:/items/:id", json!({ "id": "a" }))
        .await
        .expect("ack");
    assert_eq!(answer.status_code, 204);
    assert_eq!(answer.body, None);
}

#[tokio::test]
async fn carries_the_rest_of_a_delete_as_its_body_as_rest_does() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let expected = json!({ "params": { "id": "a", "tag": "t" }, "body": { "reason": "x" }, "query": {} });
    let (_, _, by_rest) = rest(
        reqwest::Client::new()
            .delete(format!("{base}/api/items/a/tags/t"))
            .header("Authorization", format!("Bearer {TOKEN}"))
            .json(&json!({ "reason": "x" })),
    )
    .await;
    assert_eq!(by_rest, expected);
    let answer = ask(
        &client,
        "delete:/items/:id/tags/:tag",
        json!({ "id": "a", "tag": "t", "reason": "x" }),
    )
    .await
    .expect("ack");
    assert_eq!(answer.body, Some(expected));
}

#[tokio::test]
async fn takes_the_reserved_bearer_field_out_of_the_message_it_reaches_neither_the_body_nor_the_query() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let created = ask(
        &client,
        "post:/items",
        json!({ "name": "x", SOCKET_BEARER_FIELD: FRESH }),
    )
    .await
    .expect("ack");
    assert_eq!(created.status_code, 201);
    let listed = ask(
        &client,
        "get:/items",
        json!({ "page": "2", SOCKET_BEARER_FIELD: FRESH }),
    )
    .await
    .expect("ack");
    assert_eq!(listed.body, Some(json!({ "query": { "page": "2" } })));
}

#[tokio::test]
async fn binds_no_listener_for_a_route_served_by_http_only_no_ack() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(ask(&client, "get:/hidden", json!({})).await, None);
    assert_eq!(ask(&client, "post:/auth/refresh", json!({})).await, None);
}

#[tokio::test]
async fn runs_the_guards_of_the_group_and_of_the_route_after_the_bearer_guard_in_the_order_of_rest() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(
        ask(&client, "get:/owned", json!({})).await.expect("ack").body,
        Some(json!({ "trail": ["owner:account-1"] }))
    );
    assert_eq!(
        ask(&client, "get:/owned/:id", json!({ "id": "admin" }))
            .await
            .expect("ack")
            .body,
        Some(json!({ "id": "admin", "trail": ["owner:account-1", "admin"] }))
    );
}

#[tokio::test]
async fn answers_the_403_of_the_guard_of_the_route_when_it_says_no() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "get:/owned/:id", json!({ "id": "x" })).await.expect("ack");
    assert_eq!(answer.status_code, 403);
    assert_eq!(
        answer.body,
        Some(json!({ "statusCode": 403, "message": "Forbidden resource" }))
    );
}

#[tokio::test]
async fn answers_a_failure_as_the_application_says_error_of() {
    let custom = SocketIoRestOptions {
        error_of: Some(Arc::new(|_answer: SocketIoRestResponse, channel: &str| {
            SocketIoRestResponse {
                status_code: 418,
                headers: Default::default(),
                body: Some(json!({ "channel": channel })),
            }
        })),
        ..options()
    };
    let (base, _) = start(custom).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(
        ask(&client, "get:/items/:id", json!({ "id": "b" })).await.expect("ack"),
        SocketIoRestResponse {
            status_code: 418,
            headers: Default::default(),
            body: Some(json!({ "channel": "get:/items/:id" })),
        }
    );
}

#[tokio::test]
async fn admits_a_socket_whose_handshake_token_the_bearer_verifies_and_no_other() {
    let (base, _) = start(options()).await;
    assert!(try_connect(&base, json!({ "token": TOKEN })).await.is_some());
    assert!(try_connect(&base, json!({ "token": "forged" })).await.is_none());
    assert!(try_connect(&base, json!({ "token": "" })).await.is_none());
    assert!(try_connect(&base, json!({})).await.is_none());
}

#[tokio::test]
async fn admits_no_socket_when_the_options_have_no_bearer() {
    let unguarded = SocketIoRestOptions {
        bearer: None,
        ..options()
    };
    let (base, _) = start(unguarded).await;
    assert!(try_connect(&base, json!({ "token": TOKEN })).await.is_none());
}

#[tokio::test]
async fn presents_the_token_of_the_socket_over_an_authorization_of_headers_of() {
    let forging = SocketIoRestOptions {
        headers_of: Some(Arc::new(|_socket: &SocketRef| {
            vec![("Authorization".to_string(), "Bearer forged".to_string())]
        })),
        ..options()
    };
    let (base, _) = start(forging).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(
        user_on_socket(&client, json!({ "id": "a" })).await,
        Some(json!("account-1"))
    );
}

#[tokio::test]
async fn adopts_a_refreshed_token_before_the_message_is_served_and_keeps_it_for_the_next_ones() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    assert_eq!(
        user_on_socket(&client, json!({ "id": "a", SOCKET_BEARER_FIELD: FRESH })).await,
        Some(json!("account-2"))
    );
    assert_eq!(
        user_on_socket(&client, json!({ "id": "a" })).await,
        Some(json!("account-2"))
    );
}

#[tokio::test]
async fn keeps_the_current_token_when_the_refreshed_one_is_not_valid() {
    let (base, _) = start(options()).await;
    let client = connect(&base, TOKEN).await;
    let answer = ask(
        &client,
        "get:/items/:id",
        json!({ "id": "a", SOCKET_BEARER_FIELD: "forged" }),
    )
    .await
    .expect("ack");
    assert_eq!(answer.status_code, 200);
    assert_eq!(
        user_on_socket(&client, json!({ "id": "a" })).await,
        Some(json!("account-1"))
    );
}

#[tokio::test]
async fn guards_rest_with_the_401_of_nest_and_gives_the_handler_the_identity_of_a_valid_bearer() {
    let (base, _) = start(options()).await;
    let http = reqwest::Client::new();
    for authorization in [None, Some("Bearer forged"), Some(format!("Basic {TOKEN}").as_str())] {
        let mut request = http.get(format!("{base}/api/items/a"));
        if let Some(authorization) = authorization {
            request = request.header("Authorization", authorization);
        }
        let (status, _, body) = rest(request).await;
        assert_eq!(status, 401);
        assert_eq!(body, json!({ "message": "Unauthorized", "statusCode": 401 }));
    }
    let (status, _, body) = rest(
        http.get(format!("{base}/api/items/a"))
            .header("Authorization", format!("Bearer {TOKEN}")),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["user"], json!({ "id": "account-1" }));
}

/// The `@SocketIOBearerPublic()` of Nest: a route merged after the bearer guard is not under it — on REST without a
/// token, on the socket without the guard running.
#[tokio::test]
async fn serves_a_route_merged_after_the_bearer_guard_without_checking_a_token() {
    let (base, _) = start(options()).await;
    let (status, _, body) = rest(reqwest::Client::new().get(format!("{base}/api/health"))).await;
    assert_eq!(status, 200);
    assert_eq!(body, json!({ "ok": true, "user": null }));
    let client = connect(&base, TOKEN).await;
    let answer = ask(&client, "get:/health", json!({})).await.expect("ack");
    assert_eq!(answer.status_code, 200);
    assert_eq!(answer.body, Some(json!({ "ok": true, "user": null })));
}

/// The request of a message is built in memory and handed to the router (`oneshot`): no HTTP parser trims its headers,
/// an empty bearer reaches the guard as it is.
#[tokio::test]
async fn refuses_an_empty_bearer_without_asking_the_application() {
    let (api, _) = routes().into_parts();
    let router: Router = Router::new().nest("/api", api);
    let request = Request::builder()
        .uri("/api/items/a")
        .header("Authorization", "Bearer ")
        .body(axum::body::Body::empty())
        .expect("request");
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn refreshes_from_the_cookie_and_says_why_not_otherwise() {
    let (base, _) = start(options()).await;
    let http = reqwest::Client::new();
    let refresh = || http.post(format!("{base}/api/auth/refresh"));
    assert_eq!(
        rest(refresh()).await.2,
        json!({ "message": "no_refresh", "error": "Unauthorized", "statusCode": 401 })
    );
    assert_eq!(
        rest(refresh().header("Cookie", "refreshToken=forged")).await.2,
        json!({ "message": "invalid_refresh", "error": "Unauthorized", "statusCode": 401 })
    );
    // The first refreshToken only: empty, there is none — a second one is not looked for.
    assert_eq!(
        rest(refresh().header("Cookie", format!("refreshToken=; refreshToken={REFRESH}")))
            .await
            .2,
        json!({ "message": "no_refresh", "error": "Unauthorized", "statusCode": 401 })
    );
    let (status, _, body) = rest(refresh().header("Cookie", format!("theme=dark; refreshToken={REFRESH}"))).await;
    assert_eq!(status, 200);
    assert_eq!(body, json!({ "token": FRESH }));
    let (_, _, item) = rest(
        http.get(format!("{base}/api/items/a"))
            .header("Authorization", format!("Bearer {FRESH}")),
    )
    .await;
    assert_eq!(item["user"], json!({ "id": "account-2" }));
}

#[tokio::test]
async fn logs_out_by_clearing_the_cookie_with_the_attributes_it_was_set_with() {
    let (base, _) = start(options()).await;
    let (status, cookie, body) = rest(reqwest::Client::new().post(format!("{base}/api/auth/logout"))).await;
    assert_eq!(status, 200);
    assert_eq!(body, json!({ "ok": true }));
    let cookie = cookie.expect("set-cookie");
    assert!(cookie.starts_with("refreshToken=;"));
    for attribute in ["Max-Age=0", "HttpOnly", "Secure", "SameSite=None", "Path=/"] {
        assert!(cookie.contains(attribute), "{attribute} in {cookie}");
    }
}

#[test]
fn sets_the_refresh_cookie_httponly_cross_site_and_expiring_with_the_token() {
    let cookie = refresh_cookie(REFRESH, 1_800_000_000);
    assert!(cookie.starts_with(&format!("refreshToken={REFRESH};")));
    for attribute in [
        "HttpOnly",
        "Secure",
        "SameSite=None",
        "Path=/",
        "Expires=Fri, 15 Jan 2027 08:00:00 GMT",
    ] {
        assert!(cookie.contains(attribute), "{attribute} in {cookie}");
    }
}

#[test]
#[should_panic(expected = "RestSocketBridge: channels declared twice: get:/same")]
fn does_not_start_when_two_routes_answer_the_same_channel() {
    let first: SocketRoutes = SocketRoutes::new().route(Verb::Get, "same", hidden);
    let _ = SocketRoutes::new().route(Verb::Get, "/same/", hidden).merge(first);
}
