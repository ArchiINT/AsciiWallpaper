// Один слой символов. Весь экран — один треугольник; фрагментный шейдер
// находит клетку, берёт глиф из атласа и смешивает fg/bg по покрытию.
// Выход — премультиплицированный цвет: прозрачные клетки пропускают
// нижние слои.

struct U {
    grid_w: u32,
    grid_h: u32,
    cell_w: u32,
    cell_h: u32,
    atlas_cols: u32,
    srgb: u32,
    _p0: u32,
    _p1: u32,
};

struct Cell {
    glyph: u32,
    fg: u32,
    bg: u32,
};

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read> cells: array<Cell>;
@group(0) @binding(2) var atlas: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(i & 1u) * 4 - 1);
    let y = f32(i32(i >> 1u) * 4 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let px = u32(p.x);
    let py = u32(p.y);
    let cx = px / u.cell_w;
    let cy = py / u.cell_h;
    if (cx >= u.grid_w || cy >= u.grid_h) {
        return vec4<f32>(0.0);
    }
    let c = cells[cy * u.grid_w + cx];
    let lx = px - cx * u.cell_w;
    let ly = py - cy * u.cell_h;
    var cov = 0.0;
    if (c.glyph != 0u) {
        let gx = (c.glyph % u.atlas_cols) * u.cell_w + lx;
        let gy = (c.glyph / u.atlas_cols) * u.cell_h + ly;
        cov = textureLoad(atlas, vec2<u32>(gx, gy), 0).r;
    }
    let bg = unpack4x8unorm(c.bg);
    let fg = unpack4x8unorm(c.fg).rgb;
    let a = cov + bg.a * (1.0 - cov);
    var rgb = fg * cov + bg.rgb * bg.a * (1.0 - cov);
    if (u.srgb == 1u && a > 0.0) {
        rgb = pow(rgb / a, vec3<f32>(2.2)) * a;
    }
    return vec4<f32>(rgb, a);
}
