//! How a fieldless enum is stored as text in a column, written and read from one list.
//!
//! The repositories used to write an enum with `format!("{:?}")` and read it back with a hand-written
//! `match` that ended in `_ => <default>`. A variant missing from that `match` was not an error: it
//! saved correctly and loaded back as the default (that is how every job offer came back as a
//! system message). Here the names are written once, and the exhaustive `match` that writes them is
//! the list the reader uses, so a variant with no name does not compile, in the shipped build too.
//!
//! The stored names are literal text, not `Debug`: they are what old saves hold, and renaming a
//! variant in Rust must not rename them. Reading an unknown name gives `None`, and each repository
//! says at its call site what that means (a default, `None`, or a load error).

/// An enum with a stored name for each variant. Implement it with [`stored_enum!`].
pub(crate) trait StoredEnum: Sized + Clone + 'static {
    /// Every variant with its stored name.
    const ALL: &'static [(&'static str, Self)];

    /// The text the variant is stored as.
    fn stored(&self) -> &'static str;

    /// The variant stored as `text`, or `None` if no variant is.
    fn from_stored(text: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(stored, _)| *stored == text)
            .map(|(_, variant)| variant.clone())
    }
}

/// Gives an enum its stored names: `stored_enum!(PlayStyle { Balanced => "Balanced", ... })`
/// expands to
///
/// ```ignore
/// impl StoredEnum for PlayStyle {
///     const ALL: &'static [(&'static str, PlayStyle)] = &[("Balanced", PlayStyle::Balanced), ...];
///     fn stored(&self) -> &'static str {
///         match self {
///             PlayStyle::Balanced => "Balanced",
///             ...
///         }
///     }
/// }
/// ```
///
/// The `match` has no `_` arm, so adding a variant to the enum fails the build here until it is
/// given a name.
macro_rules! stored_enum {
    ($ty:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl $crate::stored_enum::StoredEnum for $ty {
            const ALL: &'static [(&'static str, $ty)] = &[$(($text, $ty::$variant)),+];

            fn stored(&self) -> &'static str {
                match self {
                    $($ty::$variant => $text),+
                }
            }
        }
    };
}

pub(crate) use stored_enum;

#[cfg(test)]
mod tests {
    use super::StoredEnum;

    #[derive(Debug, Clone, PartialEq)]
    enum Light {
        Red,
        Green,
    }

    stored_enum!(Light {
        Red => "Red",
        Green => "Green",
    });

    /// Given an enum with two stored names
    /// When each variant is written and its name read back
    /// Then every variant comes back as itself, from the one list that also writes it.
    #[test]
    fn every_variant_reads_back_from_its_stored_name() {
        for (text, variant) in Light::ALL {
            assert_eq!(variant.stored(), *text);
            assert_eq!(Light::from_stored(text).as_ref(), Some(variant));
        }
        assert_eq!(Light::ALL.len(), 2);
    }

    /// Given a name no variant has (a newer save's, or a typo)
    /// When it is read
    /// Then there is no variant: the repository says what that means, not this reader.
    #[test]
    fn a_name_no_variant_has_reads_as_none() {
        assert_eq!(Light::from_stored("Amber"), None);
        assert_eq!(Light::from_stored(""), None);
        assert_eq!(Light::from_stored("red"), None);
    }
}
