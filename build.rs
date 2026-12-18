fn main() {
    // sqlx::migrate! embeds the files. Also rebuild when a new migration appears.
    println!("cargo:rerun-if-changed=migrations");
}
