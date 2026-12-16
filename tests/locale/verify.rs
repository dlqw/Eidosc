#[path = "../../runtime/locales_core.rs"]
mod locales;
use std::io::{self, BufRead};
fn main() {
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut fields = line.split('\t');
        let name = fields.next().unwrap();
        let id = locales::resolve(name);
        assert_ne!(id, 0, "{name}");
        let kind = fields.next().unwrap().parse().unwrap();
        let input = fields.next().unwrap();
        if kind <= 1 {
            println!("{}", locales::category(kind, id, input));
        } else {
            locales::render(kind - 2, id, input, |part| print!("{part}"));
            println!();
        }
    }
}
