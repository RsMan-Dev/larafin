//! The middleware that answers an extension's call in process: the marker the call carries, and the layers that skip the network's checks for it.

use std::sync::RwLock;

use larafin_in_process::InProcess;

/// The application's router: `api` calls it in process instead of over HTTP. A static because `main` hands it over before
/// the application runs, and the calls read it from there on, with no service to reach it through.
pub(crate) static ROUTER: RwLock<Option<axum::Router>> = RwLock::new(None);

/// Applies a layer to the requests from outside only: an extension's call in process skips it.
#[derive(Clone)]
pub struct UnlessInProcess<L>(pub L);

pub(crate) type Answering<S> = tower::util::MapResponse<S, fn(<S as tower::Service<axum::extract::Request>>::Response) -> axum::response::Response>;

impl<S: Clone, L: tower::Layer<S>> tower::Layer<S> for UnlessInProcess<L>
where
    S: tower::Service<axum::extract::Request>,
    L::Service: tower::Service<axum::extract::Request>,
    <S as tower::Service<axum::extract::Request>>::Response: axum::response::IntoResponse,
    <L::Service as tower::Service<axum::extract::Request>>::Response: axum::response::IntoResponse,
{
    type Service = Skipping<L::Service, S>;

    fn layer(&self, inner: S) -> Self::Service {
        use tower::ServiceExt;
        let layered = self.0.layer(inner.clone()).map_response(axum::response::IntoResponse::into_response as fn(_) -> _);
        Skipping { layered, inner: inner.map_response(axum::response::IntoResponse::into_response as fn(_) -> _) }
    }
}

#[derive(Clone)]
pub struct Skipping<W: tower::Service<axum::extract::Request>, S: tower::Service<axum::extract::Request>> {
    layered: Answering<W>,
    inner: Answering<S>,
}

impl<W, S> tower::Service<axum::extract::Request> for Skipping<W, S>
where
    W: tower::Service<axum::extract::Request> + Clone,
    S: tower::Service<axum::extract::Request, Error = W::Error> + Clone,
{
    type Response = axum::response::Response;
    type Error = W::Error;
    type Future = Branch<tower::util::Oneshot<Answering<W>, axum::extract::Request>, tower::util::Oneshot<Answering<S>, axum::extract::Request>>;

    fn poll_ready(&mut self, _: &mut std::task::Context<'_>) -> std::task::Poll<Result<(), Self::Error>> {
        // each call readies its own clone
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: axum::extract::Request) -> Self::Future {
        use tower::ServiceExt;
        if request.extensions().get::<InProcess>().is_some() {
            Branch::Inner { future: self.inner.clone().oneshot(request) }
        } else {
            Branch::Layered { future: self.layered.clone().oneshot(request) }
        }
    }
}

pin_project_lite::pin_project! {
    #[project = BranchProj]
    pub enum Branch<A, B> {
        Layered { #[pin] future: A },
        Inner { #[pin] future: B },
    }
}

impl<A: std::future::Future, B: std::future::Future<Output = A::Output>> std::future::Future for Branch<A, B> {
    type Output = A::Output;

    fn poll(self: std::pin::Pin<&mut Self>, cx: &mut std::task::Context<'_>) -> std::task::Poll<A::Output> {
        match self.project() {
            BranchProj::Layered { future } => future.poll(cx),
            BranchProj::Inner { future } => future.poll(cx),
        }
    }
}

/// Marks a request the router answers for an extension: the extension's own route already applied the network's
/// middleware and limits, and the call keeps its own deadline.
pub fn in_process_marks<B>(request: &mut http::Request<B>) {
    use laravel::http::middleware::{LimitBody, LimitUploads, Timeout};
    let extensions = request.extensions_mut();
    extensions.insert(InProcess);
    extensions.insert(LimitBody::none());
    extensions.insert(LimitUploads::none());
    extensions.insert(Timeout::none());
}

pub fn route_in_process(router: axum::Router) {
    *ROUTER.write().unwrap() = Some(router);
}
