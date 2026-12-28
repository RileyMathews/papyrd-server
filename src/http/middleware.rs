use laravel::http::{
    Method, Middleware, MiddlewareConfig, Next, Request, Response,
    middleware::{
        ConvertEmptyStringsToNull, SecurityHeaders, SpoofMethods, Timeout, TrimStrings, TrustHosts,
    },
};

pub(crate) fn configure(middleware: &mut MiddlewareConfig) {
    middleware
        .remove::<TrustHosts>()
        .remove::<SpoofMethods>()
        .append(BrowserFormMethods)
        .remove::<SecurityHeaders>()
        .remove::<TrimStrings>()
        .remove::<ConvertEmptyStringsToNull>()
        .append(Timeout::none());
}

struct BrowserFormMethods;

impl Middleware for BrowserFormMethods {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        // Method spoofing runs before routing; only inspect forms that use `_method`.
        if request.method() == Method::POST
            && matches!(
                request
                    .uri()
                    .path()
                    .split('/')
                    .collect::<Vec<_>>()
                    .as_slice(),
                ["", "books", _]
                    | ["", "admin", "invites", _]
                    | ["", "admin", "users", _, "permissions"]
            )
        {
            return SpoofMethods.handle(request, next).await;
        }

        Ok(next.run(request).await)
    }
}
