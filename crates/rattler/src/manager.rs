//! Type-keyed application state shared by the app and its commands.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Type-keyed state store shared by the app and its commands.
///
/// Cloning is cheap (a shared handle), so a handler closure can hold the same
/// store the app does and read it with [`Manager::state`] from any thread.
#[derive(Clone, Default)]
pub struct Manager {
    state: Arc<Mutex<HashMap<TypeId, Box<dyn Any + Send + Sync>>>>,
}

impl Manager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Store a value, replacing any previous value of the same type.
    pub fn add_state<T: Send + Sync + 'static>(&self, value: T) {
        self.state
            .lock()
            .expect("state store lock")
            .insert(TypeId::of::<T>(), Box::new(value));
    }

    /// Run `f` with the state of type `T`. `None` when nothing of that type
    /// was added.
    pub fn try_state<T: Send + Sync + 'static, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        let state = self.state.lock().ok()?;
        let value = state.get(&TypeId::of::<T>())?.downcast_ref::<T>()?;
        Some(f(value))
    }

    /// Borrow state by type. Panics when nothing of that type was added.
    pub fn state<T: Send + Sync + 'static>(&self) -> StateRef<'_, T> {
        let guard = self.state.lock().expect("state store lock");
        assert!(
            guard.contains_key(&TypeId::of::<T>()),
            "state of type `{}` not managed",
            std::any::type_name::<T>()
        );
        StateRef {
            guard,
            marker: std::marker::PhantomData,
        }
    }
}

/// A borrow of the state store holding one value of type `T`.
pub struct StateRef<'a, T> {
    guard: std::sync::MutexGuard<'a, HashMap<TypeId, Box<dyn Any + Send + Sync>>>,
    // Invariant so `T` is only reached through a shared reference.
    marker: std::marker::PhantomData<&'a T>,
}

impl<T: Send + Sync + 'static> std::ops::Deref for StateRef<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.guard
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
            .expect("state was checked when the borrow was created")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Counter(u32);

    #[test]
    fn state_roundtrip_and_missing() {
        let m = Manager::new();
        m.add_state(Counter(7));
        m.add_state("name");
        assert_eq!(m.state::<Counter>().0, 7);
        assert_eq!(*m.state::<&str>(), "name");
        // Re-inserting replaces the previous value of the same type.
        m.add_state(Counter(9));
        assert_eq!(m.state::<Counter>().0, 9);
        assert_eq!(m.try_state::<Counter, _>(|c| c.0), Some(9));
        assert_eq!(m.try_state::<u64, _>(|v| *v), None);

        let missing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = m.state::<u64>();
        }));
        let msg = *missing.unwrap_err().downcast::<String>().unwrap();
        assert!(msg.contains("u64"), "{msg}");
    }

    #[test]
    fn state_is_shared_across_threads() {
        let m = std::sync::Arc::new(Manager::new());
        m.add_state(Counter(1));
        let other = std::sync::Arc::clone(&m);
        let seen = std::thread::spawn(move || other.try_state::<Counter, _>(|c| c.0)).join();
        assert_eq!(seen.unwrap(), Some(1));
    }
}
