use std::{
    any::type_name,
    convert::Infallible,
    ops::{Deref, DerefMut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};

use crate::openapi::{Generators, OperationDoc, OperationInput};

/// The first argument of every handler: decides whether a request may reach
/// it, like the `authorize` of a TypeScript handler.
///
/// `A` is an extractor that doesn't read the body (`FromRequestParts`). It
/// runs before the response cache is consulted, so cached responses only go
/// to requests it accepts. When it rejects a request, the rejection is the
/// response. [`Public`] accepts every request.
///
/// ```ignore
/// async fn list_users(_: Auth<Public>, State(state): State<AppState>) -> Cached<Vec<User>> { .. }
///
/// async fn create_user(auth: Auth<Session>, Json(body): Json<NewUser>) -> Invalidates<User> {
///     let session: &Session = &auth; // reads the value: this response depends on who asks
///     ..
/// }
/// ```
///
/// # Caching
///
/// Reading the value, through `Deref` or [`Auth::into_inner`], marks the
/// response as depending on who asks, so it is never stored in the server
/// cache, like `authUsed` in the TypeScript server. A GET handler that only
/// needs the check (`_: Auth<Session>`) can still be cached: every request
/// `A` accepts then gets the cached response.
///
/// A handler that reads the value only on some requests may have its
/// response cached on a request where it didn't, so read it unconditionally
/// when the response depends on it.
pub struct Auth<A> {
    value: A,
    used: Arc<AtomicBool>,
}

impl<A> Auth<A> {
    /// The value, marking the response as depending on who asks.
    pub fn into_inner(self) -> A {
        self.used.store(true, Ordering::Relaxed);
        self.value
    }
}

impl<A> Deref for Auth<A> {
    type Target = A;

    /// Marks the response as depending on who asks.
    fn deref(&self) -> &A {
        self.used.store(true, Ordering::Relaxed);
        &self.value
    }
}

impl<A> DerefMut for Auth<A> {
    fn deref_mut(&mut self) -> &mut A {
        self.used.store(true, Ordering::Relaxed);
        &mut self.value
    }
}

/// The [`Auth`] of public routes: accepts every request.
///
/// ```ignore
/// async fn list_users(_: Auth<Public>) -> Cached<Vec<User>> { .. }
/// ```
#[derive(Debug, Clone, Copy, Default)]
pub struct Public;

impl<S: Send + Sync> FromRequestParts<S> for Public {
    type Rejection = Infallible;

    async fn from_request_parts(_: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Public)
    }
}

impl OperationInput for Public {}

/// The value `A` extracted before the cache lookup, handed to the handler's
/// [`Auth<A>`] through the request extensions, and whether the handler read
/// it.
pub(crate) struct AuthSlot<A> {
    value: Arc<Mutex<Option<A>>>,
    used: Arc<AtomicBool>,
}

impl<A> Clone for AuthSlot<A> {
    fn clone(&self) -> Self {
        AuthSlot {
            value: self.value.clone(),
            used: self.used.clone(),
        }
    }
}

impl<A> AuthSlot<A> {
    pub fn new(value: A) -> Self {
        AuthSlot {
            value: Arc::new(Mutex::new(Some(value))),
            used: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn used(&self) -> bool {
        self.used.load(Ordering::Relaxed)
    }
}

impl<A, S> FromRequestParts<S> for Auth<A>
where
    A: Send + 'static,
    S: Send + Sync,
{
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let slot = parts.extensions.get::<AuthSlot<A>>().cloned();
        slot.and_then(|slot| {
            let value = slot.value.lock().unwrap().take()?;
            Some(Auth {
                value,
                used: slot.used,
            })
        })
        .ok_or_else(|| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!(
                    "Auth<{}> must be the first argument of a handler added with toapi_server::get/post/..",
                    type_name::<A>()
                ),
            )
        })
    }
}

impl<A: OperationInput> OperationInput for Auth<A> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        A::document(op, generators);
    }
}
