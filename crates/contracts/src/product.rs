use crate::{offer::StoreId, policy::is_reference};
use std::fmt;

/// Checked reference of a game at a store: a number for GOG and Steam, a slug for Epic. Nothing
/// else can end up in an address or a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductRef {
    store: StoreId,
    text: String,
}

impl ProductRef {
    pub fn parse(store: StoreId, text: &str) -> Option<Self> {
        let number = store != StoreId::Epic;
        let longest = if number { 19 } else { 200 };
        // A slug does not start with a dash: it can never pass for an option.
        let valid = text.len() <= longest
            && !text.starts_with('-')
            && is_reference(text.as_bytes(), number);
        valid.then(|| Self {
            store,
            text: text.into(),
        })
    }

    pub fn store(&self) -> StoreId {
        self.store
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }
}

impl fmt::Display for ProductRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_number_or_a_slug_passes() {
        use StoreId::{Epic, Gog, Steam};
        for (store, text) in [(Epic, "a-game-3f2a"), (Gog, "1207658924"), (Steam, "440")] {
            let product = ProductRef::parse(store, text).unwrap();
            assert_eq!((product.store(), product.as_str()), (store, text));
        }
        let long = "a".repeat(201);
        for bad in [
            "", "a b", "a/b", "../a", "a?b=1", "a&b", "é", "\"", "-a", "a%20", &long,
        ] {
            for store in StoreId::ALL {
                assert_eq!(ProductRef::parse(store, bad), None, "{store:?} {bad}");
            }
        }
        for bad in ["a-game", "-1", "1.5", "007", "12345678901234567890"] {
            assert_eq!(ProductRef::parse(Gog, bad), None, "{bad}");
            assert_eq!(ProductRef::parse(Steam, bad), None, "{bad}");
        }
    }
}
