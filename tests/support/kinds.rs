pub const PROGRAM: &str = "
        Wrap :: union(f,a) { Wrap(f(a)) }
        Higher :: union(h) { Higher(h(Option,i32)) }
        Accept :: protocol(h: (Type -> Type) -> Type -> Type) {
            test: h(Option,i32) -> bool;
        }
        impl Accept(Wrap) { test :: (_) => true; }
        unwrap :: Wrap(Option,i32) -> Option(i32) { (Wrap(v)) => v }
        main :: () => (test(Wrap(Some(4))),unwrap(Wrap(Some(7))),Higher(Wrap(Some(1))));
    ";

pub const REJECTED: &[&str] = &[
    "Bad :: union(f) { Bad(f(f)) }",
    "Bad :: union(f) { Bad(f, f(i32)) }",
    "Bad :: union(a) { Bad(a, i32 ->{a} i32) }",
    "Bad :: union(a) { Bad(a,b) }",
    "Bad :: union { Bad(Array(4)) }",
    "Bad :: union { Bad(Mask(i32)) }",
    "f :: a -> a(i32) { (x) => x }",
    "f :: (a ->{a} a) -> bool { (_) => true }",
    "P :: protocol(f: Type -> Type) { test: f -> bool; }",
    "P :: protocol(f: (Type -> Type) -> Type) { test: f(Option) -> bool; } impl P(List) { test :: (_) => true; }",
    "Wrap :: union(f,a){ Wrap(f(a)) } bad :: Wrap(i32,bool) -> bool { (_) => true }",
];
