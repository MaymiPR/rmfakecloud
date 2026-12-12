//! Rebuild when the web ui was rebuilt: it is embedded into the binary.
fn main() {
    println!("cargo:rerun-if-changed=ui/dist");
}
