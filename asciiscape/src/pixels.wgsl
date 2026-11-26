// Пиксельный слой: текстура низкого разрешения, растянутая без сглаживания.
// Цвет премультиплицирован: альфа 0 при ненулевом цвете — чистое свечение.

struct P {
    w: u32,
    h: u32,
    srgb: u32,
    _p: u32,
    size: f32,
    _a: f32,
    _b: f32,
    _c: f32,
};

@group(0) @binding(0) var<uniform> u: P;
@group(0) @binding(1) var tex: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let x = u32(p.x / u.size);
    let y = u32(p.y / u.size);
    if (x >= u.w || y >= u.h) {
        return vec4<f32>(0.0);
    }
    var c = textureLoad(tex, vec2<u32>(x, y), 0);
    if (u.srgb == 1u) {
        let k = max(c.a, max(c.r, max(c.g, c.b)));
        if (k > 0.0) {
            c = vec4<f32>(pow(c.rgb / k, vec3<f32>(2.2)) * k, c.a);
        }
    }
    return c;
}
