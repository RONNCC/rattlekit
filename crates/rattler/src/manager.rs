//! Manages windows, webviews and state.

use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Type-keyed state store shared by the app and its commands.
#[derive(Default)]
pub struct Manager {
    state: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Manager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store a value, replacing any previous value of the same type.
    pub fn add_state<T: Send + Sync + 'static>(&mut self, value: T) {
        self.state.insert(TypeId::of::<T>(), Box::new(value));
    }

    /// Borrow state by type. Panics when nothing of that type was added.
    pub fn state<T: Send + Sync + 'static>(&self) -> &T {
        self.state
            .get(&TypeId::of::<T>())
            .and_then(|v| v.downcast_ref::<T>())
            .unwrap_or_else(|| panic!("state of type `{}` not managed", std::any::type_name::<T>()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Counter(u32);

    #[test]
    fn state_roundtrip_and_missing() {
        let mut m = Manager::new();
        m.add_state(Counter(7));
        m.add_state("name");
        assert_eq!(m.state::<Counter>().0, 7);
        assert_eq!(*m.state::<&str>(), "name");
        // Re-inserting replaces the previous value of the same type.
        m.add_state(Counter(9));
        assert_eq!(m.state::<Counter>().0, 9);

        let missing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.state::<u64>()));
        let msg = *missing.unwrap_err().downcast::<String>().unwrap();
        assert!(msg.contains("u64"), "{msg}");
    }
}
