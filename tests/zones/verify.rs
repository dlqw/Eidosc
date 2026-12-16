//! Compare generated lookups with the Python host's zoneinfo observations.
#[path = "../../runtime/zones_core.rs"]
mod zones;
use std::io::{self, BufRead};
fn main() {
    let mut count = 0;
    assert_eq!(zones::resolve("Mars/Base"), 0);
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let millis = fields.next().unwrap().parse().unwrap();
        let offset: i32 = fields.next().unwrap().parse().unwrap();
        let handle = zones::resolve(name);
        assert_ne!(handle, 0, "{name}");
        assert_eq!(zones::offset(handle, millis), offset, "{name} {millis}");
        count += 1;
    }
    assert!(count > 100000);
    println!("{count} zone offset checks passed");
}
