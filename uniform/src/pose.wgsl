// Draws a page that is turned, scaled or between two pixels, from a texture that has it upright.
struct Pose {
    // The size of the target, and how many texels of the texture have the page.
    screen: vec2f,
    size: vec2f,
    // The texel that the target's left top corner shows, and how far one pixel right and one down are
    // from there.
    corner: vec2f,
    right: vec2f,
    down: vec2f,
    unused: vec2f,
}
@group(0) @binding(0) var<uniform> pose: Pose;
@group(0) @binding(1) var page: texture_2d<f32>;

@vertex
fn vs_pose(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4f {
    let far = vec2f(f32(vertex & 1u), f32(vertex >> 1u));
    return vec4f(far * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0);
}

fn texel(at: vec2f) -> vec4f {
    let within = all(at >= vec2f(0.0)) && all(at < pose.size);
    return select(vec4f(0.0), textureLoad(page, vec2i(clamp(at, vec2f(0.0), pose.size - 1.0)), 0), within);
}

// The four texels around a place, each for as much as it is near. A sampler's own fractions have few bits,
// and not as many on each GPU.
@fragment
fn fs_pose(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = pose.corner + position.x * pose.right + position.y * pose.down - 0.5;
    let first = floor(at);
    let part = at - first;
    let above = mix(texel(first), texel(first + vec2f(1.0, 0.0)), part.x);
    let below = mix(texel(first + vec2f(0.0, 1.0)), texel(first + vec2f(1.0, 1.0)), part.x);
    return mix(above, below, part.y);
}
