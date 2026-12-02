fn main() {
    if let Some(project) = std::env::args().nth(1) {
        for diagnostic in shade_core::custom::load_project(std::path::Path::new(&project)) {
            eprintln!("{}", diagnostic.text());
        }
    }
    print!("{}", shade_core::typedefs::generate());
}
