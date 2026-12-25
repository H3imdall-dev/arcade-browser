use proc_macro::TokenStream;

/// A command is a function like any other here: phone.rs calls it by name.
#[proc_macro_attribute]
pub fn command(_: TokenStream, item: TokenStream) -> TokenStream {
    item
}
