// Draws one frame: background, shadow and recording, then cursor, masks and sharpening.

struct Look {
    media: vec4f,         // x, y, width, height on the canvas
    window: vec4f,        // the same of the recording with its window bar
    crop: vec4f,          // u, v, width, height in the recording
    camera: vec4f,        // opacity, unused, unused, pixels of the recording per unzoomed pixel
    back: array<vec4f, 3>, // rows of the way from the canvas back to the unzoomed recording
    shadow: vec4f,        // sigma, offset, opacity, corner radius
    canvas: vec4f,        // width, height, 1 when there is video, background kind
    gradient: vec4f,      // direction x, y, length, number of stops
    stops: array<vec4f, 4>, // color, position
    yuv: array<vec4f, 3>, // rows of the conversion to RGB
    yuv_offset: vec4f,
    iris: vec4f,          // clear radius, feather, amount, fade
    looked_at: vec4f,     // x, y, direction that is nearer
    bounds: vec4f,        // left, top, right, bottom of what the recording may cover
    flat: array<vec4f, 2>, // rows of where a point is before it leans back; far end
}

@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var luma: texture_2d<f32>;
@group(0) @binding(3) var chroma: texture_2d<f32>;
@group(0) @binding(4) var wallpaper: texture_2d<f32>;
@group(0) @binding(5) var window_bar: texture_2d<f32>;

@vertex
fn full(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
}

fn rounded(point: vec2f, box: vec4f, radius: f32) -> f32 {
    let half = box.zw * 0.5;
    let away = abs(point - box.xy - half) - half + radius;
    return length(max(away, vec2f(0.0))) + min(max(away.x, away.y), 0.0) - radius;
}

fn erf(x: vec2f) -> vec2f {
    let s = sign(x);
    let a = abs(x);
    var r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r *= r;
    return s - s / (r * r);
}

fn shadow_row(x: f32, y: f32, sigma: f32, radius: f32, half: vec2f) -> f32 {
    let delta = min(half.y - radius - abs(y), 0.0);
    let curved = half.x - radius + sqrt(max(0.0, radius * radius - delta * delta));
    let part = 0.5 + 0.5 * erf((x + vec2f(-curved, curved)) * (sqrt(0.5) / sigma));
    return part.y - part.x;
}

// A blurred rounded rectangle, without blurring one (after Evan Wallace).
fn shadow(point: vec2f, box: vec4f, sigma: f32, radius: f32) -> f32 {
    let half = box.zw * 0.5;
    let p = point - box.xy - half;
    let low = p.y - half.y;
    let high = p.y + half.y;
    let start = clamp(-3.0 * sigma, low, high);
    let end = clamp(3.0 * sigma, low, high);
    let step = (end - start) / 8.0;
    var y = start + step * 0.5;
    var value = 0.0;
    for (var i = 0; i < 8; i++) {
        let weight = exp(-(y * y) / (2.0 * sigma * sigma)) / (sqrt(6.2831853) * sigma);
        value += shadow_row(p.x, p.y - y, sigma, radius, half) * weight * step;
        y += step;
    }
    return value;
}

fn background(point: vec2f) -> vec3f {
    if look.canvas.w < 0.5 {
        return look.stops[0].rgb;
    }
    if look.canvas.w < 1.5 {
        let along = dot(point - look.canvas.xy * 0.5, look.gradient.xy) / (2.0 * look.gradient.z) + 0.5;
        var color = look.stops[0].rgb;
        for (var i = 1; i < i32(look.gradient.w); i++) {
            let a = look.stops[i - 1];
            let b = look.stops[i];
            color = mix(color, b.rgb, clamp((along - a.w) / max(b.w - a.w, 1e-5), 0.0, 1.0));
        }
        return color;
    }
    if look.canvas.w > 2.5 {
        return textureSampleLevel(wallpaper, smooth_sampler, point / look.canvas.xy, 0.0).rgb * 0.7;
    }
    let size = vec2f(textureDimensions(wallpaper));
    let cover = max(look.canvas.x / size.x, look.canvas.y / size.y);
    let uv = (point - look.canvas.xy * 0.5) / (size * cover) + 0.5;
    return textureSampleLevel(wallpaper, smooth_sampler, uv, 0.0).rgb;
}

fn video_at(uv: vec2f) -> vec3f {
    let yuv = vec3f(
        textureSampleLevel(luma, smooth_sampler, uv, 0.0).r,
        textureSampleLevel(chroma, smooth_sampler, uv, 0.0).rg,
    ) - look.yuv_offset.xyz;
    return clamp(
        vec3f(dot(look.yuv[0].xyz, yuv), dot(look.yuv[1].xyz, yuv), dot(look.yuv[2].xyz, yuv)),
        vec3f(0.0),
        vec3f(1.0),
    );
}

// Where a canvas pixel is in the unzoomed recording, and below 0 for one behind the viewer.
fn unplaced(at: vec2f) -> vec3f {
    let p = vec3f(at, 1.0);
    let w = dot(look.back[2].xyz, p);
    return vec3f(dot(look.back[0].xyz, p) / w, dot(look.back[1].xyz, p) / w, w);
}

// The recording at `content`, over the area one canvas pixel covers: `right` and `down` are its
// sides.
fn video(content: vec2f, right: vec2f, down: vec2f) -> vec3f {
    let inside = (content - look.media.xy) / look.media.zw;
    // Stay half a texel inside the crop, so cropped-off pixels cannot bleed in.
    let texel = 0.5 / vec2f(textureDimensions(luma));
    let low = look.crop.xy + texel;
    let high = look.crop.xy + look.crop.zw - texel;
    let uv = look.crop.xy + inside * look.crop.zw;
    let pixels = look.camera.w * max(length(right), length(down));
    if pixels <= 1.05 {
        return video_at(clamp(uv, low, high));
    }
    // Shrunk: average over the pixels one canvas pixel covers.
    let taps = i32(clamp(ceil(pixels), 2.0, 4.0));
    let spread = look.crop.zw / look.media.zw;
    var sum = vec3f(0.0);
    for (var y = 0; y < taps; y++) {
        for (var x = 0; x < taps; x++) {
            let offset = (vec2f(f32(x), f32(y)) + 0.5) / f32(taps) - 0.5;
            sum += video_at(clamp(uv + (offset.x * right + offset.y * down) * spread, low, high));
        }
    }
    return sum / f32(taps * taps);
}

// How light a cinematic zoom leaves a point of the unzoomed recording.
fn light(content: vec2f) -> f32 {
    let amount = look.iris.z;
    if amount <= 0.001 {
        return 1.0;
    }
    let p = vec3f(content, 1.0);
    let at = vec2f(dot(look.flat[0].xyz, p), dot(look.flat[1].xyz, p));
    let away = at - look.looked_at.xy;
    let falloff = smoothstep(look.iris.x, look.iris.x + look.iris.y, length(away));
    var far = 0.0;
    if all(at >= look.bounds.xy) && all(at <= look.bounds.zw) {
        let part = -dot(away, look.looked_at.zw) / look.flat[0].w;
        far = smoothstep(0.06, 0.62, clamp(part, 0.0, 1.0));
    }
    let darker = falloff * amount * look.iris.w * (0.34 + far * 0.08);
    return clamp(1.0 - darker + (1.0 - falloff) * amount * 0.016, 0.58, 1.012);
}

@fragment
fn compose(@builtin(position) at: vec4f) -> @location(0) vec4f {
    if look.canvas.z < 0.5 {
        return vec4f(0.0, 0.0, 0.0, 1.0);
    }
    var color = background(at.xy);
    let opacity = look.camera.x;
    let content = unplaced(at.xy);
    if content.z <= 0.0 || opacity <= 0.0 {
        return vec4f(color, 1.0);
    }
    // How far one canvas pixel is there: exact where nothing is tilted.
    let right = (vec2f(look.back[0].x, look.back[1].x) - content.xy * look.back[2].x) / content.z;
    let down = (vec2f(look.back[0].y, look.back[1].y) - content.xy * look.back[2].y) / content.z;
    if look.shadow.z > 0.0 {
        let box = look.window + vec4f(0.0, look.shadow.y, 0.0, 0.0);
        let dark = clamp(shadow(content.xy, box, max(look.shadow.x, 0.01), look.shadow.w), 0.0, 1.0);
        color *= 1.0 - look.shadow.z * dark * opacity;
    }
    let edge = rounded(content.xy, look.window, look.shadow.w) * 2.0 / (length(right) + length(down));
    let cover = clamp(0.5 - edge, 0.0, 1.0);
    if cover > 0.0 {
        var shown = video(content.xy, right, down);
        let bar = look.media.y - look.window.y;
        if bar > 0.01 {
            let at_bar = (content.xy - look.window.xy) / vec2f(look.window.z, bar);
            let pixels = vec2f(textureDimensions(window_bar)) / vec2f(look.window.z, bar);
            let level = log2(max(max(length(right), length(down)) * pixels.x, 1.0));
            let over = textureSampleLevel(window_bar, smooth_sampler, at_bar, level);
            shown = mix(shown, over.rgb, clamp(look.media.y - content.y + 0.5, 0.0, 1.0));
        }
        color = mix(color, shown * light(content.xy), cover * opacity);
    }
    return vec4f(color, 1.0);
}

// All of the recording, small, to be blurred for the background.
@fragment
fn backdrop(@builtin(position) at: vec4f) -> @location(0) vec4f {
    // Where this pixel of the small one is on the canvas, and how much of it.
    let step = 4.0 / look.canvas.xy;
    let uv = at.xy * step;
    var sum = vec3f(0.0);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            sum += video_at(uv + (vec2f(f32(x), f32(y)) - 1.5) * 0.25 * step);
        }
    }
    return vec4f(sum / 16.0, 1.0);
}

// ── Cursor and click rings ───────────────────────────────────────────────

struct Mark {
    @location(0) at: vec2f,
    @location(1) size: vec2f,      // sprite: size, rotation; ring: radius, width
    @location(2) look: vec4f,      // alpha, layer (below 0 is a ring), hotspot
}

struct MarkPixel {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) look: vec4f,
    @location(2) @interpolate(flat) size: vec2f,
}

struct Placed {
    canvas: vec4f,          // width, height, opacity
    place: array<vec4f, 3>, // rows of where motion puts a canvas point
}

@group(0) @binding(0) var<uniform> placed: Placed;
@group(0) @binding(1) var mark_sampler: sampler;
@group(0) @binding(2) var cursors: texture_2d_array<f32>;

fn placed_at(point: vec2f, canvas: vec4f, place: array<vec4f, 3>) -> vec4f {
    let p = vec3f(point, 1.0);
    let w = dot(place[2].xyz, p);
    let x = dot(place[0].xyz, p) / canvas.x * 2.0 - w;
    let y = dot(place[1].xyz, p) / canvas.y * 2.0 - w;
    return vec4f(x, -y, 0.0, w);
}

@vertex
fn mark(@builtin(vertex_index) index: u32, item: Mark) -> MarkPixel {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    var out: MarkPixel;
    var offset: vec2f;
    if item.look.y < 0.0 {
        offset = (corner * 2.0 - 1.0) * (item.size.x + item.size.y + 2.0);
        out.uv = offset;
    } else {
        let local = (corner - item.look.zw) * item.size.x;
        let c = cos(item.size.y);
        let s = sin(item.size.y);
        offset = vec2f(local.x * c - local.y * s, local.x * s + local.y * c);
        out.uv = corner;
    }
    out.position = placed_at(item.at + offset, placed.canvas, placed.place);
    out.look = item.look;
    out.size = item.size;
    return out;
}

@fragment
fn mark_pixel(in: MarkPixel) -> @location(0) vec4f {
    if in.look.y < 0.0 {
        let ring = abs(length(in.uv) - in.size.x) - in.size.y * 0.5;
        return vec4f(1.0) * clamp(0.5 - ring, 0.0, 1.0) * in.look.x * placed.canvas.z;
    }
    return textureSample(cursors, mark_sampler, in.uv, u32(in.look.y)) * in.look.x * placed.canvas.z;
}

// ── Masks ────────────────────────────────────────────────────────────────

struct CoverUniform {
    area: vec4f,
    color: vec4f,       // alpha 1 is a color, 0 a blur
    canvas: vec4f,      // width, height, opacity
    place: array<vec4f, 3>,
}

@group(0) @binding(0) var<uniform> cover: CoverUniform;
@group(0) @binding(1) var cover_sampler: sampler;
@group(0) @binding(2) var blurred: texture_2d<f32>;

@vertex
fn cover_corner(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    return placed_at(cover.area.xy + corner * cover.area.zw, cover.canvas, cover.place);
}

@fragment
fn cover_pixel(@builtin(position) at: vec4f) -> @location(0) vec4f {
    if cover.color.a > 0.5 {
        return vec4f(cover.color.rgb, 1.0) * cover.canvas.z;
    }
    let behind = textureSampleLevel(blurred, cover_sampler, at.xy / cover.canvas.xy, 0.0).rgb;
    return vec4f(behind, 1.0) * cover.canvas.z;
}

// ── Captions ─────────────────────────────────────────────────────────────

struct Label {
    @location(0) area: vec4f,
    @location(1) uv: vec4f,
    @location(2) color: vec4f,  // premultiplied
    @location(3) corner: vec2f, // corner radius, 1 for letters
}

struct LabelPixel {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) area: vec4f,
    @location(2) @interpolate(flat) color: vec4f,
    @location(3) @interpolate(flat) corner: vec2f,
}

@group(0) @binding(0) var<uniform> label_canvas: Placed;
@group(0) @binding(1) var label_sampler: sampler;
@group(0) @binding(2) var letters: texture_2d<f32>;

@vertex
fn label(@builtin(vertex_index) index: u32, item: Label) -> LabelPixel {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let clip = (item.area.xy + corner * item.area.zw) / label_canvas.canvas.xy * 2.0 - 1.0;
    var out: LabelPixel;
    out.position = vec4f(clip.x, -clip.y, 0.0, 1.0);
    out.uv = item.uv.xy + corner * item.uv.zw;
    out.area = item.area;
    out.color = item.color;
    out.corner = item.corner;
    return out;
}

@fragment
fn label_pixel(in: LabelPixel) -> @location(0) vec4f {
    if in.corner.y > 0.5 {
        return textureSampleLevel(letters, label_sampler, in.uv, 0.0) * in.color;
    }
    let edge = rounded(in.position.xy, in.area, in.corner.x);
    return in.color * clamp(0.5 - edge, 0.0, 1.0);
}

// ── Layers ───────────────────────────────────────────────────────────────

struct LayerUniform {
    canvas: vec4f,           // width, height, opacity
    motion: array<vec4f, 3>, // rows of where motion puts a canvas point
    place: array<vec4f, 2>,  // rows of where a pixel of the picture is on the canvas
    size: vec4f,             // the picture's
}

struct LayerPixel {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@group(0) @binding(0) var<uniform> layer_: LayerUniform;
@group(0) @binding(1) var layer_sampler: sampler;
@group(0) @binding(2) var layer_picture: texture_2d<f32>;

@vertex
fn layer(@builtin(vertex_index) index: u32) -> LayerPixel {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let p = vec3f(corner * layer_.size.xy, 1.0);
    let at = vec2f(dot(layer_.place[0].xyz, p), dot(layer_.place[1].xyz, p));
    var out: LayerPixel;
    out.position = placed_at(at, layer_.canvas, layer_.motion);
    out.uv = corner;
    return out;
}

@fragment
fn layer_pixel(in: LayerPixel) -> @location(0) vec4f {
    return textureSample(layer_picture, layer_sampler, in.uv) * layer_.canvas.z;
}

// ── The camera ───────────────────────────────────────────────────────────

struct Webcam {
    area: vec4f,   // x, y, width, height on the canvas
    crop: vec4f,   // u, v, width, height of the camera's picture
    shadow: vec4f, // sigma, offset, opacity, corner radius
    look: vec4f,   // 1 when mirrored, blur's sigma, camera pixels to a canvas pixel
    yuv: array<vec4f, 3>,
    yuv_offset: vec4f,
}

@group(0) @binding(0) var<uniform> cam: Webcam;
@group(0) @binding(1) var cam_sampler: sampler;
@group(0) @binding(2) var cam_luma: texture_2d<f32>;
@group(0) @binding(3) var cam_chroma: texture_2d<f32>;

fn cam_at(at: vec2f) -> vec3f {
    var inside = clamp((at - cam.area.xy) / cam.area.zw, vec2f(0.0), vec2f(1.0));
    if cam.look.x > 0.5 {
        inside.x = 1.0 - inside.x;
    }
    let uv = cam.crop.xy + inside * cam.crop.zw;
    let yuv = vec3f(
        textureSampleLevel(cam_luma, cam_sampler, uv, 0.0).r,
        textureSampleLevel(cam_chroma, cam_sampler, uv, 0.0).rg,
    ) - cam.yuv_offset.xyz;
    return clamp(
        vec3f(dot(cam.yuv[0].xyz, yuv), dot(cam.yuv[1].xyz, yuv), dot(cam.yuv[2].xyz, yuv)),
        vec3f(0.0),
        vec3f(1.0),
    );
}

@fragment
fn webcam(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var dark = 0.0;
    if cam.shadow.z > 0.0 {
        let box = cam.area + vec4f(0.0, cam.shadow.y, 0.0, 0.0);
        dark = clamp(shadow(at.xy, box, max(cam.shadow.x, 0.01), cam.shadow.w), 0.0, 1.0) * cam.shadow.z;
    }
    let cover = clamp(0.5 - rounded(at.xy, cam.area, cam.shadow.w), 0.0, 1.0);
    var color = vec3f(0.0);
    if cover > 0.0 {
        // Over what one canvas pixel covers, or what a blur does.
        let sigma = max(cam.look.y, 0.0);
        var taps = i32(clamp(ceil(cam.look.z), 1.0, 4.0));
        var spread = 1.0;
        if sigma > 0.1 {
            taps = 13;
            spread = sigma * 6.0;
        }
        var weights = 0.0;
        for (var y = 0; y < taps; y++) {
            for (var x = 0; x < taps; x++) {
                let offset = ((vec2f(f32(x), f32(y)) + 0.5) / f32(taps) - 0.5) * spread;
                var weight = 1.0;
                if sigma > 0.1 {
                    weight = exp(-dot(offset, offset) / (2.0 * sigma * sigma));
                }
                color += cam_at(at.xy + offset) * weight;
                weights += weight;
            }
        }
        color /= weights;
    }
    return vec4f(color * cover, cover + dark * (1.0 - cover));
}

// ── Passes over the whole picture ────────────────────────────────────────

struct Pass {
    direction: vec2f,
    amount: f32,
    unused: f32,
}

@group(0) @binding(0) var<uniform> pass_: Pass;
@group(0) @binding(1) var picture: texture_2d<f32>;

fn pixel(at: vec2i) -> vec3f {
    let size = vec2i(textureDimensions(picture));
    return textureLoad(picture, clamp(at, vec2i(0), size - 1), 0).rgb;
}

@fragment
fn blur(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let sigma = max(pass_.amount, 0.01);
    let reach = i32(min(ceil(sigma * 3.0), 60.0));
    var sum = vec3f(0.0);
    var weights = 0.0;
    for (var i = -reach; i <= reach; i++) {
        let weight = exp(-f32(i * i) / (2.0 * sigma * sigma));
        sum += pixel(vec2i(at.xy) + vec2i(pass_.direction) * i) * weight;
        weights += weight;
    }
    return vec4f(sum / weights, 1.0);
}

// ── Around the cursor: the lens and the spotlight ────────────────────────

struct Around {
    lens: vec4f,   // x, y, radius, zoom
    spot: vec4f,   // x, y, radius, opacity
    canvas: vec4f,
}

@group(0) @binding(0) var<uniform> about: Around;

@fragment
fn around(@builtin(position) at: vec4f) -> @location(0) vec4f {
    var color = pixel(vec2i(at.xy));
    if about.lens.z > 0.0 {
        let away = at.xy - about.lens.xy;
        let inside = length(away) / about.lens.z;
        if inside < 1.0 {
            // Between the pixels, which it spreads apart.
            let there = about.lens.xy + away / about.lens.w - 0.5;
            let base = vec2i(floor(there));
            let part = fract(there);
            let top = mix(pixel(base), pixel(base + vec2i(1, 0)), part.x);
            let bottom = mix(pixel(base + vec2i(0, 1)), pixel(base + vec2i(1, 1)), part.x);
            let soft = 1.0 - clamp((inside - 0.95) / 0.05, 0.0, 1.0);
            color = mix(color, mix(top, bottom, part.y), soft);
        }
    }
    if about.spot.z > 0.0 {
        let r = about.spot.z;
        let far = clamp((length(at.xy - about.spot.xy) - r * 0.7) / (r * 1.9), 0.0, 1.0);
        var dim = 0.0;
        if far < 0.3 {
            dim = mix(0.0, 0.16, far / 0.3);
        } else if far < 0.65 {
            dim = mix(0.16, 0.38, (far - 0.3) / 0.35);
        } else {
            dim = mix(0.38, 0.5, (far - 0.65) / 0.35);
        }
        color = mix(color, vec3f(6.0, 6.0, 10.0) / 255.0, dim * about.spot.w);
    }
    return vec4f(color, 1.0);
}

@fragment
fn sharpen(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
    let center = pixel(p);
    let sides = pixel(p + vec2i(0, 1)) + pixel(p - vec2i(0, 1)) + pixel(p + vec2i(1, 0)) + pixel(p - vec2i(1, 0));
    let corners = pixel(p + vec2i(1, 1)) + pixel(p - vec2i(1, 1)) + pixel(p + vec2i(1, -1)) + pixel(p + vec2i(-1, 1));
    let around = sides * (2.0 / 12.0) + corners * (1.0 / 12.0);
    return vec4f(clamp(center + pass_.amount * (center - around), vec3f(0.0), vec3f(1.0)), 1.0);
}

// ── RGB to NV12 (BT.709, limited range) ──────────────────────────────────

struct Nv12 {
    width: u32,
    height: u32,
    stride: u32,   // bytes a row, a multiple of 4
    unused: u32,
}

@group(0) @binding(0) var<uniform> nv12_size: Nv12;
@group(0) @binding(1) var nv12_picture: texture_2d<f32>;
@group(0) @binding(2) var<storage, read_write> nv12: array<u32>;

fn rgb(x: u32, y: u32) -> vec3f {
    return textureLoad(nv12_picture, vec2u(min(x, nv12_size.width - 1u), min(y, nv12_size.height - 1u)), 0).rgb;
}

fn byte(value: f32) -> u32 {
    return u32(clamp(round(value), 0.0, 255.0));
}

@compute @workgroup_size(8, 8)
fn to_luma(@builtin(global_invocation_id) id: vec3u) {
    if id.y >= nv12_size.height || id.x * 4u >= nv12_size.stride {
        return;
    }
    var word = 0u;
    for (var i = 0u; i < 4u; i++) {
        let y = 16.0 + 219.0 * dot(rgb(id.x * 4u + i, id.y), vec3f(0.2126, 0.7152, 0.0722));
        word |= byte(y) << (8u * i);
    }
    nv12[id.y * nv12_size.stride / 4u + id.x] = word;
}

@compute @workgroup_size(8, 8)
fn to_chroma(@builtin(global_invocation_id) id: vec3u) {
    if id.y >= nv12_size.height / 2u || id.x * 4u >= nv12_size.stride {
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
    nv12[(nv12_size.height + id.y) * nv12_size.stride / 4u + id.x] = word;
}
