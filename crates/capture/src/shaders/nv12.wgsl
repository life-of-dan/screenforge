// A captured picture as NV12, the pixel layout encoders take: cut and fitted on the way.

struct Plan {
    // The output's size and its row length in bytes.
    size: vec2u,
    stride: u32,
    // 1 when red and blue are swapped.
    swap: u32,
    // Where the picture goes in the output, in pixels.
    place: vec4f,
    // What part of the source is shown, as fractions.
    part: vec4f,
    // 1 when the source's rows run upwards.
    upside_down: u32,
    pad: vec3u,
}

@group(0) @binding(0) var<uniform> plan: Plan;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
@group(0) @binding(3) var<storage, read_write> bytes: array<u32>;

fn rgb(x: u32, y: u32) -> vec3f {
    let at = (vec2f(f32(x), f32(y)) + 0.5 - plan.place.xy) / plan.place.zw;
    if any(at < vec2f(0.0)) || any(at > vec2f(1.0)) {
        return vec3f(0.0);
    }
    var p = plan.part.xy + at * plan.part.zw;
    if plan.upside_down == 1u {
        p.y = 1.0 - p.y;
    }
    let c = textureSampleLevel(source, smooth_sampler, p, 0.0).rgb;
    return select(c, c.bgr, plan.swap == 1u);
}

fn byte(value: f32) -> u32 {
    return u32(clamp(value + 0.5, 0.0, 255.0));
}

@compute @workgroup_size(8, 8)
fn to_luma(@builtin(global_invocation_id) id: vec3u) {
    if id.y >= plan.size.y || id.x * 4u >= plan.stride {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 4u; i++) {
        let y = 16.0 + 219.0 * dot(rgb(id.x * 4u + i, id.y), vec3f(0.2126, 0.7152, 0.0722));
        word |= byte(y) << (8u * i);
    }
    bytes[id.y * plan.stride / 4u + id.x] = word;
}

@compute @workgroup_size(8, 8)
fn to_chroma(@builtin(global_invocation_id) id: vec3u) {
    if id.y >= plan.size.y / 2u || id.x * 4u >= plan.stride {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 2u; i++) {
        let x = id.x * 4u + i * 2u;
        let y = id.y * 2u;
        let c = (rgb(x, y) + rgb(x + 1u, y) + rgb(x, y + 1u) + rgb(x + 1u, y + 1u)) * 0.25;
        let u = 128.0 + 224.0 * dot(c, vec3f(-0.114572, -0.385428, 0.5));
        let v = 128.0 + 224.0 * dot(c, vec3f(0.5, -0.454153, -0.045847));
        word |= (byte(u) | (byte(v) << 8u)) << (16u * i);
    }
    bytes[(plan.size.y + id.y) * plan.stride / 4u + id.x] = word;
}
