use unbound_i18n_codegen::{CatalogConfig, DEFAULT_BUILTIN_LOCALES};

fn main() {
    CatalogConfig::new("DioramaStrings", "locales")
        .required_locales(DEFAULT_BUILTIN_LOCALES)
        .out_file("diorama_strings.rs")
        .generate();
}
