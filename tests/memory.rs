#![allow(dead_code)]
include!("../src/native/runtime.rs");

struct Node(u32, Option<Shared<Node>>);
impl Edges for Node {
    fn drain(&mut self, work: &mut Vec<Arc<Self>>) {
        if let Some(edge) = &mut self.1 {
            edge.detach(work)
        }
    }
}
#[test]
fn reuse_checks_uniqueness() {
    let head = Shared::new(Node(1, None));
    let ptr = std::ptr::from_ref(&*head);
    let head = head.reuse(Node(2, None));
    assert_eq!(ptr, std::ptr::from_ref(&*head));
    let old = head.clone();
    let changed = head.reuse(Node(3, None));
    assert_ne!(ptr, std::ptr::from_ref(&*changed));
    assert_eq!((old.deref().0, changed.deref().0), (2, 3));
}
#[test]
fn deep_release() {
    let mut xs = Shared::new(Node(0, None));
    let leaf = Arc::downgrade(xs.0.as_ref().unwrap());
    for i in 1..1_000_000 {
        xs = Shared::new(Node(i, Some(xs)))
    }
    drop(xs);
    assert!(leaf.upgrade().is_none())
}
#[test]
fn bounds_and_shared_buffers() {
    for n in [0, 1, 3, 4, 5, 9] {
        let a = Arc::new((0..n).collect::<Vec<i32>>());
        let b = array_update(a.clone(), |x| x + 1);
        assert_eq!(a.as_slice(), (0..n).collect::<Vec<_>>());
        assert_eq!(b.as_slice(), (1..=n).collect::<Vec<_>>());
        assert_eq!(Simd::<_, 4>::load(&a, 0).is_some(), n >= 4);
        assert!(Simd::<_, 4>::load(&a, usize::MAX).is_none())
    }
}
