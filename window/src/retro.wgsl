// Makes the drawn window look like an old monitor.
//
// `blur_x` and `blur_y` spread the light of the image at half its size. `display` then adds
// that light to the image, along with scanlines and the curve of the glass.

struct Look {
    background: vec3f,
    glow: f32,
    scanlines: f32,
    // The bend at the corners, as a part of half the window. See `bend` in screen.rs.
    bend: f32,
    pixels_per_point: f32,
}

@group(0) @binding(0) var<uniform> look: Look;
@group(0) @binding(1) var smooth_sampler: sampler;
@group(0) @binding(2) var image: texture_2d<f32>;
@group(0) @binding(3) var blurred: texture_2d<f32>;

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

// One triangle that covers the whole target.
@vertex
fn corner(@builtin(vertex_index) index: u32) -> Corner {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

fn blur(uv: vec2f, step: vec2f) -> vec4f {
    // In target pixels, which are two window pixels wide.
    let sigma = 2.0 * look.pixels_per_point;
    let reach = i32(ceil(sigma * 2.5));
    var sum = vec4f(0.0);
    var total = 0.0;
    for (var i = -reach; i <= reach; i++) {
        let distance = f32(i) / sigma;
        let weight = exp(-0.5 * distance * distance);
        sum += weight * textureSampleLevel(image, smooth_sampler, uv + f32(i) * step, 0.0);
        total += weight;
    }
    return sum / total;
}

@fragment
fn blur_x(in: Corner) -> @location(0) vec4f {
    return blur(in.uv, vec2f(fwidth(in.uv.x), 0.0));
}

@fragment
fn blur_y(in: Corner) -> @location(0) vec4f {
    return blur(in.uv, vec2f(0.0, fwidth(in.uv.y)));
}

@fragment
fn display(in: Corner) -> @location(0) vec4f {
    let flat = in.uv * 2.0 - 1.0;
    let bent = flat + flat * flat.yx * flat.yx * look.bend;
    let uv = bent * 0.5 + 0.5;

    var color = textureSampleLevel(image, smooth_sampler, uv, 0.0).rgb;
    // Only what is brighter than the background glows. Large bright areas glow less, so that
    // dark text on them stays readable.
    let blur = textureSampleLevel(blurred, smooth_sampler, uv, 0.0).rgb;
    let light = clamp(blur - look.background, vec3f(0.0), vec3f(1.0));
    color += 1.5 * look.glow * light * (1.0 - light) * (1.0 - color);

    // Whole pixels, so that the lines are even.
    let spacing = max(3.0, round(3.0 * look.pixels_per_point));
    let line = uv.y * f32(textureDimensions(image).y) / spacing;
    color *= 1.0 - look.scanlines * (0.5 + 0.5 * cos(6.2831853 * line));

    // Black past the edges of the bent image.
    let edge = smoothstep(vec2f(0.0), fwidth(bent), 1.0 - abs(bent));
    if look.bend > 0.0 {
        color *= edge.x * edge.y;
    }
    return vec4f(color, 1.0);
}
