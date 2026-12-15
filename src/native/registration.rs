type AnyCallback = Box<dyn std::any::Any + Send + Sync>;
type CallbackRegistry = std::sync::Mutex<registry::Registry<AnyCallback>>;
static CALLBACKS: std::sync::LazyLock<CallbackRegistry> =
    std::sync::LazyLock::new(Default::default);

// Keep nominal and effect distinctions even when the Rust types coincide.
struct Registered<F, const TAG: usize>(F);
#[repr(transparent)]
#[derive(Clone)]
struct Callback<F, const TAG: usize>(u64, std::marker::PhantomData<fn() -> F>);
impl<F, const TAG: usize> fmt::Debug for Callback<F, TAG> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<callback>")
    }
}
impl<F: Send + Sync + 'static, const TAG: usize> Callback<F, TAG> {
    fn register(f: F) -> Option<Self> {
        let value = Box::new(Registered::<F, TAG>(f));
        CALLBACKS
            .lock()
            .unwrap()
            .register(value)
            .map(|id| Self(id, std::marker::PhantomData))
    }
    fn unregister(&self) -> bool {
        let mut table = CALLBACKS.lock().unwrap();
        if !table
            .get(self.0)
            .is_some_and(|v| v.is::<Registered<F, TAG>>())
        {
            return false;
        }
        let value = table.unregister(self.0);
        drop(table);
        value.is_some()
    }
}
impl<A: 'static, B: 'static, const TAG: usize> Callback<Fun<A, B>, TAG> {
    fn invoke(&self, arg: A) -> Option<B> {
        let f = CALLBACKS
            .lock()
            .unwrap()
            .get(self.0)?
            .downcast_ref::<Registered<Fun<A, B>, TAG>>()?
            .0
            .clone();
        Some(f.call(arg))
    }
}
