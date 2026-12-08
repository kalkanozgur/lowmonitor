fn main() {
    slint_build::compile("ui/main.slint").expect("slint compile");
    embed_icon();
}

include!("../../assets/embed-icon.rs");
