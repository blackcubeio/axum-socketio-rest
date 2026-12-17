//! The routes of an application, declared once for REST and the socket.

use std::convert::Infallible;

use axum::Router;
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::Method;
use axum::response::IntoResponse;
use axum::routing::{MethodFilter, Route, on};
use tower::{Layer, Service};

/// The verb of a channel: the HTTP method of its route, in lowercase. The others (`HEAD`, `OPTIONS`…) are not carried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Verb {
    /// The head of the channel: `get`, `post`, `put`, `patch`, `delete`.
    pub fn as_str(self) -> &'static str {
        match self {
            Verb::Get => "get",
            Verb::Post => "post",
            Verb::Put => "put",
            Verb::Patch => "patch",
            Verb::Delete => "delete",
        }
    }

    /// The method of the request made of a message.
    pub(crate) fn method(self) -> Method {
        match self {
            Verb::Get => Method::GET,
            Verb::Post => Method::POST,
            Verb::Put => Method::PUT,
            Verb::Patch => Method::PATCH,
            Verb::Delete => Method::DELETE,
        }
    }

    /// The rest of a message is the query of a `GET`, the body otherwise (a `DELETE` carries a body, as in REST).
    pub(crate) fn carries_query(self) -> bool {
        self == Verb::Get
    }

    fn filter(self) -> MethodFilter {
        match self {
            Verb::Get => MethodFilter::GET,
            Verb::Post => MethodFilter::POST,
            Verb::Put => MethodFilter::PUT,
            Verb::Patch => MethodFilter::PATCH,
            Verb::Delete => MethodFilter::DELETE,
        }
    }
}

/// A route served on the socket: its channel `verb:/path`, its verb, its path as the channel writes it
/// (`/items/:id`), the names of its path parameters.
#[derive(Debug, Clone)]
pub(crate) struct SocketRoute {
    pub(crate) channel: String,
    pub(crate) verb: Verb,
    pub(crate) path: String,
    pub(crate) names: Vec<String>,
}

/// The channels of the routes [`SocketRoutes::route`] declared, for the bridge. Built there only: two routes on the
/// same channel never reach it.
#[derive(Debug, Clone, Default)]
pub struct SocketChannels(pub(crate) Vec<SocketRoute>);

impl SocketChannels {
    /// The channels, in the order of their declaration.
    pub fn names(&self) -> Vec<String> {
        self.0.iter().map(|route| route.channel.clone()).collect()
    }
}

/// THE ROUTES OF AN APPLICATION, DECLARED ONCE — [`route`](SocketRoutes::route) serves REST AND the socket (the
/// `@SocketIOEnable()` of Nest), [`http`](SocketRoutes::http) serves REST only (an authentication, the bytes of a
/// file). A path is written as its channel writes it (`/items/:id`); the axum route is made of it (`/items/{id}`).
/// A group of routes with its own middleware ([`route_layer`](SocketRoutes::route_layer), the `@UseGuards` of a
/// controller or of a method) joins the others by [`merge`](SocketRoutes::merge). Two routes on the same channel: the
/// application does not start.
pub struct SocketRoutes<S = ()> {
    router: Router<S>,
    channels: Vec<SocketRoute>,
}

impl<S> Default for SocketRoutes<S>
where
    S: Clone + Send + Sync + 'static,
{
    fn default() -> Self {
        SocketRoutes::new()
    }
}

impl<S> SocketRoutes<S>
where
    S: Clone + Send + Sync + 'static,
{
    pub fn new() -> SocketRoutes<S> {
        SocketRoutes {
            router: Router::new(),
            channels: Vec::new(),
        }
    }

    /// A route served by REST and on its channel `verb:/path`.
    pub fn route<H, T>(mut self, verb: Verb, path: &str, handler: H) -> SocketRoutes<S>
    where
        H: Handler<T, S>,
        T: 'static,
    {
        let route = socket_route(verb, path);
        refuse_twice(&self.channels, &route.channel);
        self.router = self.router.route(&axum_path(&route.path), on(verb.filter(), handler));
        self.channels.push(route);
        self
    }

    /// A route served by REST only.
    pub fn http<H, T>(mut self, verb: Verb, path: &str, handler: H) -> SocketRoutes<S>
    where
        H: Handler<T, S>,
        T: 'static,
    {
        let route = socket_route(verb, path);
        self.router = self.router.route(&axum_path(&route.path), on(verb.filter(), handler));
        self
    }

    /// The middleware of the routes declared so far (`Router::route_layer`): it runs after the layers of the
    /// application and of the groups this one joins, before the ones declared earlier on these routes — the order of
    /// the guards of Nest: the global ones, the controller's, the method's.
    pub fn route_layer<L>(mut self, layer: L) -> SocketRoutes<S>
    where
        L: Layer<Route> + Clone + Send + Sync + 'static,
        L::Service: Service<Request> + Clone + Send + Sync + 'static,
        <L::Service as Service<Request>>::Response: IntoResponse + 'static,
        <L::Service as Service<Request>>::Error: Into<Infallible> + 'static,
        <L::Service as Service<Request>>::Future: Send + 'static,
    {
        self.router = self.router.route_layer(layer);
        self
    }

    /// Another group of routes joins these.
    pub fn merge(mut self, other: SocketRoutes<S>) -> SocketRoutes<S> {
        for route in &other.channels {
            refuse_twice(&self.channels, &route.channel);
        }
        self.router = self.router.merge(other.router);
        self.channels.extend(other.channels);
        self
    }

    /// The axum router of the routes, to nest under the prefix and serve, and their channels, for the bridge.
    pub fn into_parts(self) -> (Router<S>, SocketChannels) {
        (self.router, SocketChannels(self.channels))
    }
}

/// The route of a path as Nest declares it: one `/` ahead, none behind; its parameters are its `:name` segments.
fn socket_route(verb: Verb, path: &str) -> SocketRoute {
    let path = format!("/{}", path.trim_matches('/'));
    let names = path
        .split('/')
        .filter_map(|segment| segment.strip_prefix(':'))
        .map(str::to_string)
        .collect();
    SocketRoute {
        channel: format!("{}:{}", verb.as_str(), path),
        verb,
        path,
        names,
    }
}

/// The path of the axum route: `/items/:id` → `/items/{id}`.
fn axum_path(path: &str) -> String {
    path.split('/')
        .map(|segment| match segment.strip_prefix(':') {
            Some(name) => format!("{{{name}}}"),
            None => segment.to_string(),
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Two routes on the same channel: the application does not start.
fn refuse_twice(channels: &[SocketRoute], channel: &str) {
    if channels.iter().any(|route| route.channel == channel) {
        panic!("RestSocketBridge: channels declared twice: {channel}");
    }
}
