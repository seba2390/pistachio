//! `tr!`: a text of the interface in the language it is shown in. See the `i18n` crate.

use proc_macro2::TokenStream;
use quote::quote;
use syn::parse::{Parse, ParseStream};
use syn::punctuated::Punctuated;
use syn::{Expr, Ident, LitStr, Token, parse_macro_input};

/// `tr!("Download")` is a `&'static str`; with values, `tr!("Remove {name}?")` or
/// `tr!("{} of {}", done, total)` is a `String`, written like `format!`.
///
/// `tr!("Light" in "effort")` is a text that is another word elsewhere: its key is `Light|effort`.
#[proc_macro]
pub fn tr(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let call = parse_macro_input!(input as Call);
    call.expand()
        .unwrap_or_else(|error| error.to_compile_error())
        .into()
}

struct Call {
    text: LitStr,
    context: Option<LitStr>,
    args: Vec<(Option<Ident>, Expr)>,
}

impl Parse for Call {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let text = input.parse()?;
        let context = match input.parse::<Option<Token![in]>>()? {
            Some(_) => Some(input.parse()?),
            None => None,
        };
        let mut args = Vec::new();
        if input.parse::<Option<Token![,]>>()?.is_some() {
            let parsed = Punctuated::<Arg, Token![,]>::parse_terminated(input)?;
            args = parsed
                .into_iter()
                .map(|arg| (arg.name, arg.value))
                .collect();
        }
        Ok(Self {
            text,
            context,
            args,
        })
    }
}

struct Arg {
    name: Option<Ident>,
    value: Expr,
}

impl Parse for Arg {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let named = input.peek(Ident) && input.peek2(Token![=]) && !input.peek2(Token![==]);
        let name = if named {
            let name = input.parse()?;
            input.parse::<Token![=]>()?;
            Some(name)
        } else {
            None
        };
        Ok(Self {
            name,
            value: input.parse()?,
        })
    }
}

impl Call {
    fn expand(&self) -> syn::Result<TokenStream> {
        let text = &self.text;
        let places = places(&text.value()).map_err(|error| syn::Error::new(text.span(), error))?;
        if places.is_empty() && self.args.is_empty() {
            // `{{` is one brace, as in `format!`.
            let plain = LitStr::new(
                &text.value().replace("{{", "{").replace("}}", "}"),
                text.span(),
            );
            let key = self.context.as_ref().map_or_else(
                || text.clone(),
                |context| {
                    LitStr::new(
                        &format!("{}|{}", text.value(), context.value()),
                        text.span(),
                    )
                },
            );
            return Ok(quote!(::i18n::text(#key, #plain)));
        }
        if let Some(context) = &self.context {
            return Err(syn::Error::new(
                context.span(),
                "only a text without values can say where it is",
            ));
        }
        let mut unnamed = 0;
        let mut values = Vec::new();
        for (name, spec) in places {
            let value = if name.is_empty() || name.parse::<usize>().is_ok() {
                let at = name.parse().unwrap_or_else(|_| {
                    unnamed += 1;
                    unnamed - 1
                });
                let positional = self.args.iter().filter(|(name, _)| name.is_none());
                let Some((_, value)) = positional.clone().nth(at) else {
                    return Err(syn::Error::new(text.span(), "a value is missing"));
                };
                (at.to_string(), quote!(#value))
            } else {
                let given = self
                    .args
                    .iter()
                    .find(|(given, _)| given.as_ref().is_some_and(|given| *given == name));
                let value = given.map_or_else(
                    || {
                        let captured = Ident::new(&name, text.span());
                        quote!(#captured)
                    },
                    |(_, value)| quote!(#value),
                );
                (name, value)
            };
            let format = LitStr::new(&format!("{{{spec}}}"), text.span());
            let (name, value) = value;
            values.push(quote!((#name, ::std::format!(#format, #value))));
        }
        let args = self.args.iter().map(|(name, value)| match name {
            Some(name) => quote!(#name = #value),
            None => quote!(#value),
        });
        Ok(quote! {
            if ::i18n::current() == ::i18n::Language::English {
                ::std::format!(#text, #(#args),*)
            } else {
                ::i18n::fill(#text, &[#(#values),*])
            }
        })
    }
}

/// The places for values in `text`: what each names (nothing for `{}`), and its format with the
/// colon.
fn places(text: &str) -> Result<Vec<(String, String)>, &'static str> {
    let mut places = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['{', '}']) {
        let found = &rest[at..];
        if found.starts_with("{{") || found.starts_with("}}") {
            rest = &found[2..];
            continue;
        }
        let end = found.find('}').filter(|_| found.starts_with('{'));
        let end = end.ok_or("a brace is not closed; write {{ or }} for a brace")?;
        let (name, spec) = match found[1..end].split_once(':') {
            Some((name, spec)) => (name, format!(":{spec}")),
            None => (&found[1..end], String::new()),
        };
        places.push((name.trim().to_owned(), spec));
        rest = &found[end + 1..];
    }
    Ok(places)
}
