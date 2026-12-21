use std::future::Future;

use axum::response::IntoResponse;
use schemars::JsonSchema;

use crate::{
    auth::Auth,
    openapi::{Generators, OperationDoc, OperationInput},
    response::{Cached, Invalidates, Ndjson},
};

/// Marker for GET handlers.
pub struct QueryKind;
/// Marker for POST/PUT/PATCH/DELETE handlers.
pub struct MutationKind;

/// The return type of a handler of kind `K`: [`Cached<T>`] for queries and
/// [`Invalidates<T>`] for mutations, optionally wrapped in a `Result`. `T` is
/// a [`Ndjson`] stream for streamed responses.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a valid return type for this handler",
    note = "GET handlers return `Cached<T>`, POST/PUT/PATCH/DELETE handlers return `Invalidates<T>` (optionally wrapped in `Result<_, E: IntoResponse>`), with `T: Serialize + JsonSchema` or `T = Ndjson<Item>`"
)]
pub trait HandlerOutput<K> {
    fn document(op: &mut OperationDoc, generators: &mut Generators);
}

impl<T: JsonSchema> HandlerOutput<QueryKind> for Cached<T> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        op.response = Some(generators.components.subschema_for::<T>());
    }
}

impl<T: JsonSchema> HandlerOutput<MutationKind> for Invalidates<T> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        op.response = Some(generators.components.subschema_for::<T>());
    }
}

impl<T: JsonSchema> HandlerOutput<QueryKind> for Cached<Ndjson<T>> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        op.response = Some(generators.components.subschema_for::<T>());
        op.stream = true;
    }
}

impl<T: JsonSchema> HandlerOutput<MutationKind> for Invalidates<Ndjson<T>> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        op.response = Some(generators.components.subschema_for::<T>());
        op.stream = true;
    }
}

impl<K, T: HandlerOutput<K>, E: IntoResponse> HandlerOutput<K> for Result<T, E> {
    fn document(op: &mut OperationDoc, generators: &mut Generators) {
        T::document(op, generators)
    }
}

/// An async handler function whose arguments and return type describe an
/// OpenAPI operation. Implemented for async functions whose first argument
/// is [`Auth<A>`], followed by up to 11 extractors.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a valid toapi handler",
    note = "handlers take `Auth<A>` as their first argument (`Auth<Public>` for public routes), then extractors that implement `OperationInput`"
)]
pub trait DocumentedHandler<Args, K> {
    /// The `A` of the handler's `Auth<A>`.
    type Auth;

    fn document(op: &mut OperationDoc, generators: &mut Generators);
}

macro_rules! impl_documented_handler {
    ($($arg:ident),*) => {
        impl<F, Fut, K, Au, $($arg,)*> DocumentedHandler<(Auth<Au>, $($arg,)*), K> for F
        where
            F: FnOnce(Auth<Au>, $($arg),*) -> Fut,
            Fut: Future,
            Fut::Output: HandlerOutput<K>,
            Au: OperationInput,
            $($arg: OperationInput,)*
        {
            type Auth = Au;

            fn document(op: &mut OperationDoc, generators: &mut Generators) {
                <Au as OperationInput>::document(op, generators);
                $(<$arg as OperationInput>::document(op, generators);)*
                <Fut::Output as HandlerOutput<K>>::document(op, generators);
            }
        }
    };
}

impl_documented_handler!();
impl_documented_handler!(A1);
impl_documented_handler!(A1, A2);
impl_documented_handler!(A1, A2, A3);
impl_documented_handler!(A1, A2, A3, A4);
impl_documented_handler!(A1, A2, A3, A4, A5);
impl_documented_handler!(A1, A2, A3, A4, A5, A6);
impl_documented_handler!(A1, A2, A3, A4, A5, A6, A7);
impl_documented_handler!(A1, A2, A3, A4, A5, A6, A7, A8);
impl_documented_handler!(A1, A2, A3, A4, A5, A6, A7, A8, A9);
impl_documented_handler!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10);
impl_documented_handler!(A1, A2, A3, A4, A5, A6, A7, A8, A9, A10, A11);
