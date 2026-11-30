fn main() {
    for path in std::env::args().skip(1) {
        match shade_core::mesh::load_blocking(std::path::Path::new(&path)) {
            Ok(model) => {
                println!("{path}: {} nodes, {} meshes, {} animations, skinned: {}", model.nodes.len(), model.meshes.len(), model.animations.len(), model.is_skinned());
                for mesh in &model.meshes {
                    let center = mesh.transform.w_axis.truncate();
                    println!("  mesh {} triangles {} size {:.2?} at {:.2?}", mesh.name, mesh.data.indices.len() / 3, mesh.data.size, center);
                }
                for clip in &model.animations {
                    println!("  animation {} {:.2}s {} tracks", clip.name, clip.duration, clip.tracks.len());
                }
            }
            Err(error) => println!("{path}: {error}"),
        }
    }
}
