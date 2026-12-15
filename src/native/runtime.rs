// Included in each compilation unit. Only instantiated helpers survive linking.
use std::{fmt, ops::Deref, sync::Arc};

/// A product can store many representations of the same quantified
/// field. Only its source value is observable through Debug.
#[derive(Clone)]
struct PolyField<T>(T, fn(&T, &mut fmt::Formatter<'_>) -> fmt::Result);
impl<T> fmt::Debug for PolyField<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (self.1)(&self.0, f)
    }
}

struct Fun<A, B>(Arc<dyn Fn(A) -> B + Send + Sync>);
impl<A, B> Clone for Fun<A, B> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<A, B> fmt::Debug for Fun<A, B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<function>")
    }
}
impl<A, B> Fun<A, B> {
    fn new(f: impl Fn(A) -> B + Send + Sync + 'static) -> Self {
        Self(Arc::new(f))
    }
    #[inline(always)]
    fn call(&self, x: A) -> B {
        (self.0)(x)
    }
}

type Array<T> = Arc<Vec<T>>;
#[inline]
fn array_map<A: Clone, B>(a: Array<A>, f: impl Fn(A) -> B) -> Array<B> {
    Arc::new(match Arc::try_unwrap(a) {
        Ok(xs) => xs.into_iter().map(f).collect(),
        Err(xs) => xs.iter().cloned().map(f).collect(),
    })
}
#[inline]
fn array_update<A: Clone>(mut a: Array<A>, f: impl Fn(A) -> A) -> Array<A> {
    let xs = Arc::make_mut(&mut a);
    for x in xs {
        *x = f(x.clone())
    }
    a
}

// Nodes own their edges. Taking the last strong reference turns the drop
// into an iterative walk; a shared successor ends this path immediately.
trait Edges: Sized {
    fn drain(&mut self, work: &mut Vec<Arc<Self>>);
}
struct Shared<T: Edges>(Option<Arc<T>>);
impl<T: Edges> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<T: Edges + PartialEq> PartialEq for Shared<T> {
    fn eq(&self, other: &Self) -> bool {
        self.deref() == other.deref()
    }
}
impl<T: Edges> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_deref().unwrap()
    }
}
impl<T: Edges + fmt::Debug> fmt::Debug for Shared<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.deref().fmt(f)
    }
}
impl<T: Edges> Shared<T> {
    fn new(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }
    fn reuse(mut self, value: T) -> Self {
        if let Some(cell) = self.0.as_mut().and_then(Arc::get_mut) {
            *cell = value;
            self
        } else {
            Self::new(value)
        }
    }
    fn detach(&mut self, work: &mut Vec<Arc<T>>) {
        if let Some(x) = self.0.take() {
            work.push(x)
        }
    }
}
impl<T: Edges> Drop for Shared<T> {
    fn drop(&mut self) {
        let Some(rc) = self.0.take() else { return };
        let Some(mut node) = Arc::into_inner(rc) else {
            return;
        };
        let mut pending = Vec::new();
        node.drain(&mut pending);
        while let Some(x) = pending.pop() {
            if let Some(mut child) = Arc::into_inner(x) {
                child.drain(&mut pending)
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(transparent)]
struct Simd<T, const N: usize>([T; N]);
impl<T: Copy, const N: usize> Simd<T, N> {
    fn from_fn(f: impl FnMut(usize) -> T) -> Self {
        Self(std::array::from_fn(f))
    }
    #[inline(always)]
    fn splat(x: T) -> Self {
        Self([x; N])
    }
    #[inline(always)]
    fn zip<R: Copy>(self, rhs: Self, f: impl Fn(T, T) -> R) -> Simd<R, N> {
        Simd(std::array::from_fn(|i| f(self.0[i], rhs.0[i])))
    }
    fn load(xs: &[T], off: usize) -> Option<Self> {
        Some(Self(xs.get(off..)?.get(..N)?.try_into().ok()?))
    }
}
#[inline(always)]
fn select<T: Copy, const N: usize>(
    mask: Simd<bool, N>,
    x: Simd<T, N>,
    y: Simd<T, N>,
) -> Simd<T, N> {
    Simd(std::array::from_fn(
        |i| if mask.0[i] { x.0[i] } else { y.0[i] },
    ))
}
