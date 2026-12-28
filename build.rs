fn main() {
    // Laravel's macro discovers files when the crate compiles. Track directory
    // changes so adding a migration also rebuilds an existing local binary.
    println!("cargo:rerun-if-changed=database/migrations");
    println!("cargo:rerun-if-changed=database/schema");
}
