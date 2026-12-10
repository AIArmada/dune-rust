use syn::{Attribute, Expr, Lit, LitStr, Meta, Token, punctuated::Punctuated};

fn implies_test(meta: &Meta) -> bool {
    match meta {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => {
            let Ok(parts) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            else {
                return false;
            };
            if list.path.is_ident("all") {
                parts.iter().any(implies_test)
            } else {
                !parts.is_empty() && parts.iter().all(implies_test)
            }
        }
        _ => false,
    }
}

pub(crate) fn test_only(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<Meta>()
                .is_ok_and(|meta| implies_test(&meta))
    })
}

pub(crate) fn string_literal(expression: &Expr) -> Option<&LitStr> {
    match expression {
        Expr::Lit(value) => match &value.lit {
            Lit::Str(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_requires_every_possible_branch_to_require_test() {
        for predicate in [
            "test",
            "all(test, unix)",
            "any(all(test, unix), all(test, windows))",
        ] {
            let item: syn::ItemMod =
                syn::parse_str(&format!("#[cfg({predicate})] mod tests {{}}")).unwrap();
            assert!(test_only(&item.attrs), "{predicate}");
        }
        for predicate in [
            "any(test, unix)",
            "not(test)",
            "all(unix, any(test, windows))",
            "feature = \"test\"",
        ] {
            let item: syn::ItemMod =
                syn::parse_str(&format!("#[cfg({predicate})] mod tests {{}}")).unwrap();
            assert!(!test_only(&item.attrs), "{predicate}");
        }
    }
}
