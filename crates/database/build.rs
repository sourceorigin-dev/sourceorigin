//! Rebuilds the crate when a migration is added, changed or deleted.

fn main() {
    println!("cargo::rerun-if-changed=migrations");
    println!("cargo::rerun-if-changed=platform-migrations");
}
