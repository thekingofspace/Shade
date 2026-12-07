fn main() {
    let target = std::env::args().nth(1).map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("docs/examples/terrain"));
    std::fs::create_dir_all(&target).expect("create the output folder");
    for (name, _) in shade_core::voxel::terrain::templates::TEMPLATES.iter().filter(|(name, _)| *name != "Blank") {
        let graph = shade_core::voxel::terrain::templates::template(name);
        let file: String = name.chars().filter(|character| character.is_alphanumeric()).collect();
        let path = target.join(format!("{file}.{}", shade_core::voxel::terrain::TERRAIN_GRAPH_EXTENSION));
        std::fs::write(&path, graph.to_json()).expect("write the graph");
        println!("{}", path.display());
    }
}
