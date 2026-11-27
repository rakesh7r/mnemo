use uniffi_bindgen::bindings::SwiftBindingGenerator;
use uniffi_bindgen::{library_mode, EmptyCrateConfigSupplier};

fn main() {
    let paths: Vec<_> = std::env::args().skip(1).collect();
    let [library, output] = paths.as_slice() else {
        eprintln!("Usage: generate-swift LIBRARY OUTPUT_DIRECTORY");
        std::process::exit(2);
    };
    if let Err(error) = library_mode::generate_bindings(
        library.as_str().into(),
        Some("mnemo_core".into()),
        &SwiftBindingGenerator,
        &EmptyCrateConfigSupplier,
        None,
        output.as_str().into(),
        false,
    ) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
