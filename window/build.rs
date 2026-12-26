//! Gives the program its icon.

fn main() {
    println!("cargo:rerun-if-changed=../assets/remy.ico");
    let mut resources = winresource::WindowsResource::new();
    resources.set_icon("../assets/remy.ico");
    resources.compile().expect("can't add the icon");
}
