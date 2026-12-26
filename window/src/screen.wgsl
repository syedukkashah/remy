// Puts the text that egui drew in the window. All colors are premultiplied with their alpha.
//
// `blur_x` and `blur_y` spread the light of a texture. `compose` puts the text and its glow over
// the wallpaper. `display` adds what makes the window look like an old monitor.

struct Look {
    // Under everything. Unlike the other colors, not premultiplied.
    background: vec4f,
    wallpaper_scale: vec2f,
    wallpaper_opacity: f32,
    wallpaper_tiles: f32,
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
@group(0) @binding(4) var wallpaper: texture_2d<f32>;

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
    // In target pixels, which are two or more window pixels wide.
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

fn wallpaper_at(screen: vec2f) -> vec4f {
    var uv = (screen - 0.5) * look.wallpaper_scale + 0.5;
    if look.wallpaper_tiles > 0.0 {
        uv = fract(uv);
    } else if any(abs(uv - 0.5) > vec2f(0.5)) {
        return vec4f(0.0);
    }
    return textureSampleLevel(wallpaper, smooth_sampler, uv, 0.0) * look.wallpaper_opacity;
}

@fragment
fn compose(in: Corner) -> @location(0) vec4f {
    let picture = wallpaper_at(in.uv);
    let solid = vec4f(look.background.rgb, 1.0) * look.background.a;
    let under = picture + solid * (1.0 - picture.a);
    let text = textureSampleLevel(image, smooth_sampler, in.uv, 0.0);
    var color = text + under * (1.0 - text.a);
    if look.glow > 0.0 {
        // Only what is brighter than the background glows. Large bright areas glow less, so that
        // dark text on them stays readable.
        let blur = textureSampleLevel(blurred, smooth_sampler, in.uv, 0.0);
        let base = look.background.rgb * blur.a;
        let light = clamp(blur.rgb - base, vec3f(0.0), vec3f(1.0));
        let glow = 1.5 * look.glow * light * (1.0 - light) * (1.0 - color.rgb);
        let alpha = max(color.a, max(glow.r, max(glow.g, glow.b)));
        color = vec4f(min(color.rgb + glow, vec3f(1.0)), alpha);
    }
    return color;
}

@fragment
fn display(in: Corner) -> @location(0) vec4f {
    let flat = in.uv * 2.0 - 1.0;
    let bent = flat + flat * flat.yx * flat.yx * look.bend;
    let uv = bent * 0.5 + 0.5;
    var color = textureSampleLevel(image, smooth_sampler, uv, 0.0);

    // Whole pixels, so that the lines are even.
    let spacing = max(3.0, round(3.0 * look.pixels_per_point));
    let line = uv.y * f32(textureDimensions(image).y) / spacing;
    let shade = 1.0 - look.scanlines * (0.5 + 0.5 * cos(6.2831853 * line));
    color = vec4f(color.rgb * shade, color.a);

    // Black past the edges of the bent image.
    let edge = smoothstep(vec2f(0.0), fwidth(bent), 1.0 - abs(bent));
    if look.bend > 0.0 {
        color = mix(vec4f(0.0, 0.0, 0.0, 1.0), color, edge.x * edge.y);
    }
    return color;
}
