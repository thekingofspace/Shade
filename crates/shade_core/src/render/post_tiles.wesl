@group(0) @binding(0) var post_mask: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> post_tiles: array<u32>;

var<workgroup> present: atomic<u32>;

@compute @workgroup_size(16, 16, 1)
fn tiles(
    @builtin(global_invocation_id) id: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
    @builtin(local_invocation_index) local: u32,
) {
    if (local == 0u) {
        atomicStore(&present, 0u);
    }
    workgroupBarrier();
    let size = textureDimensions(post_mask);
    if (id.x < size.x && id.y < size.y) {
        let slot = i32(round(textureLoad(post_mask, vec2<i32>(id.xy), 0).g));
        if (slot > 0 && slot < 32) {
            atomicOr(&present, 1u << u32(slot));
        }
    }
    workgroupBarrier();
    if (local == 0u) {
        post_tiles[group.y * groups.x + group.x] = atomicLoad(&present);
    }
}
